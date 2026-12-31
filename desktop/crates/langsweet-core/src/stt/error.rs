use serde::{Deserialize, Serialize};

/// Why a session could not start or had to stop. Lost connections that the adapter can restore
/// are not errors ([`super::SttEvent::Reconnecting`]).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, Serialize, Deserialize)]
#[serde(tag = "kind", content = "detail", rename_all = "camelCase")]
pub enum SttError {
    #[error("No API key for speech recognition. Add one in Settings.")]
    MissingApiKey,
    #[error("The speech recognition API key is invalid or lacks permission.")]
    Unauthorized,
    #[error("The speech recognition service has reached its usage limit.")]
    LimitReached,
    #[error("Choose the spoken language first.")]
    LanguageRequired,
    #[error("Speech recognition does not support this language: {0}")]
    UnsupportedLanguage(String),
    /// The engine itself cannot run: no model on this machine, no permission, too old a system.
    #[error("Speech recognition is not available: {0}")]
    Unavailable(String),
    #[error("Lost the connection to the speech recognition service: {0}")]
    Network(String),
    #[error("Speech recognition failed: {0}")]
    Other(String),
}

impl SttError {
    /// The user can fix it in Settings.
    pub fn needs_settings(&self) -> bool {
        matches!(self, Self::MissingApiKey | Self::Unauthorized | Self::LanguageRequired | Self::UnsupportedLanguage(_))
    }
}
