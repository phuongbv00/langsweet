//! Provider profiles and each feature's model choice.
//!
//! A [`Profile`] is a provider account: service, base URL, and an API key (in the OS keychain
//! under account = the profile id, see [`super::secrets`]). Profiles are shared: they are
//! managed in their own Settings tab, and any number of features may use one.
//!
//! Every feature owns its own [`LlmChoice`] in its settings section: which profile, and which
//! model. So changing one feature's model or profile never affects another feature; editing a
//! profile (its key, base URL…) affects every feature that uses it, which the UI points out.

use std::sync::Arc;

use qtranslate_core::llm::{ChatProvider, OpenAICompatibleProvider, ProviderConfig, build_provider};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};

use super::Http;
use super::secrets::Secrets;
use super::settings::Settings;

/// Id of a profile, also the keychain account of its API key.
pub type ProfileId = String;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ProviderKind {
    #[default]
    Claude,
    #[serde(rename = "openAICompatible")]
    OpenAICompatible,
}

impl ProviderKind {
    /// The keychain account settings v1 kept this provider's key in. Profiles created by the
    /// v1 upgrade use it as their id, so those keys keep working untouched.
    pub fn legacy_key_account(self) -> &'static str {
        match self {
            Self::Claude => "claude-api-key",
            Self::OpenAICompatible => "openai-api-key",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Claude => "Claude",
            Self::OpenAICompatible => "OpenAI-compatible",
        }
    }
}

/// A provider account. Only metadata: the API key is in the OS keychain.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Profile {
    pub id: ProfileId,
    pub label: String,
    pub kind: ProviderKind,
    /// OpenAI-compatible servers only.
    #[serde(rename = "baseURL")]
    pub base_url: String,
}

impl Default for Profile {
    fn default() -> Self {
        Self {
            id: String::new(),
            label: String::new(),
            kind: ProviderKind::Claude,
            base_url: OpenAICompatibleProvider::DEFAULT_BASE_URL.into(),
        }
    }
}

/// What a feature sends its requests to. Reusable by any feature, which may own several.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LlmChoice {
    /// `None` until the user picks a profile.
    pub profile: Option<ProfileId>,
    /// Model id; empty = the provider's default.
    pub model: String,
}

impl Settings {
    /// The profile `choice` points to, if it (still) exists.
    pub fn profile_of(&self, choice: &LlmChoice) -> Option<&Profile> {
        let id = choice.profile.as_deref()?;
        self.profiles.iter().find(|p| p.id == id)
    }
}

/// The provider settings for `choice`; without a profile, Claude (which then reports a
/// missing key that points to Settings).
pub fn config(profile: Option<&Profile>, model: &str) -> ProviderConfig {
    match profile {
        Some(Profile { kind: ProviderKind::OpenAICompatible, base_url, .. }) => {
            ProviderConfig::OpenAICompatible { base_url: base_url.clone(), model: model.into() }
        }
        _ => ProviderConfig::Claude { model: model.into() },
    }
}

fn key(app: &AppHandle, profile: Option<&Profile>) -> String {
    profile.map(|p| app.state::<Secrets>().get(&p.id)).unwrap_or_default()
}

/// The provider a feature uses, with the key of its profile.
pub fn provider(app: &AppHandle, settings: &Settings, choice: &LlmChoice) -> Arc<dyn ChatProvider> {
    let profile = settings.profile_of(choice);
    build_provider(&config(profile, &choice.model), &key(app, profile), app.state::<Http>().0.clone())
}

/// Whether `choice` has no profile, or a Claude profile without an API key (errors then point to Settings).
pub fn missing_claude_key(app: &AppHandle, settings: &Settings, choice: &LlmChoice) -> bool {
    match settings.profile_of(choice) {
        None => true,
        Some(profile) => profile.kind == ProviderKind::Claude && key(app, Some(profile)).is_empty(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_follows_the_profile() {
        let mut profile = Profile { id: "p".into(), label: "Local".into(), ..Default::default() };
        assert_eq!(config(Some(&profile), "claude-opus-5-5"), ProviderConfig::Claude { model: "claude-opus-5-5".into() });
        profile.kind = ProviderKind::OpenAICompatible;
        profile.base_url = "http://localhost:11434/v1".into();
        assert_eq!(
            config(Some(&profile), "llama3"),
            ProviderConfig::OpenAICompatible { base_url: "http://localhost:11434/v1".into(), model: "llama3".into() }
        );
        assert_eq!(config(None, ""), ProviderConfig::Claude { model: String::new() });
    }

    #[test]
    fn json_shape() {
        let profile = Profile { id: "p".into(), label: "L".into(), kind: ProviderKind::OpenAICompatible, ..Default::default() };
        let value = serde_json::to_value(&profile).unwrap();
        assert_eq!(value["kind"], "openAICompatible");
        assert_eq!(value["baseURL"], "https://api.openai.com/v1");
        let choice = serde_json::to_value(LlmChoice { profile: Some("p".into()), model: "m".into() }).unwrap();
        assert_eq!(choice, serde_json::json!({ "profile": "p", "model": "m" }));
    }
}
