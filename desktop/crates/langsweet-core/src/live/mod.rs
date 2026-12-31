//! A running talk: speech events in, lines with their translations out.
//!
//! [`run`] is the whole flow, for any speech-to-text and any language model. The app and the
//! benchmark both use it, so what is measured is what people get.

mod conversation;
mod echo;
mod minutes;

use std::collections::{HashMap, HashSet};
use std::future::pending;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use futures_util::stream::{self, SelectAll, Stream, StreamExt};
use serde::{Deserialize, Serialize};
use tokio::sync::mpsc::UnboundedReceiver;
use tokio::time::Instant;

pub use conversation::{Memory, RECENT};
pub use minutes::minutes;
use conversation::{Conversation, parse};

use crate::llm::{ChatProvider, LlmError, TextStream};
use crate::stt::{ItemId, SttError, SttEvent, SttStream};
use crate::translate::Language;

/// Lines in one request at most, so that a long wait (no provider yet) does not make one huge answer.
const BATCH: usize = 20;

/// Waits before a failed translation is tried again; the last one is repeated.
const RETRY: [Duration; 4] = [Duration::from_secs(2), Duration::from_secs(5), Duration::from_secs(15), Duration::from_secs(30)];

/// An answer that is silent for this long is given up and asked for again. The HTTP client waits
/// longer, but here everything said meanwhile would wait too.
const SILENCE: Duration = Duration::from_secs(30);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LineStatus {
    /// Still being said.
    #[default]
    Speaking,
    /// To be translated.
    Waiting,
    Translating,
    Done,
    /// Said in the target language: no translation.
    Kept,
    /// It could not be translated.
    Error,
}

/// Where a line was heard.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Source {
    /// What the computer plays: the others in a call.
    System,
    /// The user, or everyone in the room.
    Microphone,
}

/// Something that was said, up to a pause.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Line {
    /// 1, 2, 3… in the order of speech.
    pub id: usize,
    pub start_ms: u64,
    /// Final text. When it and `tentative` are empty in the end, it was only noise.
    pub source: String,
    /// Follows `source` and may still change.
    pub tentative: String,
    pub translation: Option<String>,
    pub status: LineStatus,
    /// Later lines made it clearer, and the translation was corrected.
    pub revised: bool,
    /// BCP 47 tag of what was spoken, if the recognizer tells.
    pub language: Option<String>,
    /// Unknown for a recording.
    pub heard_from: Option<Source>,
}

pub enum Translation {
    /// What is said is in the target language already.
    Keep,
    To { provider: Arc<dyn ChatProvider>, target: Language, brief: String, memory: Memory },
}

