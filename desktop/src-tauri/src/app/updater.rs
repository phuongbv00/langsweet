//! Updates from GitHub releases (tauri-plugin-updater). Each release carries a signed
//! `latest.json`, written by CI (`scripts/updater-manifest.sh`). The app reads it at launch
//! and every few hours while `general.checkUpdates` is on, and when asked from Settings.
//! A new version shows in the tray and in Settings; one click downloads it, checks its
//! signature against the `pubkey` in `tauri.conf.json`, installs it and restarts.

use std::sync::Mutex;
use std::time::{Duration, SystemTime};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_updater::{Update, UpdaterExt};

use super::settings::SettingsState;

pub const CHANGED_EVENT: &str = "updater://changed";
/// The first automatic check waits a little, so it does not slow down the launch.
const FIRST_CHECK: Duration = Duration::from_secs(20);
/// How often the clock is looked at; a check is due once [`CHECK_EVERY`] has passed.
/// Wall-clock time, so a Mac that slept through the interval checks soon after waking.
const TICK: Duration = Duration::from_secs(30 * 60);
const CHECK_EVERY: Duration = Duration::from_secs(6 * 60 * 60);

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Status {
    /// Not checked yet.
    #[default]
    Idle,
    Checking,
    UpToDate,
    /// `version` can be installed.
    Available,
    Downloading,
    /// The last check or install failed (`error`); `version` is kept if one was found.
    Error,
}

/// What Settings and the tray show; sent whole on every change (`updater://changed`).
#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateView {
    pub status: Status,
    /// The new version, once one is found.
    pub version: Option<String>,
    /// Release notes of that version.
    pub notes: Option<String>,
    /// 0–1 while downloading, when the size is known.
    pub progress: Option<f64>,
    pub error: Option<String>,
}

#[derive(Default)]
pub struct UpdaterState {
    view: Mutex<UpdateView>,
    update: Mutex<Option<Update>>,
    last_check: Mutex<Option<SystemTime>>,
}

impl UpdaterState {
    pub fn view(&self) -> UpdateView {
        self.view.lock().unwrap().clone()
    }
}

pub fn setup(app: &AppHandle) {
    app.manage(UpdaterState::default());
    // A development build has nothing to update to.
    if cfg!(debug_assertions) {
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(FIRST_CHECK).await;
        loop {
            let due = app
                .state::<UpdaterState>()
                .last_check
                .lock()
                .unwrap()
                .is_none_or(|at| at.elapsed().map_or(true, |elapsed| elapsed >= CHECK_EVERY));
            if due && app.state::<SettingsState>().get().general.check_updates {
                check(&app, false).await;
            }
            tokio::time::sleep(TICK).await;
        }
    });
}

/// Looks for a new version. An automatic check (`manual == false`) that fails changes
/// nothing on screen (offline, say); one asked for in Settings shows the error.
pub async fn check(app: &AppHandle, manual: bool) {
    let state = app.state::<UpdaterState>();
    if matches!(state.view().status, Status::Checking | Status::Downloading) {
        return;
    }
    if manual {
        set_view(app, |v| {
            v.status = Status::Checking;
            v.error = None;
        });
    }
    let result = async { app.updater()?.check().await }.await;
    *state.last_check.lock().unwrap() = Some(SystemTime::now());
    match result {
        Ok(Some(update)) => {
            let (version, notes) = (update.version.clone(), update.body.clone().filter(|n| !n.trim().is_empty()));
            *state.update.lock().unwrap() = Some(update);
            set_view(app, |v| {
                *v = UpdateView { status: Status::Available, version: Some(version), notes, ..Default::default() }
            });
        }
        Ok(None) => {
            *state.update.lock().unwrap() = None;
            set_view(app, |v| *v = UpdateView { status: Status::UpToDate, ..Default::default() });
        }
        Err(error) => {
            log::warn!("update check failed: {error}");
            if manual {
                set_view(app, |v| {
                    v.status = Status::Error;
                    v.error = Some(format!("Could not check for updates: {error}"));
                });
            }
        }
    }
}

/// Downloads and installs the version found by the last check, then restarts.
/// On Windows the installer closes the app itself and starts the new version.
pub async fn install(app: &AppHandle) {
    let state = app.state::<UpdaterState>();
    if state.view().status == Status::Downloading {
        return;
    }
    let Some(update) = state.update.lock().unwrap().clone() else {
        set_view(app, |v| {
            v.status = Status::Error;
            v.error = Some("No update to install. Check for updates first.".into());
        });
        return;
    };
    set_view(app, |v| {
        v.status = Status::Downloading;
        v.progress = None;
        v.error = None;
    });

    let mut downloaded: u64 = 0;
    let mut shown = -1i64; // last whole percent sent
    let result = update
        .download_and_install(
            |chunk, total| {
                downloaded += chunk as u64;
                if let Some(total) = total.filter(|&t| t > 0) {
                    let progress = (downloaded as f64 / total as f64).min(1.0);
                    let percent = (progress * 100.0) as i64;
                    if percent != shown {
                        shown = percent;
                        set_view(app, |v| v.progress = Some(progress));
                    }
                }
            },
            || {},
        )
        .await;
    match result {
        Ok(()) => app.request_restart(),
        Err(error) => {
            log::warn!("update install failed: {error}");
            set_view(app, |v| {
                v.status = Status::Error;
                v.progress = None;
                v.error = Some(format!("Could not install the update: {error}"));
            });
        }
    }
}

fn set_view(app: &AppHandle, change: impl FnOnce(&mut UpdateView)) {
    let state = app.state::<UpdaterState>();
    let (view, tray_changed) = {
        let mut view = state.view.lock().unwrap();
        let before = (view.status, view.version.clone());
        change(&mut view);
        (view.clone(), before != (view.status, view.version.clone()))
    };
    let _ = app.emit(CHANGED_EVENT, &view);
    if tray_changed {
        super::tray::refresh(app);
    }
}

/// The tray entry for a new version, if there is one: its text and whether it can be clicked.
pub fn tray_item(view: &UpdateView) -> Option<(String, bool)> {
    let version = view.version.as_deref()?;
    match view.status {
        Status::Available | Status::Error => Some((format!("Update to LangSweet {version}…"), true)),
        Status::Downloading => Some((format!("Downloading LangSweet {version}…"), false)),
        _ => None,
    }
}
