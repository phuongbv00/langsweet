//! The rules of [`SttEvent`] as code. An adapter's tests run it against recorded answers of its
//! service with [`listen`] and [`cancel`]; it can check a real session too.

use std::collections::BTreeMap;
use std::time::Duration;

use futures_util::StreamExt;

use super::{ItemId, PcmFrame, Span, SttCapabilities, SttConfig, SttError, SttEvent, SttProvider, SttSession};

/// An utterance, as far as it is known.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Item {
    pub stable: Vec<Span>,
    pub tentative: String,
    pub ended: bool,
}

impl Item {
    pub fn stable_text(&self) -> String {
        text(&self.stable)
    }
}

fn text(spans: &[Span]) -> String {
    spans.iter().map(|s| s.text.as_str()).collect()
}

/// Follows a session event by event; an `Err` says which rule was broken.
#[derive(Debug)]
pub struct Checker {
    capabilities: SttCapabilities,
    items: BTreeMap<ItemId, Item>,
    reconnecting: bool,
}

impl Checker {
    pub fn new(capabilities: SttCapabilities) -> Self {
        Self { capabilities, items: BTreeMap::new(), reconnecting: false }
    }

    /// Every utterance so far, in the order of speech.
    pub fn items(&self) -> &BTreeMap<ItemId, Item> {
        &self.items
    }

    pub fn event(&mut self, event: &SttEvent) -> Result<(), String> {
        match event {
            SttEvent::Transcript { item: id, stable, tentative } => {
                self.spans(*id, stable)?;
                let item = self.items.entry(*id).or_default();
                if item.ended {
                    return Err(format!("item {id} changed after its end"));
                }
                let (before, now) = (item.stable_text(), text(stable));
                if !now.starts_with(&before) {
                    return Err(format!("item {id}: stable text changed from {before:?} to {now:?}"));
                }
                item.stable = stable.clone();
                item.tentative = tentative.clone();
            }
            SttEvent::EndOfUtterance { item: id } => {
                let item = self.items.get_mut(id).ok_or(format!("item {id} ended but never started"))?;
                if item.ended {
                    return Err(format!("item {id} ended twice"));
                }
                if !item.tentative.is_empty() {
                    return Err(format!("item {id} ended with tentative text {:?}", item.tentative));
                }
                item.ended = true;
            }
            SttEvent::Reconnecting if self.reconnecting => return Err("reconnecting twice".into()),
            SttEvent::Reconnecting => self.reconnecting = true,
            SttEvent::Reconnected if !self.reconnecting => return Err("reconnected without reconnecting".into()),
            SttEvent::Reconnected => self.reconnecting = false,
        }
        Ok(())
    }

    fn spans(&self, id: ItemId, spans: &[Span]) -> Result<(), String> {
        let mut last_start = 0;
        for span in spans {
            if span.text.is_empty() {
                return Err(format!("item {id} has an empty span"));
            }
            if span.speaker.is_some() && !self.capabilities.speakers {
                return Err(format!("item {id} has a speaker, but the provider says it has none"));
            }
            if let Some(time) = span.time {
                if time.end_ms < time.start_ms || time.start_ms < last_start {
                    return Err(format!("item {id}: the times of {:?} go backwards", span.text));
                }
                last_start = time.start_ms;
            }
        }
        Ok(())
    }

    /// The session ended without an error.
    pub fn finish(&self) -> Result<(), String> {
        if self.reconnecting {
            return Err("the session ended while reconnecting".into());
        }
        let mut last_start = 0;
        for (id, item) in &self.items {
            if !item.ended {
                return Err(format!("item {id} never ended"));
            }
            if let Some(time) = item.stable.iter().find_map(|s| s.time) {
                if time.start_ms < last_start {
                    return Err(format!("item {id} was spoken before the item numbered before it"));
                }
                last_start = time.start_ms;
            }
        }
        Ok(())
    }
}

/// How a session that kept to the rules went.
#[derive(Debug)]
pub struct Heard {
    pub items: BTreeMap<ItemId, Item>,
    /// The error that stopped it, if any.
    pub error: Option<SttError>,
}