pub enum Command {
    /// Listen to one more speech session; the ones before go on until they end. `id` comes back
    /// in [`Update::Ended`]; `offset_ms` is when it started, on the clock of the talk.
    Listen { id: u64, events: SttStream, offset_ms: u64, from: Option<Source> },
    /// How to translate from the next line on. Until the first one, lines wait.
    Translate(Translation),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Update {
    /// A line is new or has changed.
    Line(Line),
    /// Why lines are not translated at the moment; `None` once they are again.
    Notice(Option<LlmError>),
    /// Speech session `id` is over.
    Ended { id: u64, error: Option<SttError> },
}

/// Runs a talk until `commands` is closed and everything said by then is translated (or cannot
/// be). Dropping it stops at once.
pub async fn run(mut commands: UnboundedReceiver<Command>, updates: impl FnMut(Update) + Send) {
    let mut talk = Talk {
        updates,
        lines: Vec::new(),
        items: HashMap::new(),
        times: HashMap::new(),
        sessions: HashSet::new(),
        speech: SelectAll::new(),
        translation: None,
        waiting: Vec::new(),
        kept: Vec::new(),
        answer: None,
        notes: None,
        failures: 0,
        retry_at: None,
        blocked: false,
    };
    let mut open = true;
    loop {
        talk.start_answer(open);
        talk.start_notes();
        if !open && talk.speech.is_empty() && talk.answer.is_none() && (talk.waiting.is_empty() || talk.translation.is_none()) {
            return;
        }
        let silent_at = talk.answer.as_ref().map(|answer| answer.heard_at + SILENCE);
        tokio::select! {
            command = commands.recv(), if open => match command {
                Some(command) => talk.command(command),
                None => open = false,
            },
            // `None` once the last session is over; the loop then looks again whether to end.
            heard = talk.speech.next(), if !talk.speech.is_empty() => {
                if let Some(heard) = heard {
                    talk.heard(heard);
                }
            }
            chunk = next(talk.answer.as_mut().map(|a| &mut a.stream)) => talk.answered(chunk),
            chunk = next(talk.notes.as_mut().map(|n| &mut n.stream)) => talk.noted(chunk),
            () = until(silent_at) => {
                talk.failed(LlmError::Network("the model does not answer".into()));
            }
            () = until(talk.retry_at) => talk.retry_at = None,
        }
    }
}

async fn next(stream: Option<&mut TextStream>) -> Option<Result<String, LlmError>> {
    match stream {
        Some(stream) => stream.next().await,
        None => pending().await,
    }
}

async fn until(time: Option<Instant>) {
    match time {
        Some(time) => tokio::time::sleep_until(time).await,
        None => pending().await,
    }
}

struct Heard {
    id: u64,
    offset_ms: u64,
    from: Option<Source>,
    /// `None`: the session is over.
    event: Option<Result<SttEvent, SttError>>,
}

/// An answer that is arriving.
struct Answer {
    stream: TextStream,
    text: String,
    /// The lines it translates.
    lines: Vec<usize>,
    /// When it was asked for, or last went on.
    heard_at: Instant,
}

struct Notes {
    stream: TextStream,
    text: String,
    turns: usize,
}

enum Translating {
    Keep,
    To { provider: Arc<dyn ChatProvider>, conversation: Box<Conversation>, target: Language },
}

struct Talk<F> {
    updates: F,
    /// Line n is at n - 1.
    lines: Vec<Line>,
    items: HashMap<(u64, ItemId), usize>,
    /// From when to when finished lines were said, as far as the recognizer tells.
    times: HashMap<usize, (u64, u64)>,
    /// Speech sessions that have not ended.
    sessions: HashSet<u64>,
    speech: SelectAll<Pin<Box<dyn Stream<Item = Heard> + Send>>>,
    translation: Option<Translating>,
    /// Finished lines without a translation, in order.
    waiting: Vec<usize>,
    /// Lines said in the target language that the conversation with the model does not have yet.
    kept: Vec<usize>,
    /// One answer at a time: the next request needs it as context. Lines that come meanwhile go
    /// together into that next one.
    answer: Option<Answer>,
    notes: Option<Notes>,
    failures: usize,
    retry_at: Option<Instant>,
    /// Only new settings help.
    blocked: bool,
}

impl<F: FnMut(Update) + Send> Talk<F> {
    fn command(&mut self, command: Command) {
        match command {
            Command::Listen { id, events, offset_ms, from } => {
                let heard = move |event| Heard { id, offset_ms, from, event };
                self.sessions.insert(id);
                self.speech.push(Box::pin(events.map(Some).chain(stream::once(async { None })).map(heard)));
            }
            Command::Translate(translation) => {
                self.requeue_answer();
                self.notes = None;
                self.kept.clear();
                let before = match self.translation.take() {
                    Some(Translating::To { conversation, .. }) => Some(conversation),
                    _ => None,
                };
                self.translation = Some(match translation {
                    Translation::Keep => Translating::Keep,
                    Translation::To { provider, target, brief, memory } => {
                        let conversation = match before {
                            Some(mut conversation) => {
                                conversation.change(target.clone(), brief, memory);
                                conversation
                            }
                            None => Box::new(Conversation::new(target.clone(), brief, memory)),
                        };
                        Translating::To { provider, conversation, target }
                    }
                });
                (self.failures, self.retry_at, self.blocked) = (0, None, false);
                (self.updates)(Update::Notice(None));
            }
        }
    }

