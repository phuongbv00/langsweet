use serde::{Deserialize, Serialize};
use tokio::sync::mpsc;

use super::{LanguageMode, PcmFrame, SttCapabilities, SttConfig, SttError, SttEvent, SttProvider, SttSession};

/// Plays a script instead of listening, for tests and previews. The clock is the audio sent, not
/// real time, so the same audio always gives the same events.
#[derive(Debug, Clone)]
pub struct FakeStt {
    pub capabilities: SttCapabilities,
    pub script: Vec<FakeStep>,
}

/// One line of a script: `{"atMs": 500, "event": {…}}` or `{"atMs": 500, "error": {…}}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FakeStep {
    /// Sent once this much audio has arrived, or when the audio ends.
    pub at_ms: u64,
    #[serde(flatten)]
    pub outcome: FakeOutcome,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FakeOutcome {
    Event(SttEvent),
    /// Ends the session; later steps are not played.
    Error(SttError),
}

impl Default for FakeStt {
    /// Hears nothing, and can do everything.
    fn default() -> Self {
        Self {
            capabilities: SttCapabilities {
                sample_rate: 16_000,
                languages: LanguageMode::Hints,
                endpointing: true,
                speakers: true,
                key_terms: true,
            },
            script: Vec::new(),
        }
    }
}

impl FakeStt {
    /// Reads a script with one [`FakeStep`] per line; empty lines are skipped.
    pub fn from_jsonl(jsonl: &str) -> Result<Self, serde_json::Error> {
        let script = jsonl.lines().filter(|l| !l.trim().is_empty()).map(serde_json::from_str).collect::<Result<_, _>>()?;
        Ok(Self { script, ..Self::default() })
    }
}

impl SttProvider for FakeStt {
    fn display_name(&self) -> String {
        "Fake".into()
    }

    fn capabilities(&self) -> SttCapabilities {
        self.capabilities.clone()
    }

    fn open(&self, config: SttConfig) -> SttSession {
        let (audio, mut frames) = mpsc::channel::<PcmFrame>(32);
        let rate = u64::from(self.capabilities.sample_rate);
        let checked = config.check(&self.capabilities);
        let script = self.script.clone();
        let events = async_stream::try_stream! {
            checked?;
            let mut samples = 0u64;
            let mut listening = true;
            for step in script {
                while listening && samples * 1000 < step.at_ms * rate {
                    match frames.recv().await {
                        Some(frame) => samples += frame.len() as u64,
                        None => listening = false,
                    }
                }
                match step.outcome {
                    FakeOutcome::Event(event) => yield event,
                    FakeOutcome::Error(error) => Err(error)?,
                }
            }
            while listening {
                listening = frames.recv().await.is_some();
            }
        };
        SttSession { audio, events: Box::pin(events) }
    }
}

#[cfg(test)]
mod tests {
    use futures_util::{FutureExt, StreamExt};

    use super::*;

    const SCRIPT: &str = r#"
        {"atMs": 200, "event": {"type": "transcript", "item": 1, "tentative": "Hel"}}
        {"atMs": 900, "event": {"type": "endOfUtterance", "item": 1}}
        "#;

    #[tokio::test]
    async fn follows_the_audio_clock() {
        let SttSession { audio, mut events } = FakeStt::from_jsonl(SCRIPT).unwrap().open(SttConfig::default());
        audio.send(vec![0; 1600]).await.unwrap(); // 100 ms
        assert!(events.next().now_or_never().is_none());
        audio.send(vec![0; 1600]).await.unwrap();
        let expected = SttEvent::Transcript { item: 1, stable: vec![], tentative: "Hel".into() };
        assert_eq!(events.next().await, Some(Ok(expected)));
        assert!(events.next().now_or_never().is_none());
        // The end of the audio brings the rest at once.
        drop(audio);
        assert_eq!(events.next().await, Some(Ok(SttEvent::EndOfUtterance { item: 1 })));
        assert_eq!(events.next().await, None);
    }

    #[tokio::test]
    async fn stops_at_an_error() {
        let script = r#"{"atMs": 0, "error": {"kind": "network", "detail": "reset"}}
            {"atMs": 0, "event": {"type": "reconnected"}}"#;
        let session = FakeStt::from_jsonl(script).unwrap().open(SttConfig::default());
        let events: Vec<_> = session.events.collect().await;
        assert_eq!(events, [Err(SttError::Network("reset".into()))]);
    }

    #[test]
    fn rejects_a_broken_script() {
        assert!(FakeStt::from_jsonl(r#"{"atMs": 0}"#).is_err());
        assert!(FakeStt::from_jsonl(r#"{"atMs": 0, "event": {"type": "unknown"}}"#).is_err());
    }
}