/// Sends `audio` through a whole session, in frames of 100 ms, and checks every event.
/// `timeout` is for the session as a whole.
pub async fn listen(
    provider: &dyn SttProvider,
    config: SttConfig,
    audio: &[i16],
    timeout: Duration,
) -> Result<Heard, String> {
    let capabilities = provider.capabilities();
    let frame = (capabilities.sample_rate / 10) as usize;
    if frame == 0 {
        return Err("the sample rate is too low".into());
    }
    let SttSession { audio: sender, mut events } = provider.open(config);

    let send = async move {
        for frame in audio.chunks(frame) {
            // Closed: the session has stopped, and its last event says why.
            if sender.send(PcmFrame::from(frame)).await.is_err() {
                break;
            }
        }
    };
    let receive = async {
        let mut checker = Checker::new(capabilities);
        let mut error = None;
        while let Some(event) = events.next().await {
            if error.is_some() {
                return Err("the session went on after an error".to_string());
            }
            match event {
                Ok(event) => checker.event(&event)?,
                Err(e) => error = Some(e),
            }
        }
        // Closes `audio`, which `send` may still be waiting for.
        drop(events);
        if error.is_none() {
            checker.finish()?;
        }
        Ok(Heard { items: checker.items, error })
    };
    let session = async {
        tokio::pin!(send, receive);
        tokio::select! {
            result = &mut receive => result,
            () = &mut send => receive.await,
        }
    };
    tokio::time::timeout(timeout, session).await.map_err(|_| "the session did not end in time".to_string())?
}

