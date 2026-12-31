//! User preferences, stored as one JSON value in `settings.json` (tauri-plugin-store).
//!
//! Every section has `#[serde(default)]`, so a file written by an older version (missing
//! fields or whole sections) still loads; new features add their own section under
//! [`FeatureSettings`], each with its own [`LlmChoice`]: its own model, on the one profile
//! every feature uses ([`Settings::use_profile`]). Profiles are in `profiles`; their API keys are not stored here but in the OS keychain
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
    pub live: LiveSettings,
}

impl FeatureSettings {
    /// Every model choice of every feature. A new feature lists its own here.
    pub fn llm_choices(&self) -> Vec<&LlmChoice> {
        vec![&self.selection.llm, &self.screenshot.llm, &self.live.llm]
    }

    /// The same, in the same order, to change them.
    fn llm_choices_mut(&mut self) -> Vec<&mut LlmChoice> {
        vec![&mut self.selection.llm, &mut self.screenshot.llm, &mut self.live.llm]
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

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LiveSettings {
    /// Global shortcut that opens the popup and starts or stops listening.
    pub hotkey: String,
    pub llm: LlmChoice,
    pub audio: LiveAudio,
    /// Its id (`live_microphones`); none, or one that is not there = the system's default.
    pub microphone: Option<String>,
    /// Id of the language that is spoken.
    pub source_language: String,
    /// Id of the language to translate into; none = the primary language.
    pub target_language: Option<String>,
    /// What the user notes about their talks: topic, names, terms.
    pub context: String,
    /// Keep the sound of a talk with its transcript, on this computer.
    pub keep_audio: bool,
}

impl Default for LiveSettings {
    fn default() -> Self {
        Self {
            hotkey: "Alt+KeyL".into(),
            llm: LlmChoice::default(),
            audio: LiveAudio::System,
            microphone: None,
            source_language: "ja".into(),
            target_language: None,
            context: String::new(),
            keep_audio: true,
        }
    }
}

/// What to listen to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LiveAudio {
    /// Everything the computer plays.
    #[default]
    System,
    Microphone,
    /// The others in a call, and the user.
    Both,
}

impl Settings {
    /// Puts LangSweet Free, which is built in, first in the list. The profile in use stays;
    /// without one, it is LangSweet Free from now on, and the result is true.
    fn with_free(&mut self) -> bool {
        self.profiles.retain(|p| !p.is_free());
        self.profiles.insert(0, Profile::free());
        let unset = self.active_profile().is_none();
        self.unify_profile();
        unset
    }

    /// The profile in use: every feature uses the same one, each with its own model.
    pub fn active_profile(&self) -> Option<&Profile> {
        self.features.llm_choices().into_iter().find_map(|choice| self.profile_of(choice))
    }

    /// Switches every feature to profile `id`, each back to the provider's default model
    /// (another provider's models do not exist there). Does nothing to features already on it.
    pub fn use_profile(&mut self, id: Option<&str>) {
        for choice in self.features.llm_choices_mut() {
            if choice.profile.as_deref() != id {
                *choice = LlmChoice { profile: id.map(str::to_string), model: String::new() };
            }
        }
    }

    /// Puts every feature on one existing profile: the one in use, else the first of the
    /// user's own, else LangSweet Free.
    fn unify_profile(&mut self) {
        let own = self.profiles.iter().find(|p| !p.is_free());
        let id = self.active_profile().or(own).or(self.profiles.first()).map(|p| p.id.clone());
        self.use_profile(id.as_deref());
    }

    /// Adds `profile` when its id is empty, else edits the one with that id (its name and base
    /// URL; the service stays). The first profile is used right away. Returns it as stored.
    pub fn save_profile(&mut self, mut profile: Profile) -> Result<Profile, String> {
        profile.label = profile.label.trim().to_string();
        profile.base_url = profile.base_url.trim().to_string();
        if profile.label.is_empty() {
            profile.label = profile.kind.label().into();
        }
        if profile.is_free() || profile.id == super::llm::FREE_ID {
            return Err("LangSweet Free is built in.".into());
        }
        if !profile.id.is_empty() {
            let stored = self.profiles.iter_mut().find(|p| p.id == profile.id).ok_or("This AI service no longer exists.")?;
            stored.label = profile.label;
            stored.base_url = profile.base_url;
            return Ok(stored.clone());
        }
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or_default();
        profile.id = (0..)
            .map(|n| format!("profile-{:x}", seed + n))
            .find(|id| self.profiles.iter().all(|p| &p.id != id))
            .unwrap();
        self.profiles.push(profile.clone());
        self.unify_profile();
        Ok(profile)
    }

