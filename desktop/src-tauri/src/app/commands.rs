//! Commands of the app shell (prefix `app_` / `shortcuts_`).

use qtranslate_core::llm::{ChatRequest, ClaudeProvider, OpenAICompatibleProvider, complete};
use qtranslate_core::translate::Language;
use serde::Serialize;
use tauri::{AppHandle, Manager, State};
use tauri_plugin_opener::OpenerExt;

use crate::features;

use super::llm::{self, CredentialMeta, LlmEndpoint, ProviderKind};
use super::secrets::Secrets;
use super::settings::{self, Settings, SettingsState};
use super::shortcuts::{self, ShortcutStatus, ShortcutsState};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelPreset {
    id: &'static str,
    label: &'static str,
}

/// Static data the UI needs: languages, model presets, defaults.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Catalog {
    languages: &'static [Language],
    claude_presets: Vec<ModelPreset>,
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
        claude_presets: ClaudeProvider::PRESET_MODELS.iter().map(|&(id, label)| ModelPreset { id, label }).collect(),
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

/// Saves the settings from the Settings window. The credential registry and the legacy
/// provider are owned by the backend (see the `app_credential_*` commands), so the window
/// cannot change them here. Each feature is then told about the change and reacts only to
/// its own section.
#[tauri::command]
pub fn app_update_settings(app: AppHandle, mut settings: Settings) -> Result<Settings, String> {
    let current = app.state::<SettingsState>().get();
    settings.version = current.version;
    settings.provider = current.provider;
    settings.credentials = current.credentials;
    let previous = settings::update(&app, settings.clone())?;
    after_change(&app, &previous, &settings);
    Ok(settings)
}

fn after_change(app: &AppHandle, previous: &Settings, settings: &Settings) {
    let accelerators = |s: &Settings| -> Vec<(&'static str, String)> {
        features::all().iter().flat_map(|f| f.shortcuts(s)).map(|spec| (spec.id, spec.accelerator)).collect()
    };
    if accelerators(previous) != accelerators(settings) {
        shortcuts::register_all(app); // also refreshes the tray labels
    }
    for feature in features::all() {
        feature.on_settings_changed(app, previous, settings);
    }
}

/// A credential of the registry, with the features whose endpoints use it.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CredentialInfo {
    #[serde(flatten)]
    meta: CredentialMeta,
    builtin: bool,
    /// Feature titles, e.g. ["Selection", "Screenshot"].
    used_by: Vec<&'static str>,
    /// Whether a secret is stored (the value itself is fetched separately).
    has_secret: bool,
}

#[tauri::command]
pub fn app_credentials(state: State<SettingsState>, secrets: State<Secrets>) -> Vec<CredentialInfo> {
    let settings = state.get();
    settings
        .credentials
        .iter()
        .map(|meta| CredentialInfo {
            meta: meta.clone(),
            builtin: CredentialMeta::is_builtin_id(&meta.id),
            used_by: settings.credential_usage(&meta.id),
            has_secret: !secrets.get(&meta.id).is_empty(),
        })
        .collect()
}

/// The features using credential `id`.
#[tauri::command]
pub fn app_credential_usage(id: String, state: State<SettingsState>) -> Vec<&'static str> {
    state.get().credential_usage(&id)
}

#[tauri::command]
pub fn app_credential_add(app: AppHandle, label: String, kind: ProviderKind) -> Result<CredentialMeta, String> {
    let mut settings = app.state::<SettingsState>().get();
    let credential = settings.add_credential(&label, kind);
    let previous = settings::update(&app, settings.clone())?;
    after_change(&app, &previous, &settings);
    Ok(credential)
}

/// Refused for built-in keys and while a feature uses the key; the error says which.
#[tauri::command]
pub fn app_credential_remove(app: AppHandle, id: String, secrets: State<Secrets>) -> Result<(), String> {
    let mut settings = app.state::<SettingsState>().get();
    settings.remove_credential(&id)?;
    secrets.set(&id, "")?;
    let previous = settings::update(&app, settings.clone())?;
    after_change(&app, &previous, &settings);
    Ok(())
}

fn known(state: &SettingsState, id: &str) -> Result<(), String> {
    match state.get().credentials.iter().any(|c| c.id == id) {
        true => Ok(()),
        false => Err("No such key.".into()),
    }
}

#[tauri::command]
pub fn app_credential_get_secret(id: String, state: State<SettingsState>, secrets: State<Secrets>) -> Result<String, String> {
    known(&state, &id)?;
    Ok(secrets.get(&id))
}

/// Changes the key for every feature that uses credential `id` (the UI confirms that first).
#[tauri::command]
pub fn app_credential_set_secret(id: String, secret: String, state: State<SettingsState>, secrets: State<Secrets>) -> Result<(), String> {
    known(&state, &id)?;
    secrets.set(&id, &secret)
}

/// Sends a tiny request to `endpoint` (a feature's endpoint as currently shown in Settings,
/// saved or not); returns the model's reply.
#[tauri::command]
pub async fn app_test_connection(app: AppHandle, endpoint: LlmEndpoint) -> Result<String, String> {
    let provider = llm::provider(&app, &endpoint);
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