    fn heard(&mut self, Heard { id, offset_ms, from, event }: Heard) {
        match event {
            Some(Ok(SttEvent::Transcript { item, stable, tentative })) => {
                let line = self.line_of(id, item, offset_ms);
                let line = &mut self.lines[line - 1];
                if let Some(time) = stable.iter().find_map(|s| s.time) {
                    line.start_ms = offset_ms + time.start_ms;
                    let end = stable.iter().rev().find_map(|s| s.time).unwrap_or(time).end_ms;
                    self.times.insert(line.id, (line.start_ms, offset_ms + end));
                }
                line.source = stable.iter().map(|s| s.text.as_str()).collect::<String>().trim().to_string();
                line.tentative = tentative;
                line.language = stable.iter().find_map(|s| s.language.clone()).or(line.language.take());
                line.heard_from = from;
                let line = line.clone();
                (self.updates)(Update::Line(line));
            }
            Some(Ok(SttEvent::EndOfUtterance { item })) => {
                let line = self.line_of(id, item, offset_ms);
                self.finish_line(line);
            }
            Some(Ok(SttEvent::Reconnecting | SttEvent::Reconnected)) => {}
            Some(Err(error)) => self.end_speech(id, Some(error)),
            None => self.end_speech(id, None),
        }
    }

    fn line_of(&mut self, session: u64, item: ItemId, offset_ms: u64) -> usize {
        *self.items.entry((session, item)).or_insert_with(|| {
            let id = self.lines.len() + 1;
            // Until the recognizer tells: not before the line above it.
            let start_ms = self.lines.last().map_or(0, |line| line.start_ms).max(offset_ms);
            self.lines.push(Line { id, start_ms, ..Line::default() });
            id
        })
    }

    fn finish_line(&mut self, id: usize) {
        let line = &mut self.lines[id - 1];
        if line.status != LineStatus::Speaking {
            return;
        }
        // Cut off by an error: what was heard so far is better than nothing.
        if line.source.is_empty() {
            line.source = line.tentative.trim().to_string();
        }
        line.tentative.clear();
        if line.source.is_empty() {
            line.status = LineStatus::Done;
        } else {
            line.status = LineStatus::Waiting;
            self.waiting.push(id);
        }
        self.show(id);
        self.drop_echo(id);
    }

    /// Without headphones the microphone hears what the computer plays too: what both heard at
    /// the same time counts once. Either of the two can be recognized first.
    fn drop_echo(&mut self, id: usize) {
        let echoes = |a: &Line, b: &Line| {
            let (microphone, system) = if a.heard_from == Some(Source::Microphone) { (a, b) } else { (b, a) };
            let (Some(&heard), Some(&played)) = (self.times.get(&microphone.id), self.times.get(&system.id)) else { return None };
            let pair = (microphone.heard_from, system.heard_from) == (Some(Source::Microphone), Some(Source::System));
            (pair && echo::is_echo((&microphone.source, heard), (&system.source, played))).then_some(microphone.id)
        };
        let line = &self.lines[id - 1];
        // Only the latest lines can be from the same time.
        let echo: Vec<usize> = self.lines.iter().rev().take(20).filter_map(|other| echoes(line, other)).collect();
        for id in echo {
            let line = &mut self.lines[id - 1];
            (line.source, line.translation, line.status) = (String::new(), None, LineStatus::Done);
            self.waiting.retain(|&waiting| waiting != id);
            self.kept.retain(|&kept| kept != id);
            self.show(id);
        }
    }

    fn end_speech(&mut self, id: u64, error: Option<SttError>) {
        // The stream also ends after an error, which was reported then.
        if !self.sessions.remove(&id) {
            return;
        }
        let mut open: Vec<usize> = self.items.iter().filter(|((session, _), _)| *session == id).map(|(_, line)| *line).collect();
        open.sort_unstable();
        for line in open {
            self.finish_line(line);
        }
        self.items.retain(|(session, _), _| *session != id);
        (self.updates)(Update::Ended { id, error });
    }

