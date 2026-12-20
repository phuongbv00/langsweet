//! User preferences, stored as one JSON value in `settings.json` (tauri-plugin-store).
//!
//! Every section has `#[serde(default)]`, so a file written by an older version (missing
//! fields or whole sections) still loads; new features add their own section under
//! [`FeatureSettings`], with their own [`LlmEndpoint`]s. API keys are not stored here but in
//! the OS keychain ([`super::secrets`]); `credentials` only lists them (id, label, kind).
//!
//! Version history: 1 had one `provider` shared by every feature. 2 gives each feature its
//! own endpoint, initialised once from that `provider` when a v1 file is loaded.

use std::sync::RwLock;

use qtranslate_core::llm::{ClaudeProvider, OpenAICompatibleProvider};
use qtranslate_core::translate::Language;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, Runtime};
use tauri_plugin_store::StoreExt;

pub use super::llm::{CredentialMeta, LlmEndpoint, ProviderKind};

const STORE_FILE: &str = "settings.json";
const STORE_KEY: &str = "settings";
pub const CURRENT_VERSION: u32 = 2;
pub const CHANGED_EVENT: &str = "settings://changed";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub version: u32,
    pub general: GeneralSettings,
    /// Legacy (v1) shared provider: never read after the upgrade, see [`ProviderSettings`].
    pub provider: ProviderSettings,
    /// The API-key registry, shared by all features. Built-in entries come first.
    pub credentials: Vec<CredentialMeta>,
    pub features: FeatureSettings,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            version: CURRENT_VERSION,
            general: GeneralSettings::default(),
            provider: ProviderSettings::default(),
            credentials: CredentialMeta::builtins(),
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

/// The single provider of settings version 1, shared by every feature.
///
/// Since version 2 each feature owns its [`LlmEndpoint`]; this section is only read once, to
/// initialise those endpoints when a v1 file is upgraded. It is then written back unchanged,
/// so an older qTranslate still finds the configuration it knew after a downgrade.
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
    /// The same configuration as an endpoint: same service, base URL and model, and the
    /// key from the keychain account v1 used for that service.
    pub fn to_endpoint(&self) -> LlmEndpoint {
        LlmEndpoint {
            kind: self.kind,
            base_url: self.openai_base_url.clone(),
            model: match self.kind {
                ProviderKind::Claude => self.claude_model.clone(),
                ProviderKind::OpenAICompatible => self.openai_model.clone(),
            },
            credential: Some(self.kind.builtin_credential().into()),
        }
    }
}

/// One section per feature. A feature reads only its own section.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FeatureSettings {
    pub selection: SelectionSettings,
    pub screenshot: ScreenshotSettings,
}

/// An endpoint owned by a feature, for the credential registry ("used by …").
pub struct EndpointUse<'a> {
    /// Shown in Settings, e.g. "Selection".
    pub title: &'static str,
    pub endpoint: &'a LlmEndpoint,
}

