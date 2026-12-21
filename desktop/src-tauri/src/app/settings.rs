//! User preferences, stored as one JSON value in `settings.json` (tauri-plugin-store).
//!
//! Every section has `#[serde(default)]`, so a file written by an older version (missing
//! fields or whole sections) still loads; new features add their own section under
//! [`FeatureSettings`], each with its own [`LlmChoice`] (profile + model). Provider profiles
//! are shared, in `profiles`; their API keys are not stored here but in the OS keychain
//! ([`super::secrets`]).

use std::sync::RwLock;

use langsweet_core::translate::Language;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, Runtime};
use tauri_plugin_store::StoreExt;

pub use super::llm::{LlmChoice, Profile};

const STORE_FILE: &str = "settings.json";
const STORE_KEY: &str = "settings";
pub const CURRENT_VERSION: u32 = 1;
pub const CHANGED_EVENT: &str = "settings://changed";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub version: u32,
    pub general: GeneralSettings,
    /// Provider profiles (service, base URL, API key), shared by all features.
    pub profiles: Vec<Profile>,
    pub features: FeatureSettings,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            version: CURRENT_VERSION,
            general: GeneralSettings::default(),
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
    /// Look for a new version at launch and every few hours ([`super::updater`]).
    pub check_updates: bool,
}

impl Default for GeneralSettings {
    fn default() -> Self {
        Self { primary_language: Language::vietnamese().id, theme: Theme::System, check_updates: true }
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

    /// The settings sent by the Settings window, applied over `self`. Profiles can be edited
    /// there (label, service, base URL) but not added or removed: adding goes through
    /// [`Self::add_profile`] (and the keychain); the version stays as it is.
    pub fn merged_from_window(&self, mut incoming: Settings) -> Settings {
        incoming.version = self.version;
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
    let stored = app.store(STORE_FILE).ok().and_then(|store| store.get(STORE_KEY));
    let settings = stored.map(parse).unwrap_or_default();
    *app.state::<SettingsState>().0.write().unwrap() = settings.clone();
    settings
}

/// The settings in `value`; defaults when it cannot be read.
fn parse(value: serde_json::Value) -> Settings {
    match serde_json::from_value::<Settings>(value) {
        Ok(mut settings) => {
            settings.dedupe_profiles();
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
    use crate::app::llm::{self, ProviderKind};
    use langsweet_core::llm::ProviderConfig;
    use serde_json::json;

    /// A settings.json with two profiles, selection on the local one.
    fn stored() -> serde_json::Value {
        json!({
            "version": 1,
            "general": { "primaryLanguage": "ja", "theme": "dark" },
            "profiles": [
                { "id": "p-claude", "label": "Claude", "kind": "claude" },
                { "id": "p-local", "label": "Custom", "kind": "openAICompatible", "baseURL": "http://localhost:11434/v1" }
            ],
            "features": {
                "selection": { "hotkey": "Ctrl+KeyD", "llm": { "profile": "p-local", "model": "llama3" } },
                "screenshot": { "hotkey": "Alt+KeyS", "llm": { "profile": "p-claude", "model": "" } }
            }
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
        assert_eq!(settings.version, CURRENT_VERSION);
        assert_eq!(settings.general.primary_language, "vi");
        assert_eq!(settings.general.theme, Theme::System);
        assert_eq!(settings.features.selection.hotkey, "Alt+KeyT");
        assert_eq!(settings.features.screenshot.hotkey, "Alt+KeyS");
        // A new install has no profile yet: Settings asks for one.
        assert!(settings.profiles.is_empty());
        assert_eq!(settings.features.selection.llm, LlmChoice::default());
    }

    #[test]
    fn loads_and_round_trips() {
        let settings = parse(stored());
        assert_eq!(settings.general.primary_language, "ja");
        assert_eq!(settings.features.selection.hotkey, "Ctrl+KeyD");
        assert_eq!(
            effective(&settings, &settings.features.selection.llm),
            ProviderConfig::OpenAICompatible { base_url: "http://localhost:11434/v1".into(), model: "llama3".into() }
        );
        assert_eq!(effective(&settings, &settings.features.screenshot.llm), ProviderConfig::Claude { model: String::new() });
        assert_eq!(parse(serde_json::to_value(&settings).unwrap()), settings);
    }

    #[test]
    fn features_choose_independently() {
        let mut settings = parse(stored());
        settings.features.selection.llm.model = "qwen3".into();
        assert_eq!(settings.features.screenshot.llm.model, "");
        settings.features.screenshot.llm.profile = Some("p-local".into());
        assert_eq!(settings.features.selection.llm.model, "qwen3");
        assert_eq!(settings.profile_usage("p-local"), ["Selection", "Screenshot"]);
        assert!(settings.profile_usage("p-claude").is_empty());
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
        assert_eq!(settings.profiles, [work.clone(), local]);

        // A choice whose profile no longer exists falls back to "no profile".
        settings.features.selection.llm.profile = Some("gone".into());
        assert!(settings.profile_of(&settings.features.selection.llm).is_none());
    }

    #[test]
    fn the_window_edits_profiles_but_cannot_add_or_remove_them() {
        let current = parse(stored());
        let mut incoming = current.clone();
        incoming.version = 7;
        incoming.profiles[0].label = "Personal".into();
        incoming.profiles.remove(1);
        incoming.profiles.push(Profile { id: "sneaky".into(), ..Default::default() });
        incoming.features.selection.llm.model = "gpt-5".into();

        let merged = current.merged_from_window(incoming);
        assert_eq!(merged.version, current.version);
        let ids: Vec<&str> = merged.profiles.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(ids, ["p-claude", "p-local"]);
        assert_eq!(merged.profiles[0].label, "Personal");
        assert_eq!(merged.features.selection.llm.model, "gpt-5");
    }

    #[test]
    fn missing_fields_and_sections_fall_back_to_defaults() {
        let settings = parse(json!({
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
    }

    #[test]
    fn unknown_fields_are_ignored_and_garbage_resets() {
        let settings = parse(json!({ "features": { "selection": { "hotkey": "Ctrl+KeyD", "x": 2 }, "live": { "x": 1 } } }));
        assert_eq!(settings.features.selection.hotkey, "Ctrl+KeyD");
        assert_eq!(parse(json!("nonsense")), Settings::default());
    }

    #[test]
    fn json_shape_is_camel_case() {
        let value = serde_json::to_value(parse(stored())).unwrap();
        assert_eq!(value["profiles"][1]["baseURL"], "http://localhost:11434/v1");
        assert_eq!(value["profiles"][1]["kind"], "openAICompatible");
        assert_eq!(value["features"]["selection"]["llm"], json!({ "profile": "p-local", "model": "llama3" }));
        assert_eq!(value["general"]["theme"], "dark");
        assert!(value.get("provider").is_none());
        assert_eq!(parse(json!({ "general": { "theme": "light" } })).general.theme, Theme::Light);
    }
}