    fn show(&mut self, id: usize) {
        let line = self.lines[id - 1].clone();
        (self.updates)(Update::Line(line));
    }

    fn set_status(&mut self, ids: &[usize], status: LineStatus) {
        for &id in ids {
            self.lines[id - 1].status = status;
            self.show(id);
        }
    }

    /// Lines said in the target language need no translation.
    fn keep_target(&mut self) {
        let Some(Translating::To { target, .. }) = &self.translation else { return };
        let is_target = |id: &usize| self.lines[id - 1].language.as_deref().is_some_and(|l| base(l) == base(&target.id));
        let (kept, waiting): (Vec<_>, Vec<_>) = self.waiting.iter().copied().partition(is_target);
        if !kept.is_empty() {
            self.waiting = waiting;
            self.kept.extend(&kept);
            self.set_status(&kept, LineStatus::Kept);
        }
    }

    /// Asks for the translation of everything that waits, if nothing speaks against it. When no
    /// more commands can come (`open` is false), lines that cannot be translated are given up.
    fn start_answer(&mut self, open: bool) {
        self.keep_target();
        if self.answer.is_some() || self.waiting.is_empty() {
            return;
        }
        if !open && (self.blocked || self.failures > RETRY.len()) {
            let lines = std::mem::take(&mut self.waiting);
            return self.set_status(&lines, LineStatus::Error);
        }
        if self.blocked || self.retry_at.is_some() {
            return;
        }
        let Some(translation) = &mut self.translation else { return };
        let ids: Vec<usize> = match translation {
            Translating::Keep => std::mem::take(&mut self.waiting),
            Translating::To { .. } => self.waiting.drain(..self.waiting.len().min(BATCH)).collect(),
        };
        match translation {
            Translating::Keep => self.set_status(&ids, LineStatus::Kept),
            Translating::To { provider, conversation, .. } => {
                // What was said in between, as if the model had translated it: a question in the
                // target language makes the reply to it clear.
                let (before, after): (Vec<_>, Vec<_>) = std::mem::take(&mut self.kept).into_iter().partition(|&id| id < ids[0]);
                self.kept = after;
                if !before.is_empty() {
                    let said: Vec<_> = before.iter().map(|&id| (id, self.lines[id - 1].source.as_str())).collect();
                    conversation.record_kept(&said);
                }
                let lines: Vec<_> = ids.iter().map(|&id| (id, self.lines[id - 1].source.as_str())).collect();
                let stream = provider.stream(conversation.request(&lines));
                self.answer = Some(Answer { stream, text: String::new(), lines: ids.clone(), heard_at: Instant::now() });
                self.set_status(&ids, LineStatus::Translating);
            }
        }
    }

    fn answered(&mut self, chunk: Option<Result<String, LlmError>>) {
        match chunk {
            Some(Ok(chunk)) => {
                let Some(answer) = &mut self.answer else { return };
                answer.text.push_str(&chunk);
                answer.heard_at = Instant::now();
                let translations = parse(&answer.text, |id| said(&self.lines, id));
                let changed: Vec<usize> = answer.lines.iter().copied().filter(|id| {
                    let line = &mut self.lines[id - 1];
                    if line.source.is_empty() {
                        return false; // an echo, as it turned out
                    }
                    match translations.get(id).filter(|text| !text.is_empty() && line.translation.as_ref() != Some(text)) {
                        Some(text) => line.translation = Some(text.clone()),
                        None => return false,
                    }
                    true
                }).collect();
                changed.into_iter().for_each(|id| self.show(id));
            }
            Some(Err(error)) => self.failed(error),
            None => self.finish_answer(),
        }
    }