/// Checks that dropping the events of a new session cancels it.
pub async fn cancel(provider: &dyn SttProvider, config: SttConfig, timeout: Duration) -> Result<(), String> {
    let SttSession { audio, events } = provider.open(config);
    drop(events);
    tokio::time::timeout(timeout, audio.closed()).await.map_err(|_| "audio stayed open after cancelling".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stt::{FakeStt, LanguageMode, TimeRange};

    const TIMEOUT: Duration = Duration::from_secs(5);

    fn ja() -> SttConfig {
        SttConfig { languages: vec!["ja".into()], ..Default::default() }
    }

    async fn play(fake: &FakeStt) -> Result<Heard, String> {
        listen(fake, ja(), &vec![0; 16_000 * 10], TIMEOUT).await
    }

    /// The scripts have the shape of what an adapter for each service should send, after the
    /// service's documentation. They are not recordings of the services.
    async fn sentences(script: &str, change: impl FnOnce(&mut SttCapabilities)) -> Vec<String> {
        let mut fake = FakeStt::from_jsonl(script).unwrap();
        change(&mut fake.capabilities);
        cancel(&fake, ja(), TIMEOUT).await.unwrap();
        let heard = play(&fake).await.unwrap();
        assert_eq!(heard.error, None);
        heard.items.values().map(Item::stable_text).collect()
    }

    const EXPECTED: [&str; 2] = ["来週までに仕様書を送ってください。", "ちょっと難しいかもしれません。"];

    #[tokio::test]
    async fn whole_text_replaced_like_apple() {
        let heard = sentences(include_str!("fixtures/apple.jsonl"), |c| {
            c.languages = LanguageMode::One;
            c.endpointing = false;
            c.speakers = false;
        });
        assert_eq!(heard.await, EXPECTED);
    }

    #[tokio::test]
    async fn tokens_with_speakers_like_soniox() {
        assert_eq!(sentences(include_str!("fixtures/soniox.jsonl"), |_| ()).await, EXPECTED);
    }

    #[tokio::test]
    async fn several_finals_and_a_reconnection_like_deepgram() {
        assert_eq!(sentences(include_str!("fixtures/deepgram.jsonl"), |_| ()).await, EXPECTED);
    }

    #[tokio::test]
    async fn finished_out_of_order_like_openai() {
        assert_eq!(sentences(include_str!("fixtures/openai.jsonl"), |c| c.speakers = false).await, EXPECTED);
    }

    #[tokio::test]
    async fn an_error_ends_the_session() {
        let script = r#"{"atMs": 0, "event": {"type": "transcript", "item": 1, "tentative": "来週"}}
            {"atMs": 300, "error": {"kind": "unauthorized"}}"#;
        // Much more audio than the channel holds: sending must not hang.
        let heard = play(&FakeStt::from_jsonl(script).unwrap()).await.unwrap();
        assert_eq!(heard.error, Some(SttError::Unauthorized));
        assert_eq!(heard.items[&1].tentative, "来週");
    }

    #[tokio::test]
    async fn a_missing_language_is_reported_as_an_event() {
        let mut fake = FakeStt::default();
        fake.capabilities.languages = LanguageMode::One;
        let heard = listen(&fake, SttConfig::default(), &[0; 1600], TIMEOUT).await.unwrap();
        assert_eq!(heard.error, Some(SttError::LanguageRequired));
    }

    fn span(text: &str) -> Span {
        Span { text: text.into(), ..Default::default() }
    }

    fn at(text: &str, start_ms: u64, end_ms: u64) -> Span {
        Span { time: Some(TimeRange { start_ms, end_ms }), ..span(text) }
    }

    fn says(item: ItemId, stable: &[Span], tentative: &str) -> SttEvent {
        SttEvent::Transcript { item, stable: stable.to_vec(), tentative: tentative.into() }
    }

    /// Runs the events and the end of the session through a checker without speakers.
    fn check(events: &[SttEvent]) -> Result<(), String> {
        let mut capabilities = FakeStt::default().capabilities;
        capabilities.speakers = false;
        let mut checker = Checker::new(capabilities);
        events.iter().try_for_each(|e| checker.event(e))?;
        checker.finish()
    }

    #[test]
    fn accepts_an_empty_utterance() {
        assert_eq!(check(&[says(1, &[], "ah"), says(1, &[], ""), SttEvent::EndOfUtterance { item: 1 }]), Ok(()));
    }

    #[test]
    fn every_broken_rule_is_found() {
        let end = |item| SttEvent::EndOfUtterance { item };
        let speaker = Span { speaker: Some("1".into()), ..span("a") };
        let cases: Vec<(Vec<SttEvent>, &str)> = vec![
            (vec![says(1, &[span("abc")], ""), says(1, &[span("abd")], "")], "stable text changed"),
            (vec![says(1, &[span("a")], ""), end(1), says(1, &[span("ab")], "")], "changed after its end"),
            (vec![says(1, &[span("a")], ""), end(1), end(1)], "ended twice"),
            (vec![end(1)], "never started"),
            (vec![says(1, &[span("a")], "b"), end(1)], "ended with tentative text"),
            (vec![says(1, &[span("a")], "")], "never ended"),
            (vec![says(1, &[span("")], "")], "empty span"),
            (vec![says(1, &[speaker], "")], "has a speaker"),
            (vec![says(1, &[at("a", 20, 10)], "")], "go backwards"),
            (vec![says(1, &[at("a", 20, 30), at("b", 10, 40)], "")], "go backwards"),
            (vec![says(1, &[at("a", 50, 60)], ""), end(1), says(2, &[at("b", 10, 20)], ""), end(2)], "spoken before"),
            (vec![SttEvent::Reconnected], "without reconnecting"),
            (vec![SttEvent::Reconnecting, SttEvent::Reconnecting], "reconnecting twice"),
            (vec![SttEvent::Reconnecting], "ended while reconnecting"),
        ];
        for (events, expected) in cases {
            let error = check(&events).expect_err(expected);
            assert!(error.contains(expected), "expected {expected:?}, got {error:?}");
        }
    }

    /// Never ends, never closes its audio: what a faulty adapter could do.
    struct Stuck(std::sync::Mutex<Vec<tokio::sync::mpsc::Receiver<PcmFrame>>>);

    impl SttProvider for Stuck {
        fn display_name(&self) -> String {
            "Stuck".into()
        }
        fn capabilities(&self) -> SttCapabilities {
            FakeStt::default().capabilities
        }
        fn open(&self, _: SttConfig) -> SttSession {
            let (audio, frames) = tokio::sync::mpsc::channel(1);
            self.0.lock().unwrap().push(frames);
            SttSession { audio, events: Box::pin(futures_util::stream::pending()) }
        }
    }

    #[tokio::test]
    async fn a_stuck_session_times_out() {
        let stuck = Stuck(Default::default());
        let short = Duration::from_millis(20);
        assert!(listen(&stuck, ja(), &[0; 16_000], short).await.unwrap_err().contains("did not end"));
        assert!(cancel(&stuck, ja(), short).await.unwrap_err().contains("stayed open"));
    }
}
