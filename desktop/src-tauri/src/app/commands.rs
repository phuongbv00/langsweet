//! Commands of the app shell (prefix `app_` / `shortcuts_`).

use langsweet_core::llm::{ChatRequest, ClaudeProvider, ModelInfo, OpenAICompatibleProvider, complete};
use langsweet_core::translate::Language;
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
    #[serde(rename = "openAIDefaultBaseURL")]
    openai_default_base_url: &'static str,
    claude_default_model: &'static str,
    #[serde(rename = "openAIDefaultModel")]
    openai_default_model: &'static str,
}

#[tauri::command]
pub fn app_catalog() -> Catalog {
    Catalog {
        languages: Language::all(),
        default_settings: Settings::default(),
        openai_default_base_url: OpenAICompatibleProvider::DEFAULT_BASE_URL,
        claude_default_model: ClaudeProvider::DEFAULT_MODEL,
        openai_default_model: OpenAICompatibleProvider::DEFAULT_MODEL,
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlatformInfo {
    os: &'static str,
    version: String,
    accessibility_trusted: bool,
}

#[tauri::command]
pub fn app_platform(app: AppHandle) -> PlatformInfo {
    PlatformInfo {
        os: super::current_os(),
        version: app.package_info().version.to_string(),
        accessibility_trusted: super::accessibility_trusted(),
    }
}

#[tauri::command]
pub fn app_get_settings(state: State<SettingsState>) -> Settings {
    state.get()
}

/// Saves the settings from the Settings window. Profiles can be edited this way but not
/// added or removed (see the `app_profile_*` commands); see [`Settings::merged_from_window`].
/// Each feature is then told about the change and reacts only to its own section.
#[tauri::command]
pub fn app_update_settings(app: AppHandle, settings: Settings) -> Result<Settings, String> {
    let settings = app.state::<SettingsState>().get().merged_from_window(settings);
    save(&app, settings)
}

fn save(app: &AppHandle, settings: Settings) -> Result<Settings, String> {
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

/// A profile, with the features that use it.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileInfo {
    #[serde(flatten)]
    profile: Profile,
    /// Feature titles, e.g. ["Selection", "Screenshot"].
    used_by: Vec<&'static str>,
    /// Whether an API key is stored (the key itself is fetched separately).
    has_key: bool,
}

#[tauri::command]
pub fn app_profiles(state: State<SettingsState>, secrets: State<Secrets>) -> Vec<ProfileInfo> {
    let settings = state.get();
    settings
        .profiles
        .iter()
        .map(|profile| ProfileInfo {
            profile: profile.clone(),
            used_by: settings.profile_usage(&profile.id),
            has_key: !secrets.get(&profile.id).is_empty(),
        })
        .collect()
}

/// Adds a profile (its id is chosen here); `use_for` = a feature id that switches to it at
/// once, when it was created from that feature's tab.
#[tauri::command]
pub fn app_profile_add(app: AppHandle, profile: Profile, use_for: Option<String>) -> Result<Profile, String> {
    let mut settings = app.state::<SettingsState>().get();
    let profile = settings.add_profile(profile);
    if let Some(feature) = use_for {
        let kinds: Vec<_> = settings.profiles.iter().map(|p| (p.id.clone(), p.kind)).collect();
        for (id, choice) in settings.features.llm_choices_mut() {
            if id == feature {
                let old_kind = kinds.iter().find(|(id, _)| Some(id) == choice.profile.as_ref()).map(|(_, kind)| *kind);
                if old_kind != Some(profile.kind) {
                    choice.model.clear(); // a model of the other service: back to the default
                }
                choice.profile = Some(profile.id.clone());
            }
        }
    }
    save(&app, settings)?;
    Ok(profile)
}

fn known(state: &SettingsState, id: &str) -> Result<(), String> {
    match state.get().profiles.iter().any(|p| p.id == id) {
        true => Ok(()),
        false => Err("No such profile.".into()),
    }
}

#[tauri::command]
pub fn app_profile_get_key(id: String, state: State<SettingsState>, secrets: State<Secrets>) -> Result<String, String> {
    known(&state, &id)?;
    Ok(secrets.get(&id))
}

/// Changes the key of every feature that uses profile `id` (the UI says so first).
#[tauri::command]
pub fn app_profile_set_key(id: String, key: String, state: State<SettingsState>, secrets: State<Secrets>) -> Result<(), String> {
    known(&state, &id)?;
    secrets.set(&id, &key)
}

/// The models profile `id` can use, asked from its provider now.
#[tauri::command]
pub async fn app_profile_models(app: AppHandle, id: String) -> Result<Vec<ModelInfo>, String> {
    let settings = app.state::<SettingsState>().get();
    let profile = settings.profiles.iter().find(|p| p.id == id).ok_or("No such profile.")?;
    llm::models(&app, profile).await.map_err(|e| e.to_string())
}

/// Sends a tiny request with `choice` (a profile and a model, saved or not); returns the reply.
#[tauri::command]
pub async fn app_test_connection(app: AppHandle, choice: LlmChoice) -> Result<String, String> {
    let settings = app.state::<SettingsState>().get();
    if settings.profile_of(&choice).is_none() {
        return Err("Pick a profile first.".into());
    }
    let provider = llm::provider(&app, &settings, &choice);
    let reply = complete(provider.as_ref(), ChatRequest::single("Reply with exactly the word OK.", "ping"))
        .await
        .map_err(|e| e.to_string())?;
    Ok(reply.trim().chars().take(40).collect())
}

#[tauri::command]
pub fn app_open_settings(app: AppHandle) {
    super::windows::open_settings(&app);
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
