//! Collects every feature's global shortcuts and registers them.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};

use super::settings::SettingsState;
use crate::features::{self, ShortcutSpec};

pub const CHANGED_EVENT: &str = "shortcuts://changed";

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ShortcutStatus {
    pub id: &'static str,
    pub label: &'static str,
    pub accelerator: String,
    pub registered: bool,
    pub error: Option<String>,
}

#[derive(Default)]
pub struct ShortcutsState {
    status: Mutex<Vec<ShortcutStatus>>,
    /// While Settings records a new shortcut, nothing is registered.
    suspended: AtomicBool,
}

impl ShortcutsState {
    pub fn status(&self) -> Vec<ShortcutStatus> {
        self.status.lock().unwrap().clone()
    }
}

/// (Re-)registers all shortcuts from the current settings, then refreshes the tray.
pub fn register_all(app: &AppHandle) {
    let state = app.state::<ShortcutsState>();
    let specs: Vec<ShortcutSpec> = if state.suspended.load(Ordering::SeqCst) {
        Vec::new()
    } else {
        let settings = app.state::<SettingsState>().get();
        features::all().iter().flat_map(|feature| feature.shortcuts(&settings)).collect()
    };
    let results = register(app, &specs);
    let status: Vec<ShortcutStatus> = specs
        .into_iter()
        .zip(results)
        .map(|(spec, result)| {
            if let Err(error) = &result {
                log::warn!("shortcut {} ({}) not registered: {error}", spec.id, spec.accelerator);
            }
            ShortcutStatus {
                id: spec.id,
                label: spec.label,
                accelerator: spec.accelerator,
                registered: result.is_ok(),
                error: result.err(),
            }
        })
        .collect();
    *state.status.lock().unwrap() = status.clone();
    let _ = app.emit(CHANGED_EVENT, &status);
    super::tray::refresh(app);
}

/// Replaces whatever was registered with `specs`; one result for each.
fn register(app: &AppHandle, specs: &[ShortcutSpec]) -> Vec<Result<(), String>> {
    #[cfg(target_os = "linux")]
    if super::linux::gnome_shortcuts() {
        if super::wayland() {
            return super::linux::register(specs);
        }
        // An X11 session after a Wayland one: GNOME must let go of the keys first.
        if super::linux::unregister() {
            std::thread::sleep(std::time::Duration::from_millis(300));
        }
    }

    let shortcuts = app.global_shortcut();
    if let Err(error) = shortcuts.unregister_all() {
        log::warn!("could not unregister shortcuts: {error}");
    }
    specs
        .iter()
        .map(|spec| {
            let action = spec.action.clone();
            shortcuts
                .on_shortcut(spec.accelerator.as_str(), move |app, _shortcut, event| {
                    if event.state == ShortcutState::Pressed {
                        action(app);
                    }
                })
                .map_err(|e| e.to_string())
        })
        .collect()
}

/// Unregisters everything (so the current combination can be recorded again) or restores it.
pub fn set_suspended(app: &AppHandle, suspended: bool) {
    app.state::<ShortcutsState>().suspended.store(suspended, Ordering::SeqCst);
    register_all(app);
}
