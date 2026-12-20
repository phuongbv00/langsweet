//! LLM endpoints and the shared credential registry.
//!
//! Every feature owns its own [`LlmEndpoint`]s in its settings section (service, model,
//! base URL, which credential) and builds its provider from them with [`provider`], so
//! changing one feature's model or key never affects another feature. Only the secrets are
//! shared: a [`CredentialMeta`] in `Settings.credentials` names a keychain entry (account =
//! its id, see [`super::secrets`]), and any number of endpoints may point at it.

use std::sync::Arc;

use qtranslate_core::llm::{ChatProvider, ClaudeProvider, OpenAICompatibleProvider, ProviderConfig, build_provider};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};

use super::Http;
use super::secrets::Secrets;

/// Id of a credential, also its keychain account.
pub type CredentialId = String;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ProviderKind {
    #[default]
    Claude,
    #[serde(rename = "openAICompatible")]
    OpenAICompatible,
}

impl ProviderKind {
    /// The built-in credential of this kind. These are the keychain accounts used before
    /// credentials existed, so keys saved by older versions keep working untouched.
    pub fn builtin_credential(self) -> &'static str {
        match self {
            Self::Claude => "claude-api-key",
            Self::OpenAICompatible => "openai-api-key",
        }
    }

    pub fn default_model(self) -> &'static str {
        match self {
            Self::Claude => ClaudeProvider::DEFAULT_MODEL,
            Self::OpenAICompatible => OpenAICompatibleProvider::DEFAULT_MODEL,
        }
    }
}

/// One API key in the registry. Only metadata: the secret is in the OS keychain.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CredentialMeta {
    pub id: CredentialId,
    pub label: String,
    pub kind: ProviderKind,
}

impl CredentialMeta {
    pub fn builtins() -> Vec<CredentialMeta> {
        vec![
            CredentialMeta {
                id: ProviderKind::Claude.builtin_credential().into(),
                label: "Claude".into(),
                kind: ProviderKind::Claude,
            },
            CredentialMeta {
                id: ProviderKind::OpenAICompatible.builtin_credential().into(),
                label: "OpenAI-compatible".into(),
                kind: ProviderKind::OpenAICompatible,
            },
        ]
    }

    pub fn is_builtin_id(id: &str) -> bool {
        Self::builtins().iter().any(|c| c.id == id)
    }
}

/// Where a feature sends its requests. Reusable by any feature, which may own several.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LlmEndpoint {
    pub kind: ProviderKind,
    /// Used by OpenAI-compatible servers only; kept when switching to Claude and back.
    #[serde(rename = "baseURL")]
    pub base_url: String,
    pub model: String,
    /// The registry entry holding the API key; `None` sends no key (e.g. a local server).
    pub credential: Option<CredentialId>,
}

impl Default for LlmEndpoint {
    fn default() -> Self {
        Self::for_kind(ProviderKind::Claude)
    }
}

impl LlmEndpoint {
    pub fn for_kind(kind: ProviderKind) -> Self {
        Self {
            kind,
            base_url: OpenAICompatibleProvider::DEFAULT_BASE_URL.into(),
            model: kind.default_model().into(),
            credential: Some(kind.builtin_credential().into()),
        }
    }

    pub fn config(&self) -> ProviderConfig {
        match self.kind {
            ProviderKind::Claude => ProviderConfig::Claude { model: self.model.clone() },
            ProviderKind::OpenAICompatible => {
                ProviderConfig::OpenAICompatible { base_url: self.base_url.clone(), model: self.model.clone() }
            }
        }
    }
}

fn key(app: &AppHandle, endpoint: &LlmEndpoint) -> String {
    match &endpoint.credential {
        Some(id) => app.state::<Secrets>().get(id),
        None => String::new(),
    }
}

/// The provider for `endpoint`, with its key from the credential store.
pub fn provider(app: &AppHandle, endpoint: &LlmEndpoint) -> Arc<dyn ChatProvider> {
    build_provider(&endpoint.config(), &key(app, endpoint), app.state::<Http>().0.clone())
}

/// Whether `endpoint` is Claude without an API key (the error then points to Settings).
pub fn missing_claude_key(app: &AppHandle, endpoint: &LlmEndpoint) -> bool {
    endpoint.kind == ProviderKind::Claude && key(app, endpoint).is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtin_credentials_are_the_old_keychain_accounts() {
        let ids: Vec<String> = CredentialMeta::builtins().into_iter().map(|c| c.id).collect();
        assert_eq!(ids, ["claude-api-key", "openai-api-key"]);
        assert!(CredentialMeta::is_builtin_id("claude-api-key"));
        assert!(!CredentialMeta::is_builtin_id("credential-1"));
    }

    #[test]
    fn endpoint_config_and_json_shape() {
        let mut endpoint = LlmEndpoint::default();
        assert_eq!(endpoint.config(), ProviderConfig::Claude { model: "claude-haiku-5-5".into() });
        endpoint.kind = ProviderKind::OpenAICompatible;
        endpoint.model = "llama3".into();
        assert_eq!(
            endpoint.config(),
            ProviderConfig::OpenAICompatible { base_url: "https://api.openai.com/v1".into(), model: "llama3".into() }
        );
        let value = serde_json::to_value(&endpoint).unwrap();
        assert_eq!(value["kind"], "openAICompatible");
        assert_eq!(value["baseURL"], "https://api.openai.com/v1");
        assert_eq!(value["credential"], "claude-api-key");
    }
}
