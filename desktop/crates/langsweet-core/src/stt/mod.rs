//! Streaming speech-to-text, whatever service or on-device engine does it.
//!
//! Services differ in how they revise text, mark the end of a sentence and stay connected. An
//! adapter ([`SttProvider`]) hides all of that behind the few rules on [`SttEvent`], and says in
//! [`SttCapabilities`] what it cannot do, so nothing else needs to know which one is in use.
//! [`conformance`] checks the rules: every adapter must pass it.

pub mod conformance;
pub mod audio;
mod error;
mod fake;

use std::pin::Pin;

use futures_util::Stream;
use serde::{Deserialize, Serialize};
use tokio::sync::mpsc;

pub use error::SttError;
pub use fake::{FakeOutcome, FakeStep, FakeStt};

/// Mono samples at [`SttCapabilities::sample_rate`], of any length (about 100 ms is usual).
pub type PcmFrame = Vec<i16>;

/// Whether the language must be known before listening.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LanguageMode {
    /// Exactly one language, chosen beforehand.
    One,
    /// One or more, chosen beforehand. With several, [`Span::language`] tells which one was spoken.
    Chosen,
    /// Any number of likely languages; with none, the provider finds out by itself.
    Hints,
}

/// What a provider can do. Callers adapt to this, never to a provider's name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SttCapabilities {
    /// The rate the audio must be sent at, in Hz.
    pub sample_rate: u32,
    pub languages: LanguageMode,
    /// [`SttEvent::EndOfUtterance`] comes soon after the speaker stops. When false it may wait
    /// for the next words, so the caller must watch for pauses itself.
    pub endpointing: bool,
    /// Can tell speakers apart ([`Span::speaker`]).
    pub speakers: bool,
    /// Uses [`SttConfig::key_terms`].
    pub key_terms: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SttConfig {
    /// BCP 47 tags ("ja", "en-US"); how many depends on [`LanguageMode`].
    pub languages: Vec<String>,
    /// Names and terms likely to be said. Ignored by providers without `key_terms`.
    pub key_terms: Vec<String>,
}

impl SttConfig {
    /// For adapters, before they connect: whether these languages suit the provider.
    pub fn check(&self, capabilities: &SttCapabilities) -> Result<(), SttError> {
        match capabilities.languages {
            LanguageMode::One if self.languages.len() != 1 => Err(SttError::LanguageRequired),
            LanguageMode::Chosen if self.languages.is_empty() => Err(SttError::LanguageRequired),
            _ => Ok(()),
        }
    }
}

/// One utterance. Numbers follow the order of speech, even if results come in another order.
pub type ItemId = u64;

/// A stretch of recognized text. Joining an item's spans as they are gives its text, so a span
/// carries its own spaces.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Span {
    pub text: String,
    pub time: Option<TimeRange>,
    /// An opaque label, the same for the same person during the whole session. If a provider
    /// starts counting again after a reconnection, the adapter must make new labels.
    pub speaker: Option<String>,
    /// BCP 47 tag of what was spoken.
    pub language: Option<String>,
}

/// Milliseconds of audio since the session started, also after a reconnection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TimeRange {
    pub start_ms: u64,
    pub end_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum SttEvent {
    /// Everything known about `item` now, never just what is new.
    /// The text of `stable` only grows; `tentative` follows it and may change completely.
    Transcript {
        item: ItemId,
        #[serde(default)]
        stable: Vec<Span>,
        #[serde(default)]
        tentative: String,
    },
    /// `item` will not change any more and has no tentative text left. Every item gets one,
    /// also an item that turned out to be empty.
    EndOfUtterance { item: ItemId },
    /// The connection was lost; the adapter is restoring it. Audio can still be sent.
    Reconnecting,
    Reconnected,
}

/// Ends after the last item has ended, or right after an error.
pub type SttStream = Pin<Box<dyn Stream<Item = Result<SttEvent, SttError>> + Send>>;

/// Dropping `audio` ends the session normally: the provider finishes what it has heard, then
/// `events` ends. Dropping `events` cancels the session at once, which closes `audio`.
pub struct SttSession {
    pub audio: mpsc::Sender<PcmFrame>,
    pub events: SttStream,
}

pub trait SttProvider: Send + Sync {
    /// Human-readable label, e.g. "Soniox · stt-rt-v6".
    fn display_name(&self) -> String;

    fn capabilities(&self) -> SttCapabilities;

    /// Starts listening. Returns at once; a failure to connect comes as the first event.
    fn open(&self, config: SttConfig) -> SttSession;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn languages_must_suit_the_provider() {
        let config = |languages: &[&str]| SttConfig {
            languages: languages.iter().map(|l| l.to_string()).collect(),
            ..Default::default()
        };
        let mut capabilities = FakeStt::default().capabilities();
        capabilities.languages = LanguageMode::One;
        assert_eq!(config(&["ja"]).check(&capabilities), Ok(()));
        assert_eq!(config(&[]).check(&capabilities), Err(SttError::LanguageRequired));
        assert_eq!(config(&["ja", "en"]).check(&capabilities), Err(SttError::LanguageRequired));
        capabilities.languages = LanguageMode::Chosen;
        assert_eq!(config(&[]).check(&capabilities), Err(SttError::LanguageRequired));
        assert_eq!(config(&["ja", "en"]).check(&capabilities), Ok(()));
        capabilities.languages = LanguageMode::Hints;
        assert_eq!(config(&[]).check(&capabilities), Ok(()));
        assert_eq!(config(&["ja", "en"]).check(&capabilities), Ok(()));
    }
}