    /// Removes profile `id`, but not LangSweet Free; if it was in use, another one takes over.
    pub fn remove_profile(&mut self, id: &str) {
        self.profiles.retain(|p| p.id != id || p.is_free());
        self.unify_profile();
    }

    /// The settings sent by the Settings window, applied over `self`. The version, the
    /// profiles and which one is in use stay as they are (the `app_profile_*` commands change
    /// them); a model picked for another profile than the current one is dropped.
    pub fn merged_from_window(&self, mut incoming: Settings) -> Settings {
        incoming.version = self.version;
        incoming.profiles = self.profiles.clone();
        for (choice, current) in incoming.features.llm_choices_mut().into_iter().zip(self.features.llm_choices()) {
            if choice.profile != current.profile {
                *choice = current.clone();
            }
        }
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

/// Loads the settings; the flag is true when the user is to be welcomed: on the first launch,
/// or when no provider was set up yet (LangSweet Free was then just chosen for them).
pub fn load<R: Runtime>(app: &AppHandle<R>) -> (Settings, bool) {
    let stored = app.store(STORE_FILE).ok().and_then(|store| store.get(STORE_KEY));
    let first_launch = stored.is_none();
    let read = stored.map(read);
    let unreadable = matches!(read, Some(None));
    let mut settings = read.flatten().unwrap_or_default();
    if first_launch {
        settings.general.primary_language = system_language().id;
    }
    let introduce = (super::llm::free_url().is_some() && settings.with_free()) || first_launch;
    *app.state::<SettingsState>().0.write().unwrap() = settings.clone();
    // Not over a file that could not be read: it stays until the user changes something.
    if introduce
        && !unreadable
        && let Err(error) = update(app, settings.clone())
    {
        log::warn!("could not save the first settings: {error}");
    }
    (settings, introduce)
}

/// The language to translate into, guessed from the system's.
fn system_language() -> Language {
    language_from(sys_locale::get_locales())
}

/// The first of the user's languages that LangSweet offers, English only when there is no
/// other: many people run their system in English but read another language best.
fn language_from(locales: impl Iterator<Item = String>) -> Language {
    let english = Language::english();
    locales.filter_map(|locale| Language::from_locale(&locale)).find(|l| *l != english).unwrap_or(english)
}

/// The settings in `value`; none when it cannot be read.
fn read(value: serde_json::Value) -> Option<Settings> {
    match serde_json::from_value::<Settings>(value) {
        Ok(mut settings) => {
            settings.dedupe_profiles();
            settings.unify_profile(); // versions before 0.1.6 had one profile per feature
            settings.version = CURRENT_VERSION;
            Some(settings)
        }
        Err(error) => {
            log::warn!("settings.json is unreadable, using defaults: {error}");
            None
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

    fn parse(value: serde_json::Value) -> Settings {
        read(value).unwrap_or_default()
    }

    /// A settings.json from before 0.1.6: two profiles, selection on the local one.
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
    fn the_first_language_comes_from_the_system() {
        let id = |locales: &[&str]| language_from(locales.iter().map(|l| l.to_string())).id;
        assert_eq!(id(&["vi-VN", "en-VN"]), "vi");
        assert_eq!(id(&["en-VN", "vi-VN", "ja-VN"]), "vi");
        assert_eq!(id(&["en-US"]), "en");
        assert_eq!(id(&["nl-NL"]), "en");
        assert_eq!(id(&[]), "en");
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
        assert_eq!(parse(serde_json::to_value(&settings).unwrap()), settings);
    }

    #[test]
    fn older_settings_move_to_one_profile() {
        let settings = parse(stored());
        assert_eq!(settings.active_profile().unwrap().id, "p-local");
        assert_eq!(settings.features.selection.llm.model, "llama3");
        // Screenshot was on Claude: it follows, with the default model.
        assert_eq!(settings.features.screenshot.llm, LlmChoice { profile: Some("p-local".into()), model: String::new() });

        // A choice whose profile no longer exists does not count.
        let mut value = stored();
        value["features"]["selection"]["llm"]["profile"] = json!("gone");
        assert_eq!(parse(value).active_profile().unwrap().id, "p-claude");
        // Profiles but no choice: the first one.
        let mut value = stored();
        value["features"] = json!({});
        assert_eq!(parse(value).active_profile().unwrap().id, "p-claude");
    }

    #[test]
    fn switching_the_profile_resets_every_model() {
        let mut settings = parse(stored());
        settings.features.screenshot.llm.model = "qwen3".into();
        settings.use_profile(Some("p-local")); // already in use: models stay
        assert_eq!(settings.features.screenshot.llm.model, "qwen3");
        assert_eq!(settings.features.selection.llm.model, "llama3");

        settings.use_profile(Some("p-claude"));
        for choice in settings.features.llm_choices() {
            assert_eq!(choice, &LlmChoice { profile: Some("p-claude".into()), model: String::new() });
        }
    }

    #[test]
    fn profiles() {
        let mut settings = Settings::default();
        let work = settings.save_profile(new_profile("  Work  ", ProviderKind::Claude)).unwrap();
        assert_eq!(work.label, "Work");
        assert!(work.id.starts_with("profile-"));
        assert_eq!(settings.active_profile(), Some(&work)); // the first one is used
        settings.features.selection.llm.model = "claude-opus-5-6".into();

        let local = settings.save_profile(new_profile("", ProviderKind::OpenAICompatible)).unwrap();
        assert_ne!(local.id, work.id);
        assert_eq!(local.label, "OpenAI-compatible");
        assert_eq!(settings.active_profile(), Some(&work));
        assert_eq!(settings.features.selection.llm.model, "claude-opus-5-6");

        let edited = Profile { label: "Home".into(), base_url: " http://x/v1 ".into(), kind: ProviderKind::Claude, ..local.clone() };
        let edited = settings.save_profile(edited).unwrap();
        assert_eq!((edited.label.as_str(), edited.base_url.as_str()), ("Home", "http://x/v1"));
        assert_eq!(edited.kind, ProviderKind::OpenAICompatible);
        assert!(settings.save_profile(Profile { id: "gone".into(), ..Default::default() }).is_err());

        settings.remove_profile(&work.id);
        assert_eq!(settings.active_profile(), Some(&edited));
        assert_eq!(settings.features.selection.llm.model, "");
        settings.remove_profile(&edited.id);
        assert_eq!(settings.features.selection.llm, LlmChoice::default());
    }

    #[test]
    fn langsweet_free_is_built_in() {
        // A new install, or one that never had a provider, translates with it.
        let mut settings = Settings::default();
        assert!(settings.with_free());
        assert_eq!(settings.profiles, [Profile::free()]);
        assert_eq!(settings.active_profile(), Some(&Profile::free()));

        // It cannot be added, edited or removed.
        assert!(settings.save_profile(Profile::free()).is_err());
        assert!(settings.save_profile(Profile { base_url: "http://x/v1".into(), ..Profile::free() }).is_err());
        settings.remove_profile(llm::FREE_ID);
        assert_eq!(settings.active_profile(), Some(&Profile::free()));
    }

    #[test]
    fn an_update_keeps_the_provider_in_use() {
        let mut settings = parse(stored());
        settings.features.selection.llm.model = "m".into();
        let before = settings.clone();
        assert!(!settings.with_free());
        assert_eq!(settings.features, before.features);
        assert!(settings.profiles[0].is_free());
        assert_eq!(settings.profiles[1..], before.profiles);
        // Every launch does it again; one added by hand (0.1.7) moves to the top.
        let once = settings.clone();
        settings.profiles.rotate_left(1);
        assert!(!settings.with_free());
        assert_eq!(settings, once);

        // Another provider of the user's own takes over before LangSweet Free does.
        let own: Vec<_> = before.profiles.iter().map(|p| p.id.clone()).collect();
        let active = settings.active_profile().unwrap().id.clone();
        let other = own.iter().find(|id| **id != active).unwrap();
        settings.remove_profile(&active);
        assert_eq!(settings.active_profile().map(|p| &p.id), Some(other));
        settings.remove_profile(other);
        assert_eq!(settings.active_profile(), Some(&Profile::free()));
    }

    #[test]
    fn the_window_changes_models_but_not_profiles() {
        let current = parse(stored());
        let mut incoming = current.clone();
        incoming.version = 7;
        incoming.profiles[0].label = "Personal".into();
        incoming.profiles.remove(1);
        incoming.features.selection.llm.model = "gpt-5".into();
        // From before a switch: the model belongs to another profile.
        incoming.features.screenshot.llm = LlmChoice { profile: Some("p-claude".into()), model: "claude-opus-5-6".into() };

        let merged = current.merged_from_window(incoming);
        assert_eq!(merged.version, current.version);
        assert_eq!(merged.profiles, current.profiles);
        assert_eq!(merged.features.selection.llm.model, "gpt-5");
        assert_eq!(merged.features.screenshot.llm, current.features.screenshot.llm);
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
        assert_eq!(settings.features.screenshot.llm.model, "");
        assert_eq!(settings.version, CURRENT_VERSION);
    }

    #[test]
    fn unknown_fields_are_ignored_and_garbage_resets() {
        let settings = parse(json!({ "features": { "selection": { "hotkey": "Ctrl+KeyD", "x": 2 }, "later": { "x": 1 } } }));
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