    fn finish_answer(&mut self) {
        let Some(answer) = self.answer.take() else { return };
        let translations = parse(&answer.text, |id| said(&self.lines, id));
        if let Some(Translating::To { conversation, .. }) = &mut self.translation {
            let lines: Vec<_> = answer.lines.iter().map(|&id| (id, self.lines[id - 1].source.as_str())).collect();
            conversation.record(&lines, &answer.text);
        }
        for &id in answer.lines.iter().filter(|&&id| !self.lines[id - 1].source.is_empty()).collect::<Vec<_>>() {
            let translated = self.lines[id - 1].translation.is_some();
            self.set_status(&[id], if translated { LineStatus::Done } else { LineStatus::Error });
        }
        // Corrections, shown whole: replacing a sentence word by word would only flicker.
        let first = answer.lines[0];
        for (id, text) in translations.range(first.saturating_sub(RECENT).max(1)..first) {
            let line = &mut self.lines[id - 1];
            if line.status == LineStatus::Done && !text.is_empty() && line.translation.as_ref().is_some_and(|t| t != text) {
                line.translation = Some(text.clone());
                line.revised = true;
                self.show(*id);
            }
        }
        if self.failures > 0 {
            self.failures = 0;
            (self.updates)(Update::Notice(None));
        }
    }

    fn failed(&mut self, error: LlmError) {
        match &error {
            _ if error.needs_settings() => {
                self.requeue_answer();
                self.blocked = true;
            }
            LlmError::RateLimited { .. } | LlmError::Overloaded(_) | LlmError::Network(_) | LlmError::InvalidResponse => {
                self.requeue_answer();
                self.retry_at = Some(Instant::now() + RETRY[self.failures.min(RETRY.len() - 1)]);
                self.failures += 1;
            }
            // Trying these lines again would fail again: go on without them.
            _ => {
                if let Some(answer) = self.answer.take() {
                    for &id in &answer.lines {
                        self.lines[id - 1].translation = None;
                    }
                    self.set_status(&answer.lines, LineStatus::Error);
                }
                self.failures = 1; // so that the next success clears the notice
            }
        }
        (self.updates)(Update::Notice(Some(error)));
    }

    /// Gives up the answer that is arriving; its lines wait again, before the later ones.
    fn requeue_answer(&mut self) {
        let Some(answer) = self.answer.take() else { return };
        for &id in &answer.lines {
            self.lines[id - 1].translation = None;
        }
        self.set_status(&answer.lines, LineStatus::Waiting);
        self.waiting.splice(0..0, answer.lines);
    }

    /// Written on the side, while lines are translated with the full conversation.
    fn start_notes(&mut self) {
        if self.notes.is_some() || self.failures > 0 || self.blocked {
            return;
        }
        if let Some(Translating::To { provider, conversation, .. }) = &self.translation
            && let Some((turns, request)) = conversation.notes_request()
        {
            self.notes = Some(Notes { stream: provider.stream(request), text: String::new(), turns });
        }
    }