impl FeatureSettings {
    /// Every endpoint of every feature. A new feature lists its own here.
    pub fn endpoints(&self) -> Vec<EndpointUse<'_>> {
        vec![
            EndpointUse { title: "Selection", endpoint: &self.selection.endpoint },
            EndpointUse { title: "Screenshot", endpoint: &self.screenshot.endpoint },
        ]
    }

    /// v1 → v2: every feature starts from a copy of the old shared provider.
    fn migrate_from_v1(&mut self, endpoint: &LlmEndpoint) {
        self.selection.endpoint = endpoint.clone();
        self.screenshot.endpoint = endpoint.clone();
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SelectionSettings {
    /// Global shortcut, in tauri-plugin-global-shortcut syntax (e.g. "Alt+KeyT").
    pub hotkey: String,
    pub endpoint: LlmEndpoint,
}

impl Default for SelectionSettings {
    fn default() -> Self {
        Self { hotkey: "Alt+KeyT".into(), endpoint: LlmEndpoint::default() }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ScreenshotSettings {
    /// Global shortcut that starts a screenshot translation.
    pub hotkey: String,
    pub endpoint: LlmEndpoint,
}

impl Default for ScreenshotSettings {
    fn default() -> Self {
        Self { hotkey: "Alt+KeyS".into(), endpoint: LlmEndpoint::default() }
    }
}

impl Settings {
    /// The titles of the features whose endpoints use credential `id`.
    pub fn credential_usage(&self, id: &str) -> Vec<&'static str> {
        self.features
            .endpoints()
            .into_iter()
            .filter(|u| u.endpoint.credential.as_deref() == Some(id))
            .map(|u| u.title)
            .collect()
    }

    /// Adds a credential to the registry (its secret is set separately).
    pub fn add_credential(&mut self, label: &str, kind: ProviderKind) -> CredentialMeta {
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or_default();
        let id = (0..)
            .map(|n| format!("credential-{:x}", seed + n))
            .find(|id| self.credentials.iter().all(|c| &c.id != id))
            .unwrap();
        let label = label.trim();
        let label = if label.is_empty() { format!("Key {}", self.credentials.len() + 1) } else { label.to_string() };
        let credential = CredentialMeta { id, label, kind };
        self.credentials.push(credential.clone());
        credential
    }

    /// Removes credential `id` from the registry. Refused for built-in credentials and
    /// while a feature uses it; the error names those features.
    pub fn remove_credential(&mut self, id: &str) -> Result<CredentialMeta, String> {
        if CredentialMeta::is_builtin_id(id) {
            return Err("Built-in keys cannot be removed; clear the key instead.".into());
        }
        let used = self.credential_usage(id);
        if !used.is_empty() {
            return Err(format!("This key is used by {}. Pick another key there first.", used.join(", ")));
        }
        let index = self.credentials.iter().position(|c| c.id == id).ok_or("No such key.")?;
        Ok(self.credentials.remove(index))
    }

    /// Puts the built-in credentials first, with their fixed metadata, and drops duplicates.
    fn normalize_credentials(&mut self) {
        let mut credentials = CredentialMeta::builtins();
        for credential in std::mem::take(&mut self.credentials) {
            if credentials.iter().all(|c| c.id != credential.id) {
                credentials.push(credential);
            }
        }
        self.credentials = credentials;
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
    let store = app.store(STORE_FILE).ok();
    let stored = store.as_ref().and_then(|store| store.get(STORE_KEY));
    let (settings, migrated) = stored.map(parse).unwrap_or_default();
    if migrated && let Some(store) = store {
        // Saved right away, so the copy from the v1 provider happens exactly once.
        if let Ok(value) = serde_json::to_value(&settings) {
            store.set(STORE_KEY, value);
            if let Err(error) = store.save() {
                log::warn!("could not save the upgraded settings: {error}");
            }
        }
    }
    *app.state::<SettingsState>().0.write().unwrap() = settings.clone();
    settings
}

/// The settings in `value`, and whether they were upgraded from version 1.
fn parse(value: serde_json::Value) -> (Settings, bool) {
    // A file without a version predates versioning, i.e. it has the v1 layout.
    let stored_version = value.get("version").and_then(|v| v.as_u64()).unwrap_or(1);
    match serde_json::from_value::<Settings>(value) {
        Ok(mut settings) => {
            let migrated = stored_version < 2;
            if migrated {
                let endpoint = settings.provider.to_endpoint();
                settings.features.migrate_from_v1(&endpoint);
            }
            settings.normalize_credentials();
            settings.version = CURRENT_VERSION;
            (settings, migrated)
        }
        Err(error) => {
            log::warn!("settings.json is unreadable, using defaults: {error}");
            (Settings::default(), false)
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

    fn parse(value: serde_json::Value) -> Settings {
        super::parse(value).0
    }

    /// A settings.json as written by version 0.4 (settings version 1).
    fn v1_file() -> serde_json::Value {
        json!({
            "version": 1,
            "general": { "primaryLanguage": "ja", "theme": "dark" },
            "provider": {
                "kind": "openAICompatible",
                "claudeModel": "claude-sonnet-5-5",
                "openAIBaseURL": "http://localhost:11434/v1",
                "openAIModel": "llama3"
            },
            "features": { "selection": { "hotkey": "Ctrl+KeyD" }, "screenshot": { "hotkey": "Alt+KeyS" } }
        })
    }

    #[test]
    fn defaults() {
        let settings = Settings::default();
        assert_eq!(settings.version, 2);
        assert_eq!(settings.general.primary_language, "vi");
        assert_eq!(settings.general.theme, Theme::System);
        assert_eq!(settings.features.selection.hotkey, "Alt+KeyT");
        assert_eq!(settings.features.screenshot.hotkey, "Alt+KeyS");
        for endpoint in [&settings.features.selection.endpoint, &settings.features.screenshot.endpoint] {
            assert_eq!(endpoint.kind, ProviderKind::Claude);
            assert_eq!(endpoint.model, "claude-haiku-5-5");
            assert_eq!(endpoint.credential.as_deref(), Some("claude-api-key"));
        }
        assert_eq!(settings.credentials, CredentialMeta::builtins());
    }

    #[test]
    fn v1_file_upgrades_to_identical_config_for_every_feature() {
        let (settings, migrated) = super::parse(v1_file());
        assert!(migrated);
        assert_eq!(settings.version, CURRENT_VERSION);
        let expected = LlmEndpoint {
            kind: ProviderKind::OpenAICompatible,
            base_url: "http://localhost:11434/v1".into(),
            model: "llama3".into(),
            credential: Some("openai-api-key".into()),
        };
        assert_eq!(settings.features.selection.endpoint, expected);
        assert_eq!(settings.features.screenshot.endpoint, expected);
        // The provider config is exactly what v1 built.
        let v1: ProviderSettings = serde_json::from_value(v1_file()["provider"].clone()).unwrap();
        assert_eq!(
            settings.features.selection.endpoint.config(),
            qtranslate_core::llm::ProviderConfig::OpenAICompatible {
                base_url: v1.openai_base_url.clone(),
                model: v1.openai_model.clone()
            }
        );
        // Everything else is kept, and the legacy section is written back unchanged.
        assert_eq!(settings.features.selection.hotkey, "Ctrl+KeyD");
        assert_eq!(settings.general.primary_language, "ja");
        assert_eq!(settings.provider, v1);
        assert_eq!(serde_json::to_value(&settings).unwrap()["provider"], v1_file()["provider"]);

        // A v1 Claude setup keeps its model and the old keychain account.
        let (settings, _) = super::parse(json!({ "version": 1, "provider": { "claudeModel": "claude-opus-5-5" } }));
        assert_eq!(settings.features.screenshot.endpoint.model, "claude-opus-5-5");
        assert_eq!(settings.features.screenshot.endpoint.credential.as_deref(), Some("claude-api-key"));
    }

    #[test]
    fn upgrade_happens_once_and_features_are_then_independent() {
        let (mut settings, _) = super::parse(v1_file());
        settings.features.screenshot.endpoint.model = "gpt-5".into();
        let own = settings.add_credential("Screenshot key", ProviderKind::OpenAICompatible);
        settings.features.screenshot.endpoint.credential = Some(own.id.clone());

        let selection_before = parse(v1_file()).features.selection;
        assert_eq!(settings.features.selection, selection_before);

        // Saved and loaded again: no second copy from the legacy provider.
        let (reloaded, migrated) = super::parse(serde_json::to_value(&settings).unwrap());
        assert!(!migrated);
        assert_eq!(reloaded, settings);
        assert_eq!(reloaded.features.screenshot.endpoint.model, "gpt-5");
        assert_eq!(reloaded.features.selection.endpoint.model, "llama3");

        // And the other way round.
        let mut settings = reloaded;
        settings.features.selection.endpoint = LlmEndpoint::for_kind(ProviderKind::Claude);
        assert_eq!(settings.features.screenshot.endpoint.model, "gpt-5");
        assert_eq!(settings.features.screenshot.endpoint.credential, Some(own.id));
    }

    #[test]
    fn credential_registry() {
        let mut settings = Settings::default();
        let added = settings.add_credential("  Work  ", ProviderKind::Claude);
        assert_eq!(added.label, "Work");
        assert!(!CredentialMeta::is_builtin_id(&added.id));
        assert_eq!(settings.credentials.len(), 3);
        let second = settings.add_credential("", ProviderKind::Claude);
        assert_ne!(second.id, added.id);

        assert_eq!(settings.credential_usage("claude-api-key"), ["Selection", "Screenshot"]);
        settings.features.selection.endpoint.credential = Some(added.id.clone());
        assert_eq!(settings.credential_usage(&added.id), ["Selection"]);
        assert_eq!(settings.credential_usage("claude-api-key"), ["Screenshot"]);

        let error = settings.remove_credential(&added.id).unwrap_err();
        assert!(error.contains("Selection"), "{error}");
        assert!(settings.remove_credential("claude-api-key").is_err());
        assert!(settings.remove_credential("openai-api-key").is_err()); // built-in, even unused
        assert!(settings.remove_credential("nope").is_err());

        settings.features.selection.endpoint.credential = None;
        assert_eq!(settings.remove_credential(&added.id).unwrap(), added);
        assert!(settings.credentials.iter().all(|c| c.id != added.id));
    }

    #[test]
    fn builtin_credentials_are_always_listed_first() {
        let settings = parse(json!({
            "version": 2,
            "credentials": [
                { "id": "credential-1", "label": "Mine", "kind": "claude" },
                { "id": "claude-api-key", "label": "Renamed", "kind": "openAICompatible" },
                { "id": "credential-1", "label": "Duplicate", "kind": "claude" }
            ]
        }));
        let ids: Vec<&str> = settings.credentials.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(ids, ["claude-api-key", "openai-api-key", "credential-1"]);
        assert_eq!(settings.credentials[0], CredentialMeta::builtins()[0]);
        assert_eq!(settings.credentials[2].label, "Mine");
    }

    #[test]
    fn missing_fields_and_sections_fall_back_to_defaults() {
        let settings = parse(json!({ "version": 2, "general": { "primaryLanguage": "ja" }, "features": { "selection": { "endpoint": { "kind": "openAICompatible" } } } }));
        assert_eq!(settings.general.primary_language, "ja");
        let endpoint = &settings.features.selection.endpoint;
        assert_eq!(endpoint.kind, ProviderKind::OpenAICompatible);
        assert_eq!(endpoint.base_url, "https://api.openai.com/v1");
        assert_eq!(settings.features.selection.hotkey, "Alt+KeyT");
        assert_eq!(settings.features.screenshot.endpoint, LlmEndpoint::default());
        assert_eq!(settings.version, CURRENT_VERSION);
        // No version at all: the v1 layout.
        let settings = parse(json!({ "provider": { "kind": "openAICompatible" } }));
        assert_eq!(settings.features.selection.endpoint.kind, ProviderKind::OpenAICompatible);
    }

    #[test]
    fn unknown_fields_are_ignored_and_garbage_resets() {
        let settings = parse(json!({ "version": 2, "features": { "selection": { "hotkey": "Ctrl+KeyD", "x": 2 }, "live": { "x": 1 } } }));
        assert_eq!(settings.features.selection.hotkey, "Ctrl+KeyD");
        assert_eq!(parse(json!("nonsense")), Settings::default());
    }

    #[test]
    fn json_shape_is_camel_case() {
        let value = serde_json::to_value(Settings::default()).unwrap();
        assert_eq!(value["provider"]["openAIBaseURL"], "https://api.openai.com/v1");
        assert_eq!(value["provider"]["claudeModel"], "claude-haiku-5-5");
        assert_eq!(value["features"]["selection"]["hotkey"], "Alt+KeyT");
        assert_eq!(value["features"]["selection"]["endpoint"]["baseURL"], "https://api.openai.com/v1");
        assert_eq!(value["features"]["screenshot"]["endpoint"]["credential"], "claude-api-key");
        assert_eq!(value["credentials"][1]["kind"], "openAICompatible");
        assert_eq!(value["general"]["theme"], "system");
        assert_eq!(parse(json!({ "general": { "theme": "dark" } })).general.theme, Theme::Dark);
    }
}
