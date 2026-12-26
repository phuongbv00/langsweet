//! Provider profiles and each feature's model choice.
//!
//! A [`Profile`] is a provider account: service, base URL, and an API key (in the OS keychain
//! under account = the profile id, see [`super::secrets`]). The user creates any number of
//! them in the Providers tab and picks the one in use, which every feature then uses.
//!
//! Every feature owns its own [`LlmChoice`] in its settings section: that profile, and the
//! feature's own model. So changing one feature's model never affects another feature;
//! switching the profile puts every feature on the new one's default model
//! ([`Settings::use_profile`]).

use std::sync::Arc;

use langsweet_core::llm::{ChatProvider, FreeProvider, LlmError, ModelInfo, OpenAICompatibleProvider, ProviderConfig, TokenStore, build_provider, list_models};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};

use super::Http;
use super::secrets::Secrets;
use super::settings::Settings;

/// The server of LangSweet Free (`server/` in the repository), ending in `/v1`. Empty until it
/// is deployed: the app then does not offer it.
const FREE_URL: &str = "https://langsweet-free.buiphuongaptutc.workers.dev/v1";

/// `base_url` of the LangSweet Free profile. Not the server's address, so that it can move; and
/// not a kind of its own, because older versions reset settings with a kind they do not know.
pub const FREE_BASE_URL: &str = "langsweet://free";

/// The id of that profile. Fixed, so the device token (its keychain entry) and with it the
/// day's quota stay when the profile is removed and added again.
pub const FREE_ID: &str = "langsweet-free";

/// Where LangSweet Free is; a debug build can be pointed elsewhere with `LANGSWEET_FREE_URL`.
pub fn free_url() -> Option<String> {
    let url = if cfg!(debug_assertions) { std::env::var("LANGSWEET_FREE_URL").ok() } else { None };
    Some(url.unwrap_or_else(|| FREE_URL.into())).filter(|url| !url.is_empty())
}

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

impl Profile {
    /// The LangSweet Free profile (there is at most one).
    pub fn free() -> Self {
        Self {
            id: FREE_ID.into(),
            label: FreeProvider::NAME.into(),
            kind: ProviderKind::OpenAICompatible,
            base_url: FREE_BASE_URL.into(),
        }
    }

    pub fn is_free(&self) -> bool {
        self.base_url == FREE_BASE_URL
    }
}

/// The device token, in the keychain like an API key.
struct FreeToken(AppHandle);

impl TokenStore for FreeToken {
    fn get(&self) -> String {
        self.0.state::<Secrets>().get(FREE_ID)
    }
    fn set(&self, token: &str) {
        self.0.state::<Secrets>().remember(FREE_ID, token);
    }
}

pub async fn free_provider(app: &AppHandle) -> FreeProvider {
    // From here on the token is cached, so `FreeToken::get` does not wait.
    key(app, Some(&Profile::free())).await;
    FreeProvider::new(app.state::<Http>().0.clone(), &free_url().unwrap_or_default(), Arc::new(FreeToken(app.clone())))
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

/// The key of `profile`, read on a thread that may wait for the user (see [`super::secrets`]).
async fn key(app: &AppHandle, profile: Option<&Profile>) -> String {
    let Some(id) = profile.map(|p| p.id.clone()) else { return String::new() };
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || app.state::<Secrets>().get(&id)).await.unwrap_or_default()
}

/// The provider a feature uses, with the key of its profile.
pub async fn provider(app: &AppHandle, settings: &Settings, choice: &LlmChoice) -> Arc<dyn ChatProvider> {
    let profile = settings.profile_of(choice);
    if profile.is_some_and(Profile::is_free) {
        return Arc::new(free_provider(app).await);
    }
    build_provider(&config(profile, &choice.model), &key(app, profile).await, app.state::<Http>().0.clone())
}

/// The name to show for [`provider`], known without its key.
pub fn provider_name(app: &AppHandle, settings: &Settings, choice: &LlmChoice) -> String {
    let profile = settings.profile_of(choice);
    if profile.is_some_and(Profile::is_free) {
        return FreeProvider::NAME.into();
    }
    build_provider(&config(profile, &choice.model), "", app.state::<Http>().0.clone()).display_name()
}

/// The models `profile` can use, from its provider's `/models` endpoint.
pub async fn models(app: &AppHandle, profile: &Profile) -> Result<Vec<ModelInfo>, LlmError> {
    let client = app.state::<Http>().0.clone();
    list_models(&config(Some(profile), ""), &key(app, Some(profile)).await, client).await
}

/// Whether `choice` has no profile, or a Claude profile without an API key (errors then point to Settings).
pub fn missing_claude_key(app: &AppHandle, settings: &Settings, choice: &LlmChoice) -> bool {
    match settings.profile_of(choice) {
        None => true,
        Some(profile) => profile.kind == ProviderKind::Claude && !app.state::<Secrets>().has(&profile.id),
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
