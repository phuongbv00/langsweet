//! Commands of the app shell (prefix `app_` / `shortcuts_`).

use qtranslate_core::llm::{ChatRequest, ClaudeProvider, OpenAICompatibleProvider, complete};
use qtranslate_core::translate::Language;
use serde::Serialize;
use tauri::{AppHandle, Manager, State};
use tauri_plugin_opener::OpenerExt;

use super::secrets::Secrets;
use super::settings::{self, ProviderKind, Settings, SettingsState};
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
}

#[tauri::command]
pub fn app_catalog() -> Catalog {
    Catalog {
        languages: Language::all(),
        claude_presets: ClaudeProvider::PRESET_MODELS.iter().map(|&(id, label)| ModelPreset { id, label }).collect(),
        default_settings: Settings::default(),
        openai_default_base_url: OpenAICompatibleProvider::DEFAULT_BASE_URL,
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

#[tauri::command]
pub fn app_update_settings(app: AppHandle, settings: Settings) -> Result<Settings, String> {
    let previous = settings::update(&app, settings.clone())?;
    if previous.features != settings.features || previous.general != settings.general {
        shortcuts::register_all(&app); // also refreshes the tray labels
    }
    Ok(settings)
}

#[tauri::command]
pub fn app_get_api_key(kind: ProviderKind, secrets: State<Secrets>) -> String {
    secrets.get(kind.key_account())
}

#[tauri::command]
pub fn app_set_api_key(kind: ProviderKind, key: String, secrets: State<Secrets>) -> Result<(), String> {
    secrets.set(kind.key_account(), &key)
}

/// Sends a tiny request with the saved settings; returns the model's reply.
#[tauri::command]
pub async fn app_test_connection(app: AppHandle) -> Result<String, String> {
    let provider = super::current_provider(&app);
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
