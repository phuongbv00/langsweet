//! User preferences, stored as one JSON value in `settings.json` (tauri-plugin-store).
//!
//! Every section has `#[serde(default)]`, so a file written by an older version (missing
//! fields or whole sections) still loads; new features add their own section under
//! [`FeatureSettings`], each with its own [`LlmChoice`] (profile + model). Provider profiles
//! are shared, in `profiles`; their API keys are not stored here but in the OS keychain
//! ([`super::secrets`]).
//!
//! Version history: 1 had one `provider` shared by every feature. 2 has profiles, and each
//! feature picks one with its own model; both are created once from that `provider` when a
//! v1 file is loaded.

use std::sync::RwLock;

use qtranslate_core::llm::{ClaudeProvider, OpenAICompatibleProvider};
use qtranslate_core::translate::Language;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, Runtime};
use tauri_plugin_store::StoreExt;

pub use super::llm::{LlmChoice, Profile, ProviderKind};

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
    /// Provider profiles (service, base URL, API key), shared by all features.
    pub profiles: Vec<Profile>,
    pub features: FeatureSettings,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            version: CURRENT_VERSION,
            general: GeneralSettings::default(),
            provider: ProviderSettings::default(),
            profiles: Vec::new(),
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
/// Since version 2 there are [`Profile`]s, and each feature picks one with its own model; this
/// section is only read once, to create those when a v1 file is upgraded. It is then written
/// back unchanged, so an older qTranslate still finds the configuration it knew after a downgrade.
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
    /// v1 kept both services' settings and keys, so both become profiles. Their ids are the
    /// keychain accounts v1 used, so the saved keys keep working.
    fn to_profiles(&self) -> Vec<Profile> {
        [ProviderKind::Claude, ProviderKind::OpenAICompatible]
            .into_iter()
            .map(|kind| Profile {
                id: kind.legacy_key_account().into(),
                label: kind.label().into(),
                kind,
                base_url: self.openai_base_url.clone(),
            })
            .collect()
    }

    /// The same provider and model as v1 used, via the matching profile.
    fn to_choice(&self) -> LlmChoice {
        LlmChoice {
            profile: Some(self.kind.legacy_key_account().into()),
            model: match self.kind {
                ProviderKind::Claude => self.claude_model.clone(),
                ProviderKind::OpenAICompatible => self.openai_model.clone(),
            },
        }
    }
}

/// One section per feature. A feature reads only its own section (and the shared profiles).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FeatureSettings {
    pub selection: SelectionSettings,
    pub screenshot: ScreenshotSettings,
}

/// A model choice owned by a feature, for "used by …" in the Profiles tab.
pub struct LlmUse<'a> {
    /// Shown in Settings, e.g. "Selection".
    pub title: &'static str,
    pub choice: &'a LlmChoice,
}