    fn noted(&mut self, chunk: Option<Result<String, LlmError>>) {
        match chunk {
            Some(Ok(chunk)) => {
                if let Some(notes) = &mut self.notes {
                    notes.text.push_str(&chunk);
                }
            }
            // The next line's request will tell whether the provider works, then this is tried again.
            Some(Err(_)) => {
                self.notes = None;
                self.failures = self.failures.max(1);
            }
            None => {
                let Some(notes) = self.notes.take() else { return };
                if let Some(Translating::To { conversation, .. }) = &mut self.translation
                    && !notes.text.trim().is_empty()
                {
                    conversation.forget(notes.turns, Some(notes.text.trim().to_string()));
                }
            }
        }
    }
}

/// "zh-Hans" → "zh".
fn base(language: &str) -> &str {
    language.split('-').next().unwrap_or(language)
}

/// What was said in line `id`, a number that the model gave.
fn said(lines: &[Line], id: usize) -> &str {
    id.checked_sub(1).and_then(|i| lines.get(i)).map_or("", |line| &line.source)
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;
    use std::sync::Mutex;

    use futures_util::stream::BoxStream;
    use tokio::sync::mpsc;

    use super::*;
    use crate::llm::ChatRequest;
    use crate::stt::{Span, TimeRange};

    type Reply = Vec<Result<&'static str, LlmError>>;

    /// Answers with the replies in turn, one chunk a second.
    #[derive(Default)]
    struct Model {
        replies: Mutex<VecDeque<Reply>>,
        requests: Mutex<Vec<ChatRequest>>,
    }

    impl ChatProvider for Model {
        fn display_name(&self) -> String {
            "Model".into()
        }
        fn stream(&self, request: ChatRequest) -> TextStream {
            self.requests.lock().unwrap().push(request);
            let reply = self.replies.lock().unwrap().pop_front().expect("an unexpected request");
            Box::pin(stream::iter(reply).then(|chunk| async {
                tokio::time::sleep(Duration::from_secs(1)).await;
                chunk.map(str::to_string)
            }))
        }
    }

    fn model(replies: Vec<Reply>) -> Arc<Model> {
        Arc::new(Model { replies: Mutex::new(replies.into()), requests: Mutex::default() })
    }

    fn translate(model: &Arc<Model>) -> Command {
        Command::Translate(Translation::To {
            provider: model.clone(),
            target: Language::vietnamese(),
            brief: String::new(),
            memory: Memory::Session,
        })
    }

    fn said(item: ItemId, text: &str) -> [Result<SttEvent, SttError>; 2] {
        let time = Some(TimeRange { start_ms: 100, end_ms: 2200 });
        let stable = vec![Span { text: text.into(), time, speaker: None, language: None }];
        [Ok(SttEvent::Transcript { item, stable, tentative: String::new() }), Ok(SttEvent::EndOfUtterance { item })]
    }

    /// Speech with a pause of `gap` seconds before each item.
    fn speech(items: Vec<(u64, Vec<Result<SttEvent, SttError>>)>) -> BoxStream<'static, Result<SttEvent, SttError>> {
        Box::pin(stream::iter(items).then(|(gap, events)| async move {
            tokio::time::sleep(Duration::from_secs(gap)).await;
            stream::iter(events)
        }).flatten())
    }

    /// Runs to the end; returns the lines as they are then, and every update.
    async fn play(commands: Vec<Command>) -> (Vec<Line>, Vec<Update>) {
        let (sender, receiver) = mpsc::unbounded_channel();
        commands.into_iter().for_each(|c| sender.send(c).ok().unwrap());
        drop(sender);
        let mut updates = Vec::new();
        run(receiver, |update| updates.push(update)).await;
        let mut lines = Vec::new();
        for update in &updates {
            if let Update::Line(line) = update {
                if line.id > lines.len() {
                    lines.push(line.clone());
                } else {
                    lines[line.id - 1] = line.clone();
                }
            }
        }
        (lines, updates)
    }

    fn listen(events: SttStream) -> Command {
        Command::Listen { id: 1, events, offset_ms: 1000, from: None }
    }

    fn texts(lines: &[Line]) -> Vec<(&str, LineStatus)> {
        lines.iter().map(|l| (l.translation.as_deref().unwrap_or(""), l.status)).collect()
    }

