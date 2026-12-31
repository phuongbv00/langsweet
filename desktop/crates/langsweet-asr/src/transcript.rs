//! From what tinyasr reports about one piece of audio to [`SttEvent`]s.

use langsweet_core::stt::{ItemId, Span, SttEvent, TimeRange};
use tinyasr::{Event, Word};

/// A sentence shown at least this long was said: if it disappears, it is kept.
const TRUSTED_MS: u64 = 800;
/// Marks that end a sentence.
const ENDS: [char; 6] = ['.', '?', '!', '。', '？', '！'];

#[derive(Debug, Default)]
pub struct Transcript {
    /// Written without spaces, which tinyasr takes for having no sentence end.
    spaceless: bool,
    language: String,
    item: ItemId,
    /// The current item was reported and has not ended.
    open: bool,
    /// Where the current piece starts in the session's audio.
    offset_ms: u64,
    last_start_ms: u64,
    /// The words not final yet, as last reported, and since when their text is the same.
    shown: Vec<Word>,
    since_ms: u64,
}

impl Transcript {
    pub fn new() -> Self {
        Self { item: 1, ..Self::default() }
    }

    /// The next events are about a new piece of audio, in `language`.
    pub fn start_piece(&mut self, offset_ms: u64, language: &str) {
        self.spaceless = matches!(language.split('-').next(), Some("ja" | "zh" | "yue"));
        self.language = language.into();
        self.offset_ms = offset_ms;
        self.since_ms = offset_ms;
        self.shown.clear();
    }

    /// `now_ms`: how much of the session's audio has been heard.
    pub fn apply(&mut self, event: Event, now_ms: u64, out: &mut Vec<SttEvent>) {
        match event {
            Event::Commit(words) => {
                self.keep_dropped(&words, now_ms, out);
                self.shown.clear();
                self.since_ms = now_ms;
                self.finish_item(&words, out);
            }
            Event::Partial { open, tail } => {
                let words = [open, tail].concat();
                self.keep_dropped(&words, now_ms, out);
                let text = self.text(&words);
                if text != self.text(&self.shown) {
                    self.since_ms = now_ms;
                    if self.open || !text.is_empty() {
                        self.open = true;
                        out.push(SttEvent::Transcript { item: self.item, stable: Vec::new(), tentative: text });
                    }
                }
                self.shown = words;
            }
            Event::Replace(_) | Event::Eou { .. } => {}
        }
    }

    /// The piece is over and tinyasr has reported everything about it.
    pub fn end_piece(&mut self, now_ms: u64, out: &mut Vec<SttEvent>) {
        self.keep_dropped(&[], now_ms, out);
        self.shown.clear();
        if self.open {
            out.push(SttEvent::Transcript { item: self.item, stable: Vec::new(), tentative: String::new() });
            self.end_item(out);
        }
    }

    /// Makes the sentences final that were shown long enough and that `words`, the new state of
    /// the same audio, leaves out: it starts only after them, with something else.
    fn keep_dropped(&mut self, words: &[Word], now_ms: u64, out: &mut Vec<SttEvent>) {
        if now_ms.saturating_sub(self.since_ms) < TRUSTED_MS {
            return;
        }
        let start = words.first().map_or(f32::INFINITY, |w| w.start);
        let gone = self.shown.iter().take_while(|w| w.end <= start).count();
        let Some(last) = self.shown[..gone].iter().rposition(|w| w.text.ends_with(ENDS)) else { return };
        let dropped = self.shown[..=last].to_vec();
        // The same sentence with another time is not a new one.
        let beginning = |words: &[Word]| self.text(words).chars().take(2).collect::<String>();
        if beginning(&dropped) == beginning(words) {
            return;
        }
        self.shown.drain(..=last);
        self.finish_item(&dropped, out);
    }

    fn finish_item(&mut self, words: &[Word], out: &mut Vec<SttEvent>) {
        let text = self.text(words);
        if text.is_empty() {
            return;
        }
        let ms = |seconds: f32| self.offset_ms + (f64::from(seconds.max(0.0)) * 1000.0) as u64;
        // A piece begins a little before its speech, so its first words may seem to be earlier.
        let start_ms = ms(words[0].start).max(self.last_start_ms);
        let end_ms = ms(words[words.len() - 1].end).max(start_ms);
        self.last_start_ms = start_ms;
        let span = Span { text, time: Some(TimeRange { start_ms, end_ms }), language: Some(self.language.clone()), ..Span::default() };
        out.push(SttEvent::Transcript { item: self.item, stable: vec![span], tentative: String::new() });
        self.end_item(out);
    }

    fn end_item(&mut self, out: &mut Vec<SttEvent>) {
        out.push(SttEvent::EndOfUtterance { item: self.item });
        self.item += 1;
        self.open = false;
    }