impl FeatureSettings {
    /// Every model choice of every feature. A new feature lists its own here.
    pub fn llm_choices(&self) -> Vec<LlmUse<'_>> {
        vec![
            LlmUse { title: "Selection", choice: &self.selection.llm },
            LlmUse { title: "Screenshot", choice: &self.screenshot.llm },
        ]
    }

    /// The same, by feature id, to change them.
    pub fn llm_choices_mut(&mut self) -> Vec<(&'static str, &mut LlmChoice)> {
        vec![("selection", &mut self.selection.llm), ("screenshot", &mut self.screenshot.llm)]
    }

    /// v1 → v2: every feature starts with what the old shared provider did.
    fn migrate_from_v1(&mut self, choice: &LlmChoice) {
        self.selection.llm = choice.clone();
        self.screenshot.llm = choice.clone();
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SelectionSettings {
    /// Global shortcut, in tauri-plugin-global-shortcut syntax (e.g. "Alt+KeyT").
    pub hotkey: String,
    pub llm: LlmChoice,
}

impl Default for SelectionSettings {
    fn default() -> Self {
        Self { hotkey: "Alt+KeyT".into(), llm: LlmChoice::default() }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ScreenshotSettings {
    /// Global shortcut that starts a screenshot translation.
    pub hotkey: String,
    pub llm: LlmChoice,
}

impl Default for ScreenshotSettings {
    fn default() -> Self {
        Self { hotkey: "Alt+KeyS".into(), llm: LlmChoice::default() }
    }
}

impl Settings {
    /// The titles of the features that use profile `id`.
    pub fn profile_usage(&self, id: &str) -> Vec<&'static str> {
        self.features
            .llm_choices()
            .into_iter()
            .filter(|u| u.choice.profile.as_deref() == Some(id))
            .map(|u| u.title)
            .collect()
    }

    /// Adds a profile (its API key is set separately).
    pub fn add_profile(&mut self, mut profile: Profile) -> Profile {
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or_default();
        profile.id = (0..)
            .map(|n| format!("profile-{:x}", seed + n))
            .find(|id| self.profiles.iter().all(|p| &p.id != id))
            .unwrap();
        profile.label = profile.label.trim().to_string();
        if profile.label.is_empty() {
            profile.label = format!("{} {}", profile.kind.label(), self.profiles.len() + 1);
        }
        self.profiles.push(profile.clone());
        profile
    }

    /// Removes profile `id`. Refused while a feature uses it; the error names those features.
    pub fn remove_profile(&mut self, id: &str) -> Result<Profile, String> {
        let used = self.profile_usage(id);
        if !used.is_empty() {
            return Err(format!("This profile is used by {}. Pick another profile there first.", used.join(", ")));
        }
        let index = self.profiles.iter().position(|p| p.id == id).ok_or("No such profile.")?;
        Ok(self.profiles.remove(index))
    }

    /// The settings sent by the Settings window, applied over `self`. Profiles can be edited
    /// there (label, service, base URL) but not added or removed, which goes through
    /// [`Self::add_profile`] / [`Self::remove_profile`] (and the keychain); the legacy
    /// provider and the version stay as they are.
    pub fn merged_from_window(&self, mut incoming: Settings) -> Settings {
        incoming.version = self.version;
        incoming.provider = self.provider.clone();
        incoming.profiles = self
            .profiles
            .iter()
            .map(|current| match incoming.profiles.iter().find(|p| p.id == current.id) {
                Some(edited) => edited.clone(),
                None => current.clone(),
            })
            .collect();
        incoming
    }

    /// Drops duplicate profile ids (keeping the first).
    fn dedupe_profiles(&mut self) {
        let mut seen = std::collections::HashSet::new();
        self.profiles.retain(|p| seen.insert(p.id.clone()));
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
                settings.profiles = settings.provider.to_profiles();
                let choice = settings.provider.to_choice();
                settings.features.migrate_from_v1(&choice);
            }
            settings.dedupe_profiles();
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
    use crate::app::llm;
    use qtranslate_core::llm::ProviderConfig;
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

    fn effective(settings: &Settings, choice: &LlmChoice) -> ProviderConfig {
        llm::config(settings.profile_of(choice), &choice.model)
    }

    fn new_profile(label: &str, kind: ProviderKind) -> Profile {
        Profile { label: label.into(), kind, ..Default::default() }
    }

    #[test]
    fn defaults() {
        let settings = Settings::default();
        assert_eq!(settings.version, 2);
        assert_eq!(settings.general.primary_language, "vi");
        assert_eq!(settings.general.theme, Theme::System);
        assert_eq!(settings.features.selection.hotkey, "Alt+KeyT");
        assert_eq!(settings.features.screenshot.hotkey, "Alt+KeyS");
        // A new install has no profile yet: Settings asks for one.
        assert!(settings.profiles.is_empty());
        assert_eq!(settings.features.selection.llm, LlmChoice::default());
    }

    #[test]
    fn v1_file_upgrades_to_identical_config_for_every_feature() {
        let (settings, migrated) = super::parse(v1_file());
        assert!(migrated);
        assert_eq!(settings.version, CURRENT_VERSION);

        // Both v1 services become profiles whose ids are the old keychain accounts.
        let ids: Vec<&str> = settings.profiles.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(ids, ["claude-api-key", "openai-api-key"]);
        assert_eq!(settings.profiles[1].base_url, "http://localhost:11434/v1");

        // Each feature does exactly what v1 did.
        let v1 = ProviderConfig::OpenAICompatible { base_url: "http://localhost:11434/v1".into(), model: "llama3".into() };
        assert_eq!(effective(&settings, &settings.features.selection.llm), v1);
        assert_eq!(effective(&settings, &settings.features.screenshot.llm), v1);
        assert_eq!(settings.features.selection.llm.profile.as_deref(), Some("openai-api-key"));

        // Everything else is kept, and the legacy section is written back unchanged.
        assert_eq!(settings.features.selection.hotkey, "Ctrl+KeyD");
        assert_eq!(settings.general.primary_language, "ja");
        assert_eq!(serde_json::to_value(&settings).unwrap()["provider"], v1_file()["provider"]);

        // A v1 Claude setup keeps its model and the old keychain account.
        let settings = parse(json!({ "version": 1, "provider": { "claudeModel": "claude-opus-5-5" } }));
        let choice = &settings.features.screenshot.llm;
        assert_eq!(choice.profile.as_deref(), Some("claude-api-key"));
        assert_eq!(effective(&settings, choice), ProviderConfig::Claude { model: "claude-opus-5-5".into() });
    }

    #[test]
    fn upgrade_happens_once_and_features_are_then_independent() {
        let (mut settings, _) = super::parse(v1_file());
        let own = settings.add_profile(new_profile("Work", ProviderKind::Claude));
        settings.features.screenshot.llm = LlmChoice { profile: Some(own.id.clone()), model: "claude-opus-5-5".into() };
        assert_eq!(settings.features.selection, parse(v1_file()).features.selection);

        // Saved and loaded again: no second copy from the legacy provider.
        let (reloaded, migrated) = super::parse(serde_json::to_value(&settings).unwrap());
        assert!(!migrated);
        assert_eq!(reloaded, settings);

        // Changing selection's model leaves screenshot alone, and the other way round.
        let mut settings = reloaded;
        settings.features.selection.llm.model = "qwen3".into();
        assert_eq!(settings.features.screenshot.llm.model, "claude-opus-5-5");
        settings.features.screenshot.llm.profile = Some("claude-api-key".into());
        assert_eq!(settings.features.selection.llm.profile.as_deref(), Some("openai-api-key"));
        assert_eq!(settings.features.selection.llm.model, "qwen3");
    }

    #[test]
    fn profiles() {
        let mut settings = Settings::default();
        let work = settings.add_profile(new_profile("  Work  ", ProviderKind::Claude));
        assert_eq!(work.label, "Work");
        assert!(work.id.starts_with("profile-"));
        let local = settings.add_profile(new_profile("", ProviderKind::OpenAICompatible));
        assert_ne!(local.id, work.id);
        assert_eq!(local.label, "OpenAI-compatible 2");

        settings.features.selection.llm.profile = Some(work.id.clone());
        settings.features.screenshot.llm.profile = Some(work.id.clone());
        assert_eq!(settings.profile_usage(&work.id), ["Selection", "Screenshot"]);
        assert!(settings.profile_usage(&local.id).is_empty());

        let error = settings.remove_profile(&work.id).unwrap_err();
        assert!(error.contains("Selection, Screenshot"), "{error}");
        assert!(settings.remove_profile("nope").is_err());
        assert_eq!(settings.remove_profile(&local.id).unwrap(), local);
        assert_eq!(settings.profiles, std::slice::from_ref(&work));

        // A choice whose profile no longer exists falls back to "no profile".
        settings.features.selection.llm.profile = Some("gone".into());
        assert!(settings.profile_of(&settings.features.selection.llm).is_none());
    }

    #[test]
    fn the_window_edits_profiles_but_cannot_add_or_remove_them() {
        let (current, _) = super::parse(v1_file());
        let mut incoming = current.clone();
        incoming.version = 7;
        incoming.provider.kind = ProviderKind::Claude;
        incoming.profiles[0].label = "Personal".into();
        incoming.profiles.remove(1);
        incoming.profiles.push(Profile { id: "sneaky".into(), ..Default::default() });
        incoming.features.selection.llm.model = "gpt-5".into();

        let merged = current.merged_from_window(incoming);
        assert_eq!(merged.version, current.version);
        assert_eq!(merged.provider, current.provider);
        let ids: Vec<&str> = merged.profiles.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(ids, ["claude-api-key", "openai-api-key"]);
        assert_eq!(merged.profiles[0].label, "Personal");
        assert_eq!(merged.features.selection.llm.model, "gpt-5");
    }

    #[test]
    fn missing_fields_and_sections_fall_back_to_defaults() {
        let settings = parse(json!({
            "version": 2,
            "general": { "primaryLanguage": "ja" },
            "profiles": [{ "id": "p1", "kind": "openAICompatible" }, { "id": "p1", "label": "dup" }],
            "features": { "selection": { "llm": { "profile": "p1" } } }
        }));
        assert_eq!(settings.general.primary_language, "ja");
        assert_eq!(settings.profiles.len(), 1);
        assert_eq!(settings.profiles[0].base_url, "https://api.openai.com/v1");
        assert_eq!(settings.features.selection.llm.model, "");
        assert_eq!(settings.features.selection.hotkey, "Alt+KeyT");
        assert_eq!(settings.features.screenshot.llm, LlmChoice::default());
        assert_eq!(settings.version, CURRENT_VERSION);
        // No version at all: the v1 layout.
        let settings = parse(json!({ "provider": { "kind": "openAICompatible" } }));
        assert_eq!(settings.features.selection.llm.profile.as_deref(), Some("openai-api-key"));
    }

    #[test]
    fn unknown_fields_are_ignored_and_garbage_resets() {
        let settings = parse(json!({ "version": 2, "features": { "selection": { "hotkey": "Ctrl+KeyD", "x": 2 }, "live": { "x": 1 } } }));
        assert_eq!(settings.features.selection.hotkey, "Ctrl+KeyD");
        assert_eq!(parse(json!("nonsense")), Settings::default());
    }

    #[test]
    fn json_shape_is_camel_case() {
        let (settings, _) = super::parse(v1_file());
        let value = serde_json::to_value(&settings).unwrap();
        assert_eq!(value["provider"]["openAIBaseURL"], "http://localhost:11434/v1");
        assert_eq!(value["profiles"][1]["baseURL"], "http://localhost:11434/v1");
        assert_eq!(value["profiles"][1]["kind"], "openAICompatible");
        assert_eq!(value["features"]["selection"]["llm"], json!({ "profile": "openai-api-key", "model": "llama3" }));
        assert_eq!(value["general"]["theme"], "dark");
        assert_eq!(parse(json!({ "general": { "theme": "light" } })).general.theme, Theme::Light);
    }
}