    #[tokio::test(start_paused = true)]
    async fn later_lines_correct_earlier_ones() {
        let model = model(vec![
            vec![Ok("[1] Gửi giấy "), Ok("sử dụng.")],
            vec![Ok("[2] Bản thiết kế chưa xong.\n[1] Gửi bản "), Ok("đặc tả.")],
        ]);
        let events = speech(vec![(0, said(1, "使用書").into()), (5, said(2, "設計").into())]);
        let (lines, updates) = play(vec![translate(&model), listen(events)]).await;
        assert_eq!(texts(&lines), [("Gửi bản đặc tả.", LineStatus::Done), ("Bản thiết kế chưa xong.", LineStatus::Done)]);
        assert!(lines[0].revised && !lines[1].revised);
        assert_eq!(lines[0].start_ms, 1100);
        // The correction appears whole, never half written.
        assert!(!updates.iter().any(|u| matches!(u, Update::Line(l) if l.translation.as_deref() == Some("Gửi bản"))));
        // The second request holds the first and its answer.
        let requests = model.requests.lock().unwrap();
        assert_eq!(requests[1].messages.len(), 3);
        assert_eq!(updates.last(), Some(&Update::Line(lines[0].clone())));
        assert_eq!(updates.iter().filter(|u| matches!(u, Update::Ended { .. })).count(), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn lines_that_come_during_an_answer_go_together() {
        let model = model(vec![vec![Ok("[1] a"), Ok("\n")], vec![Ok("[2] b\n[3] c")]]);
        let events = speech(vec![(0, said(1, "A").into()), (1, said(2, "B").into()), (0, said(3, "C").into())]);
        let (lines, _) = play(vec![translate(&model), listen(events)]).await;
        assert_eq!(texts(&lines), [("a", LineStatus::Done), ("b", LineStatus::Done), ("c", LineStatus::Done)]);
        assert_eq!(model.requests.lock().unwrap()[1].messages[2].content, "[2] B\n[3] C");
    }

    #[tokio::test(start_paused = true)]
    async fn what_is_said_in_the_target_language_is_kept() {
        let vi = |item, text: &str| {
            let mut events = said(item, text);
            if let Ok(SttEvent::Transcript { stable, .. }) = &mut events[0] {
                stable[0].language = Some("vi-VN".into());
            }
            events
        };
        let model = model(vec![vec![Ok("[1] a")], vec![Ok("[4] d")]]);
        let events = speech(vec![
            (0, said(1, "A").into()),
            (5, vi(2, "Bao giờ xong?").into()),
            (0, vi(3, "Tuần sau à?").into()),
            (0, said(4, "D").into()),
            (5, vi(5, "Vâng.").into()),
        ]);
        let listen = Command::Listen { id: 1, events, offset_ms: 0, from: Some(Source::Microphone) };
        let (lines, _) = play(vec![translate(&model), listen]).await;
        let kept = ("", LineStatus::Kept);
        assert_eq!(texts(&lines), [("a", LineStatus::Done), kept, kept, ("d", LineStatus::Done), kept]);
        assert_eq!((lines[1].source.as_str(), lines[1].language.as_deref()), ("Bao giờ xong?", Some("vi-VN")));
        assert!(lines.iter().all(|l| l.heard_from == Some(Source::Microphone)));
        // Never asked for, but the model knows it when the reply comes.
        let requests = model.requests.lock().unwrap();
        let messages: Vec<_> = requests[1].messages.iter().map(|m| m.content.as_str()).collect();
        let between = "[2] Bao giờ xong?\n[3] Tuần sau à?";
        assert_eq!(messages, ["[1] A", "[1] a", between, between, "[4] D"]);
    }

    #[tokio::test(start_paused = true)]
    async fn an_echo_in_the_microphone_counts_once() {
        let model = model(vec![vec![Ok("[1] x")], vec![Ok("[2] a")], vec![Ok("[3] b")]]);
        let system = speech(vec![(1, said(1, "来週の火曜日までに見積もりを送ります。").into())]);
        // Recognized first, a bit differently; then something of the user's own.
        let echo = speech(vec![(0, said(1, "来週の火曜日まで見積りを送ります。").into()), (4, said(2, "分かりました。").into())]);
        let listen = |id, events, from| Command::Listen { id, events, offset_ms: 0, from: Some(from) };
        let commands = vec![translate(&model), listen(1, system, Source::System), listen(2, echo, Source::Microphone)];
        let (lines, _) = play(commands).await;
        assert_eq!(texts(&lines), [("", LineStatus::Done), ("a", LineStatus::Done), ("b", LineStatus::Done)]);
        assert!(lines[0].source.is_empty() && !lines[1].source.is_empty());
    }

    #[tokio::test(start_paused = true)]
    async fn a_failed_request_is_tried_again_with_what_came_since() {
        let model = model(vec![vec![Ok("[1] hal"), Err(LlmError::Overloaded(None))], vec![Ok("[1] a\n[2] b")]]);
        let events = speech(vec![(0, said(1, "A").into()), (3, said(2, "B").into())]);
        let (lines, updates) = play(vec![translate(&model), listen(events)]).await;
        assert_eq!(texts(&lines), [("a", LineStatus::Done), ("b", LineStatus::Done)]);
        let notices: Vec<_> = updates.iter().filter_map(|u| if let Update::Notice(n) = u { Some(n.is_some()) } else { None }).collect();
        assert_eq!(notices, [false, true, false]);
        assert_eq!(model.requests.lock().unwrap()[1].messages.len(), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn a_silent_model_is_asked_again() {
        struct Silent(Arc<Model>, std::sync::atomic::AtomicBool);
        impl ChatProvider for Silent {
            fn display_name(&self) -> String {
                "Silent".into()
            }
            fn stream(&self, request: ChatRequest) -> TextStream {
                if self.1.swap(true, std::sync::atomic::Ordering::Relaxed) {
                    return self.0.stream(request);
                }
                Box::pin(stream::pending())
            }
        }
        let model = model(vec![vec![Ok("[1] a\n[2] b")]]);
        let provider = Arc::new(Silent(model.clone(), Default::default()));
        let command = Command::Translate(Translation::To {
            provider,
            target: Language::vietnamese(),
            brief: String::new(),
            memory: Memory::Session,
        });
        let events = speech(vec![(0, said(1, "A").into()), (5, said(2, "B").into())]);
        let (lines, _) = play(vec![command, listen(events)]).await;
        assert_eq!(texts(&lines), [("a", LineStatus::Done), ("b", LineStatus::Done)]);
    }

    #[tokio::test(start_paused = true)]
    async fn an_untimed_line_is_not_before_the_one_above() {
        let tentative = SttEvent::Transcript { item: 2, stable: vec![], tentative: "では".into() };
        let mut events = Vec::from(said(1, "A"));
        events.push(Ok(tentative));
        let (lines, _) = play(vec![Command::Translate(Translation::Keep), listen(speech(vec![(0, events)]))]).await;
        assert_eq!((lines[0].start_ms, lines[1].start_ms), (1100, 1100));
    }

    #[tokio::test(start_paused = true)]
    async fn a_refused_line_does_not_stop_the_talk() {
        let model = model(vec![vec![Err(LlmError::Refusal { category: None })], vec![Ok("[2] b")]]);
        let events = speech(vec![(0, said(1, "A").into()), (5, said(2, "B").into())]);
        let (lines, _) = play(vec![translate(&model), listen(events)]).await;
        assert_eq!(texts(&lines), [("", LineStatus::Error), ("b", LineStatus::Done)]);
    }

    #[tokio::test(start_paused = true)]
    async fn without_a_key_it_gives_up_only_at_the_end() {
        let model = model(vec![vec![Err(LlmError::MissingApiKey { provider: "x".into() })]]);
        let events = speech(vec![(0, said(1, "A").into()), (5, said(2, "B").into())]);
        let (lines, updates) = play(vec![translate(&model), listen(events)]).await;
        assert_eq!(texts(&lines), [("", LineStatus::Error), ("", LineStatus::Error)]);
        assert!(updates.iter().any(|u| matches!(u, Update::Line(l) if l.id == 1 && l.status == LineStatus::Waiting)));
    }

    #[tokio::test(start_paused = true)]
    async fn a_line_cut_off_by_an_error_keeps_its_text() {
        let tentative = SttEvent::Transcript { item: 1, stable: vec![], tentative: "はい".into() };
        let events = speech(vec![(0, vec![Ok(tentative), Err(SttError::Network("x".into()))])]);
        let (lines, updates) = play(vec![Command::Translate(Translation::Keep), listen(events)]).await;
        assert_eq!((lines[0].source.as_str(), lines[0].status), ("はい", LineStatus::Kept));
        let ended: Vec<_> = updates.iter().filter(|u| matches!(u, Update::Ended { .. })).collect();
        assert_eq!(ended, [&Update::Ended { id: 1, error: Some(SttError::Network("x".into())) }]);
    }
}