    fn text(&self, words: &[Word]) -> String {
        let mut text = String::new();
        for word in words {
            if !word.join && !self.spaceless && !text.is_empty() {
                text.push(' ');
            }
            text.push_str(&word.text);
        }
        // tinyasr adds its own "." or "..." after a "。".
        let text = if self.spaceless { text.trim_end_matches('.') } else { &text };
        text.trim().to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn word(text: &str, start: f32, end: f32) -> Word {
        Word { text: text.into(), start, end, join: false }
    }

    fn partial(words: &[Word]) -> Event {
        Event::Partial { open: words.to_vec(), tail: Vec::new() }
    }

    /// Runs one piece that starts at 1000 ms; gives the finished items and the last tentative text.
    fn run(language: &str, events: Vec<(u64, Event)>, end_ms: u64) -> Vec<(ItemId, String)> {
        let mut transcript = Transcript::new();
        let mut out = Vec::new();
        transcript.start_piece(1000, language);
        for (now, event) in events {
            transcript.apply(event, now, &mut out);
        }
        transcript.end_piece(end_ms, &mut out);
        out.iter()
            .filter_map(|event| match event {
                SttEvent::Transcript { item, stable, .. } if !stable.is_empty() => Some((*item, stable[0].text.clone())),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn keeps_a_sentence_that_disappears() {
        // As tinyasr really reports "おはようございます。来週の…".
        let hello = word("おはようございます。", 0.1, 0.6);
        let next = word("来週の火曜日までに", 1.1, 3.0);
        let all = word("来週の火曜日までに送ってください。.", 1.1, 4.0);
        let events = vec![(1600, partial(&[hello])), (4800, partial(&[next])), (5500, Event::Commit(vec![all]))];
        assert_eq!(run("ja", events, 5500), [(1, "おはようございます。".into()), (2, "来週の火曜日までに送ってください。".into())]);
    }

    #[test]
    fn a_short_guess_may_disappear() {
        let guess = partial(&[word("はい。", 0.0, 0.2)]);
        let events = vec![(1300, guess), (1700, partial(&[word("今日は", 0.4, 0.9)])), (2500, Event::Commit(vec![word("今日は。", 0.4, 1.0)]))];
        assert_eq!(run("ja", events, 2500), [(1, "今日は。".into())]);
    }

    #[test]
    fn a_corrected_sentence_is_not_kept_twice() {
        let events = vec![
            (2000, partial(&[word("使用書を送って。", 0.1, 0.4)])),
            (3500, partial(&[word("使用証を送ってください。", 0.5, 2.0)])),
            (4000, Event::Commit(vec![word("使用証を送ってください。", 0.5, 2.0)])),
        ];
        assert_eq!(run("ja", events, 4000), [(1, "使用証を送ってください。".into())]);
    }

    #[test]
    fn a_sentence_without_a_final_result_is_kept() {
        assert_eq!(run("ja", vec![(1500, partial(&[word("はい。", 0.1, 0.4)]))], 2500), [(1, "はい。".into())]);
    }

    #[test]
    fn sentences_and_times_of_a_language_with_spaces() {
        let mut transcript = Transcript::new();
        let mut out = Vec::new();
        transcript.start_piece(1000, "vi");
        transcript.apply(partial(&[word("Chào", 0.0, 0.2), word("bạn", 0.3, 0.5)]), 1600, &mut out);
        transcript.apply(Event::Commit(vec![word("Chào", 0.0, 0.2), word("bạn.", 0.3, 0.5)]), 2000, &mut out);
        transcript.apply(partial(&[]), 2000, &mut out);
        transcript.end_piece(2500, &mut out);
        let time = Some(TimeRange { start_ms: 1000, end_ms: 1500 });
        let language = Some("vi".into());
        assert_eq!(
            out,
            [
                SttEvent::Transcript { item: 1, stable: vec![], tentative: "Chào bạn".into() },
                SttEvent::Transcript { item: 1, stable: vec![Span { text: "Chào bạn.".into(), time, language, ..Span::default() }], tentative: String::new() },
                SttEvent::EndOfUtterance { item: 1 },
            ]
        );
    }

    #[test]
    fn a_noise_ends_empty() {
        let mut transcript = Transcript::new();
        let mut out = Vec::new();
        transcript.apply(partial(&[word("ah", 0.0, 0.1)]), 200, &mut out);
        transcript.end_piece(300, &mut out);
        assert_eq!(out.last(), Some(&SttEvent::EndOfUtterance { item: 1 }));
        assert_eq!(out[1], SttEvent::Transcript { item: 1, stable: vec![], tentative: String::new() });
    }
}
