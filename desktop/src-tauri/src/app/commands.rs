//! Commands of the app shell (prefix `app_` / `shortcuts_`).

use langsweet_core::llm::{ChatRequest, FreeQuota, ModelInfo, complete};
use langsweet_core::translate::{Language, prompt::connection_test};
use serde::Serialize;
use tauri::{AppHandle, Manager, State};
use tauri_plugin_opener::OpenerExt;

use crate::features;

use super::llm::{self, LlmChoice, Profile};
use super::secrets::Secrets;
use super::settings::{self, Settings, SettingsState};
use super::shortcuts::{self, ShortcutStatus, ShortcutsState};
use super::updater::{self, UpdateView, UpdaterState};

/// Static data the UI needs: languages, defaults.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Catalog {
    languages: &'static [Language],
    default_settings: Settings,
}

#[tauri::command]
pub fn app_catalog() -> Catalog {
    Catalog {
        languages: Language::all(),
        default_settings: Settings::default(),
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlatformInfo {
    os: &'static str,
    version: String,
    accessibility_trusted: bool,
    /// Linux: LangSweet cannot set up its shortcuts here; the user binds its commands to keys.
    manual_shortcuts: bool,
}

#[tauri::command]
pub fn app_platform(app: AppHandle) -> PlatformInfo {
    PlatformInfo {
        os: super::current_os(),
        version: app.package_info().version.to_string(),
        accessibility_trusted: super::accessibility_trusted(),
        manual_shortcuts: super::manual_shortcuts(),
    }
}

#[tauri::command]
pub fn app_get_settings(state: State<SettingsState>) -> Settings {
    state.get()
}

/// Saves the settings from the Settings window, except the profiles (see the
/// `app_profile_*` commands and [`Settings::merged_from_window`]).
/// Each feature is then told about the change and reacts only to its own section.
#[tauri::command]
pub fn app_update_settings(app: AppHandle, settings: Settings) -> Result<Settings, String> {
    let settings = app.state::<SettingsState>().get().merged_from_window(settings);
    save(&app, settings)
}

pub(crate) fn save(app: &AppHandle, settings: Settings) -> Result<Settings, String> {
    let previous = settings::update(app, settings.clone())?;
    let accelerators = |s: &Settings| -> Vec<(&'static str, String)> {
        features::all().iter().flat_map(|f| f.shortcuts(s)).map(|spec| (spec.id, spec.accelerator)).collect()
    };
    if accelerators(&previous) != accelerators(&settings) {
        shortcuts::register_all(app); // also refreshes the tray labels
    }
    for feature in features::all() {
        feature.on_settings_changed(app, &previous, &settings);
    }
    if settings.general.check_updates && !previous.general.check_updates {
        let app = app.clone();
        tauri::async_runtime::spawn(async move { updater::check(&app, false).await });
    }
    Ok(settings)
}

#[tauri::command]
pub fn app_update_state(state: State<UpdaterState>) -> UpdateView {
    state.view()
}

/// Checks now; the result arrives as `updater://changed`.
#[tauri::command]
pub async fn app_update_check(app: AppHandle) {
    updater::check(&app, true).await
}

/// Downloads and installs the version found, then restarts the app.
#[tauri::command]
pub async fn app_update_install(app: AppHandle) {
    updater::install(&app).await
}

/// A profile, as the Providers tab shows it.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileInfo {
    #[serde(flatten)]
    profile: Profile,
    /// Every feature uses it.
    active: bool,
    /// The model an empty choice means; none for a custom server.
    default_model: Option<String>,
    /// Whether an API key is stored (the key itself is fetched separately).
    has_key: bool,
}

#[tauri::command(async)] // off the main thread: uses the credential store
pub fn app_profiles(state: State<SettingsState>, secrets: State<Secrets>) -> Vec<ProfileInfo> {
    let settings = state.get();
    settings
        .profiles
        .iter()
        .map(|profile| ProfileInfo {
            profile: profile.clone(),
            active: settings.active_profile().is_some_and(|p| p.id == profile.id),
            default_model: llm::config(Some(profile), "").model(),
            has_key: secrets.has(&profile.id),
        })
        .collect()
}

/// Adds a profile (empty id) or edits one, with its API key; `key` = `None` leaves the key as it is.
#[tauri::command(async)] // off the main thread: uses the credential store
pub fn app_profile_save(app: AppHandle, profile: Profile, key: Option<String>) -> Result<Profile, String> {
    let editing = !profile.id.is_empty();
    let mut settings = app.state::<SettingsState>().get();
    let profile = settings.save_profile(profile)?;
    // The key first: the windows reload the profiles once the settings are saved.
    if let Some(key) = key {
        app.state::<Secrets>().set(&profile.id, &key)?;
    }
    if editing {
        // Replacing a key may have waited for the user: keep what changed meanwhile.
        settings = app.state::<SettingsState>().get();
        settings.save_profile(profile.clone())?;
    }
    save(&app, settings)?;
    Ok(profile)
}

/// Switches every feature to profile `id`, with its default model.
#[tauri::command]
pub fn app_profile_use(app: AppHandle, id: String) -> Result<(), String> {
    let state = app.state::<SettingsState>();
    known(&state, &id)?;
    let mut settings = state.get();
    settings.use_profile(Some(&id));
    save(&app, settings).map(|_| ())
}

/// Removes profile `id` and its API key. LangSweet Free is built in and stays.
#[tauri::command(async)] // off the main thread: uses the credential store
pub fn app_profile_remove(app: AppHandle, id: String) -> Result<(), String> {
    let state = app.state::<SettingsState>();
    known(&state, &id)?;
    if id == llm::FREE_ID {
        return Err("LangSweet Free is built in.".into());
    }
    app.state::<Secrets>().set(&id, "")?;
    let mut settings = state.get();
    settings.remove_profile(&id);
    save(&app, settings).map(|_| ())
}

fn known(state: &SettingsState, id: &str) -> Result<(), String> {
    match state.get().profiles.iter().any(|p| p.id == id) {
        true => Ok(()),
        false => Err("This AI service no longer exists.".into()),
    }
}

#[tauri::command(async)] // off the main thread: uses the credential store
pub fn app_profile_get_key(id: String, state: State<SettingsState>, secrets: State<Secrets>) -> Result<String, String> {
    known(&state, &id)?;
    Ok(secrets.get(&id))
}

/// The models profile `id` can use, asked from its provider now.
#[tauri::command]
pub async fn app_profile_models(app: AppHandle, id: String) -> Result<Vec<ModelInfo>, String> {
    let settings = app.state::<SettingsState>().get();
    let profile = settings.profiles.iter().find(|p| p.id == id).ok_or("This AI service no longer exists.")?;
    llm::models(&app, profile).await.map_err(|e| e.to_string())
}

/// What is left of today's LangSweet Free quota; null before the first translation.
#[tauri::command]
pub async fn app_free_quota(app: AppHandle) -> Result<Option<FreeQuota>, String> {
    llm::free_provider(&app).await.quota().await.map_err(|e| e.to_string())
}

/// Sends a tiny request with `choice` (a profile and a model, saved or not); returns the reply.
#[tauri::command]
pub async fn app_test_connection(app: AppHandle, choice: LlmChoice) -> Result<String, String> {
    let settings = app.state::<SettingsState>().get();
    if settings.profile_of(&choice).is_none() {
        return Err("Choose an AI service first.".into());
    }
    let provider = llm::provider(&app, &settings, &choice).await;
    let (system, user) = connection_test();
    let reply = complete(provider.as_ref(), ChatRequest::single(system, user))
        .await
        .map_err(|e| e.to_string())?;
    Ok(reply.trim().chars().take(40).collect())
}

#[tauri::command]
pub fn app_open_settings(app: AppHandle, tab: Option<String>) {
    super::windows::open_settings_at(&app, tab.as_deref());
}

#[tauri::command]
pub fn app_open_accessibility_settings(app: AppHandle) {
    super::request_accessibility();
    if cfg!(target_os = "macos") {
        let url = "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility";
        if let Err(error) = app.opener().open_url(url, None::<&str>) {
            log::warn!("could not open System Settings: {error}");
        }
    }
}

#[tauri::command]
pub fn shortcuts_status(state: State<ShortcutsState>) -> Vec<ShortcutStatus> {
    state.status()
}

/// While Settings records a shortcut, every global shortcut is unregistered.
#[tauri::command]
pub fn shortcuts_suspend(app: AppHandle, suspended: bool) -> Vec<ShortcutStatus> {
    shortcuts::set_suspended(&app, suspended);
    app.state::<ShortcutsState>().status()
}
