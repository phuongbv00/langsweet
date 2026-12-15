//! User preferences, stored as one JSON value in `settings.json` (tauri-plugin-store).
//!
//! Every section has `#[serde(default)]`, so a file written by an older version (missing
//! fields or whole sections) still loads; new features add their own section under
//! [`FeatureSettings`]. API keys are not stored here but in the OS keychain ([`super::secrets`]).

use std::sync::RwLock;

use qtranslate_core::llm::{ClaudeProvider, OpenAICompatibleProvider, ProviderConfig};
use qtranslate_core::translate::Language;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, Runtime};
use tauri_plugin_store::StoreExt;

const STORE_FILE: &str = "settings.json";
const STORE_KEY: &str = "settings";
pub const CURRENT_VERSION: u32 = 1;
pub const CHANGED_EVENT: &str = "settings://changed";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub version: u32,
    pub general: GeneralSettings,
    pub provider: ProviderSettings,
    pub features: FeatureSettings,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            version: CURRENT_VERSION,
            general: GeneralSettings::default(),
            provider: ProviderSettings::default(),
            features: FeatureSettings::default(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GeneralSettings {
    /// Language id text is translated into (text already in it goes to English / Vietnamese).
    pub primary_language: String,
    /// Window appearance; `System` follows the OS light/dark setting.
    pub theme: Theme,
}

impl Default for GeneralSettings {
    fn default() -> Self {
        Self { primary_language: Language::vietnamese().id, theme: Theme::System }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Theme {
    #[default]
    System,
    Light,
    Dark,
}

impl GeneralSettings {
    pub fn primary(&self) -> Language {
        Language::with_id(&self.primary_language).unwrap_or_else(Language::vietnamese)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ProviderKind {
    #[default]
    Claude,
    #[serde(rename = "openAICompatible")]
    OpenAICompatible,
}

impl ProviderKind {
    /// Keychain account holding this provider's API key.
    pub fn key_account(self) -> &'static str {
        match self {
            Self::Claude => "claude-api-key",
            Self::OpenAICompatible => "openai-api-key",
        }
    }
}

/// Both providers' settings are kept, so switching back and forth loses nothing.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ProviderSettings {
    pub kind: ProviderKind,
    pub claude_model: String,
    #[serde(rename = "openAIBaseURL")]
    pub openai_base_url: String,
    #[serde(rename = "openAIModel")]
    pub openai_model: String,
}

impl Default for ProviderSettings {
    fn default() -> Self {
        Self {
            kind: ProviderKind::Claude,
            claude_model: ClaudeProvider::DEFAULT_MODEL.into(),
            openai_base_url: OpenAICompatibleProvider::DEFAULT_BASE_URL.into(),
            openai_model: OpenAICompatibleProvider::DEFAULT_MODEL.into(),
        }
    }
}

impl ProviderSettings {
    pub fn config(&self) -> ProviderConfig {
        match self.kind {
            ProviderKind::Claude => ProviderConfig::Claude { model: self.claude_model.clone() },
            ProviderKind::OpenAICompatible => ProviderConfig::OpenAICompatible {
                base_url: self.openai_base_url.clone(),
                model: self.openai_model.clone(),
            },
        }
    }
}

/// One section per feature.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FeatureSettings {
    pub selection: SelectionSettings,
    pub screenshot: ScreenshotSettings,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SelectionSettings {
    /// Global shortcut, in tauri-plugin-global-shortcut syntax (e.g. "Alt+KeyT").
    pub hotkey: String,
}

impl Default for SelectionSettings {
    fn default() -> Self {
        Self { hotkey: "Alt+KeyT".into() }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ScreenshotSettings {
    /// Global shortcut that starts a screenshot translation.
    pub hotkey: String,
}

impl Default for ScreenshotSettings {
    fn default() -> Self {
        Self { hotkey: "Alt+KeyS".into() }
    }
}

/// In-memory copy of the settings, persisted on every change.
#[derive(Default)]
pub struct SettingsState(RwLock<Settings>);

impl SettingsState {
    pub fn get(&self) -> Settings {
        self.0.read().unwrap().clone()
    }
}

pub fn load<R: Runtime>(app: &AppHandle<R>) -> Settings {
    let stored = app.store(STORE_FILE).ok().and_then(|store| store.get(STORE_KEY));
    let settings = stored.map(parse).unwrap_or_default();
    *app.state::<SettingsState>().0.write().unwrap() = settings.clone();
    settings
}

fn parse(value: serde_json::Value) -> Settings {
    match serde_json::from_value::<Settings>(value) {
        Ok(mut settings) => {
            settings.version = CURRENT_VERSION;
            settings
        }
        Err(error) => {
            log::warn!("settings.json is unreadable, using defaults: {error}");
            Settings::default()
        }
    }
}

/// Saves `settings`, then tells every window. Returns the previous value.
pub fn update<R: Runtime>(app: &AppHandle<R>, settings: Settings) -> Result<Settings, String> {
    let store = app.store(STORE_FILE).map_err(|e| e.to_string())?;
    store.set(STORE_KEY, serde_json::to_value(&settings).map_err(|e| e.to_string())?);
    store.save().map_err(|e| e.to_string())?;
    let previous = std::mem::replace(&mut *app.state::<SettingsState>().0.write().unwrap(), settings.clone());
    let _ = app.emit(CHANGED_EVENT, &settings);
    Ok(previous)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn defaults() {
        let settings = Settings::default();
        assert_eq!(settings.general.primary_language, "vi");
        assert_eq!(settings.general.theme, Theme::System);
        assert_eq!(settings.provider.kind, ProviderKind::Claude);
        assert_eq!(settings.provider.claude_model, "claude-haiku-5-5");
        assert_eq!(settings.features.selection.hotkey, "Alt+KeyT");
        assert_eq!(settings.features.screenshot.hotkey, "Alt+KeyS");
    }

    #[test]
    fn missing_fields_and_sections_fall_back_to_defaults() {
        let settings = parse(json!({ "general": { "primaryLanguage": "ja" }, "provider": { "kind": "openAICompatible" } }));
        assert_eq!(settings.general.primary_language, "ja");
        assert_eq!(settings.provider.kind, ProviderKind::OpenAICompatible);
        assert_eq!(settings.provider.openai_base_url, "https://api.openai.com/v1");
        assert_eq!(settings.features.selection.hotkey, "Alt+KeyT");
        assert_eq!(settings.version, CURRENT_VERSION);
    }

    #[test]
    fn unknown_fields_are_ignored_and_garbage_resets() {
        let settings = parse(json!({ "features": { "selection": { "hotkey": "Ctrl+KeyD" }, "live": { "x": 1 } } }));
        assert_eq!(settings.features.selection.hotkey, "Ctrl+KeyD");
        assert_eq!(parse(json!("nonsense")), Settings::default());
    }

    #[test]
    fn json_shape_is_camel_case() {
        let value = serde_json::to_value(Settings::default()).unwrap();
        assert_eq!(value["provider"]["openAIBaseURL"], "https://api.openai.com/v1");
        assert_eq!(value["provider"]["claudeModel"], "claude-haiku-5-5");
        assert_eq!(value["features"]["selection"]["hotkey"], "Alt+KeyT");
        assert_eq!(value["general"]["theme"], "system");
        assert_eq!(parse(json!({ "general": { "theme": "dark" } })).general.theme, Theme::Dark);
    }

    #[test]
    fn provider_config() {
        let mut provider = ProviderSettings::default();
        assert_eq!(provider.config(), ProviderConfig::Claude { model: "claude-haiku-5-5".into() });
        provider.kind = ProviderKind::OpenAICompatible;
        assert!(matches!(provider.config(), ProviderConfig::OpenAICompatible { .. }));
    }
}
