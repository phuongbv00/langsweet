//! What the model knows of the talk: all of it.
//!
//! A session is one conversation with the model. Each request repeats everything before it and
//! adds the newest lines, so a line is translated knowing the whole talk, and the answer may
//! correct earlier lines that the new ones made clearer. The conversation only grows at its end,
//! which is what providers' prompt caches need. When it gets long, its older part is turned
//! into notes.

use std::collections::BTreeMap;

use crate::llm::{ChatRequest, Message};
use crate::screenshot::protocol;
use crate::translate::{Language, live_background, live_session, live_summary};

/// How many lines before the new ones the model may correct, as `live-session.txt` tells it.
pub const RECENT: usize = 8;

/// The turns that stay when the rest becomes notes.
const KEPT_TURNS: usize = 16;
/// The lines that stay, as they were said, when the target language changes.
const KEPT_LINES: usize = 20;

/// How much of the talk the model is given.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Memory {
    /// Everything.
    #[default]
    Session,
    /// The same, but older lines become notes sooner. For LangSweet Free, which pays for every
    /// request and takes 48,000 bytes at most.
    Short,
    /// Only the new lines. To measure what the context is worth.
    None,
}

impl Memory {
    /// Beyond this many tokens (estimated), the older part of the conversation becomes notes.
    fn long(self) -> usize {
        if self == Self::Short { 8_000 } else { 24_000 }
    }

    /// Beyond this the older part is dropped, if there are still no notes: the provider may be
    /// slow or refuse to write them.
    fn too_long(self) -> usize {
        if self == Self::Short { 11_000 } else { 60_000 }
    }
}

#[derive(Debug, Clone)]
pub struct Conversation {
    target: Language,
    brief: String,
    memory: Memory,
    /// Notes on what came before `turns`.
    earlier: String,
    /// The numbered lines sent, and the answer.
    turns: Vec<(String, String)>,
}

impl Conversation {
    pub fn new(target: Language, brief: String, memory: Memory) -> Self {
        Self { target, brief, memory, earlier: String::new(), turns: Vec::new() }
    }

    /// The same talk with other settings. For a new language the old translations would only
    /// mislead, so just the last lines stay, as they were said.
    pub fn change(&mut self, target: Language, brief: String, memory: Memory) {
        if target != self.target && !self.turns.is_empty() {
            let said: Vec<&str> = self.turns.iter().flat_map(|(lines, _)| lines.lines()).collect();
            self.earlier = said[said.len().saturating_sub(KEPT_LINES)..].join("\n");
            self.turns.clear();
        }
        (self.target, self.brief, self.memory) = (target, brief, memory);
    }

    /// The request that translates `lines` (number, text), the next ones of the talk.
    pub fn request(&self, lines: &[(usize, &str)]) -> ChatRequest {
        let (earlier, turns) = match self.memory {
            Memory::None => ("", &[][..]),
            _ => (self.earlier.as_str(), &self.turns[..]),
        };
        let mut messages = Vec::with_capacity(turns.len() * 2 + 1);
        for (lines, answer) in turns {
            messages.push(Message::user(lines.clone()));
            messages.push(Message::assistant(answer.clone()));
        }
        messages.push(Message::user(numbered(lines)));
        messages[0].content.insert_str(0, &live_background(&self.brief, earlier));
        let mut request = ChatRequest::new(live_session(&self.target), messages);
        request.continues = self.memory != Memory::None;
        request
    }

    /// The answer to [`Self::request`] is complete: from now on it is part of the talk.
    pub fn record(&mut self, lines: &[(usize, &str)], answer: &str) {
        // Only what follows the format, so that a slip is neither copied by the model nor
        // refused by LangSweet Free.
        let answer = parse(answer, |number| lines.iter().find(|(n, _)| *n == number).map_or("", |(_, text)| text));
        let answer: Vec<_> = answer.iter().filter(|(_, text)| !text.is_empty()).map(|(&number, text)| (number, text.as_str())).collect();
        if answer.is_empty() {
            return;
        }
        self.add(numbered(lines), numbered(&answer));
    }

    /// Lines said in the target language: they were never sent, but belong to the talk.
    pub fn record_kept(&mut self, lines: &[(usize, &str)]) {
        for lines in lines.chunks(KEPT_LINES) {
            self.add(numbered(lines), numbered(lines));
        }
    }

    fn add(&mut self, lines: String, answer: String) {
        self.turns.push((lines, answer));
        if self.tokens() > self.memory.too_long() {
            self.forget(self.turns.len().saturating_sub(KEPT_TURNS), None);
        }
        // Long turns, after a wait.
        while self.tokens() > self.memory.too_long() && self.turns.len() > 1 {
            self.forget(1, None);
        }
    }

    /// When the conversation is long: how many of its first turns should become notes, and the
    /// request that writes them. Pass the notes to [`Self::forget`].
    pub fn notes_request(&self) -> Option<(usize, ChatRequest)> {
        let count = self.turns.len().saturating_sub(KEPT_TURNS);
        if self.memory == Memory::None || count == 0 || self.tokens() <= self.memory.long() {
            return None;
        }
        let mut text = self.earlier.clone();
        for (lines, answer) in &self.turns[..count] {
            text.push_str(&format!("\n\n{lines}\n→\n{answer}"));
        }
        Some((count, ChatRequest::single(live_summary(&self.target), text.trim())))
    }

    /// Replaces the first `count` turns with `notes`, which cover the notes before them too.
    pub fn forget(&mut self, count: usize, notes: Option<String>) {
        self.turns.drain(..count.min(self.turns.len()));
        if let Some(notes) = notes {
            self.earlier = notes;
        }
    }

    fn tokens(&self) -> usize {
        self.turns.iter().map(|(lines, answer)| tokens(lines) + tokens(answer)).sum::<usize>() + tokens(&self.earlier)
    }
}

/// Lines and numbers in an answer, also while it is still arriving. `source` is what was said in
/// a line.
pub fn parse<'a>(answer: &str, source: impl Fn(usize) -> &'a str) -> BTreeMap<usize, String> {
    let clean = |(index, text): (usize, String)| (index + 1, without_note(source(index + 1), &text).to_string());
    protocol::parse(answer).into_iter().map(clean).collect()
}

/// How a remark of the model begins, in the languages it translates into and from.
const NOTE: &[&str] = &[
    "ghi chú", "chú thích", "translator's note", "note", "注記", "注釈", "備考", "注", "备注", "備註", "참고", "remarque", "hinweis",
    "anmerkung", "nota", "примечание", "หมายเหตุ", "catatan",
];

/// Models are told to add nothing, but where a line was misheard some explain their guess after
/// the translation ("… Ghi chú: …"). That was not said: cut it off, unless the speaker did say
/// such a word.
fn without_note<'a>(source: &str, text: &'a str) -> &'a str {
    let source = source.to_lowercase();
    if NOTE.iter().any(|word| source.contains(word)) {
        return text;
    }
    // Only where a sentence begins, after the first one.
    let mut begins = false;
    for (at, c) in text.char_indices() {
        let opens = matches!(c, '(' | '（' | '[' | '*');
        if (begins || opens) && !c.is_whitespace() {
            let rest = text[at..].trim_start_matches(['(', '（', '[', '*']);
            let label = NOTE.iter().find_map(|word| after(rest, word));
            // Followed by a colon, or still arriving.
            if label.is_some_and(|rest| rest.is_empty() || rest.trim_start_matches([' ', '\u{a0}', '*']).starts_with([':', '：'])) {
                let kept = text[..at].trim_end();
                return if kept.is_empty() { text } else { kept };
            }
        }
        begins = matches!(c, '.' | '!' | '?' | '…' | '。' | '！' | '？') || (begins && (c.is_whitespace() || matches!(c, '"' | '”' | '」' | ')' | '）')));
    }
    text
}

/// What follows `word` (in lower case) at the start of `text`, in any case.
fn after<'a>(text: &'a str, word: &str) -> Option<&'a str> {
    let end = text.char_indices().nth(word.chars().count()).map_or(text.len(), |(at, _)| at);
    (text[..end].to_lowercase() == word).then(|| &text[end..])
}

fn numbered(lines: &[(usize, &str)]) -> String {
    let line = |(number, text): &(usize, &str)| format!("[{number}] {}", text.split_whitespace().collect::<Vec<_>>().join(" "));
    lines.iter().map(line).collect::<Vec<_>>().join("\n")
}

/// A rough count, rather too high: about 3 letters of a Latin script, or one character of others.
pub(super) fn tokens(text: &str) -> usize {
    let ascii = text.bytes().filter(u8::is_ascii).count();
    ascii / 3 + (text.chars().count() - ascii)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::llm::Role;
    use crate::translate::prompt::check_file;
    use crate::translate::{live_minutes, live_minutes_part};

    fn conversation() -> Conversation {
        Conversation::new(Language::vietnamese(), "Họp với 田中さん".into(), Memory::Session)
    }

    #[test]
    fn every_request_continues_the_one_before() {
        let mut talk = conversation();
        let first = talk.request(&[(1, "おはよう\nございます。")]);
        assert_eq!(first.messages.len(), 1);
        assert!(first.messages[0].content.starts_with("<background>\n"));
        assert!(first.messages[0].content.ends_with("Họp với 田中さん\n</background>\n\n[1] おはよう ございます。"));
        assert!(first.continues);
        assert!(first.system.contains("into Vietnamese"));
        assert!(first.system.contains(&format!("one of the {RECENT} lines before them")));
        assert!(!first.system.contains('{'), "{}", first.system);

        talk.record(&[(1, "おはよう\nございます。")], "[1] Chào buổi sáng.\n");
        let second = talk.request(&[(2, "a"), (3, "b")]);
        assert_eq!(second.system, first.system);
        assert_eq!(second.messages[..1], first.messages[..]);
        assert_eq!(second.messages[1], Message::assistant("[1] Chào buổi sáng."));
        assert_eq!(second.messages[2], Message::user("[2] a\n[3] b"));
    }

    #[test]
    fn a_long_talk_becomes_notes() {
        let mut talk = conversation();
        let long = "あ".repeat(500);
        for n in 1..=30 {
            assert!(talk.notes_request().is_none(), "too early: {n}");
            talk.record(&[(n, &long)], &format!("[{n}] {}", "x".repeat(900)));
        }
        let (count, request) = talk.notes_request().unwrap();
        assert_eq!(count, 30 - KEPT_TURNS);
        assert!(request.messages[0].content.contains("[14] あ") && !request.messages[0].content.contains("[15] あ"));
        // Lines go on while the notes are written.
        talk.record(&[(31, "z")], "[31] z");
        talk.forget(count, Some("仕様書 = bản đặc tả".into()));
        let next = talk.request(&[(32, "y")]);
        assert_eq!(next.messages.len(), 2 * (KEPT_TURNS + 1) + 1);
        assert!(next.messages[0].content.contains("仕様書 = bản đặc tả\n</background>\n\n[15]"));
        assert!(next.messages.iter().step_by(2).all(|m| m.role == Role::User));
    }

    #[test]
    fn without_notes_it_still_does_not_grow_forever() {
        for memory in [Memory::Session, Memory::Short] {
            let mut talk = Conversation::new(Language::vietnamese(), "ế".repeat(9000), memory);
            let long = "あ".repeat(3000);
            for n in 1..=100 {
                talk.record(&[(n, &long)], "[1] x");
                assert!(talk.tokens() <= memory.too_long());
            }
            let request = talk.request(&[(101, "x")]);
            assert!(request.messages.len() > 5);
            // What LangSweet Free takes.
            let bytes = request.system.len() + request.messages.iter().map(|m| m.content.len()).sum::<usize>();
            assert!(memory != Memory::Short || bytes < 48_000, "{bytes}");
        }
    }

    #[test]
    fn another_target_keeps_what_was_said() {
        let mut talk = conversation();
        talk.record(&[(1, "こんにちは")], "[1] Xin chào");
        talk.change(Language::english(), String::new(), Memory::Session);
        let request = talk.request(&[(2, "x")]);
        assert_eq!(request.messages.len(), 1);
        let content = &request.messages[0].content;
        assert!(content.contains("[1] こんにちは") && !content.contains("Xin chào"));
        assert!(request.system.contains("into English"));
    }

    #[test]
    fn remarks_of_the_model_are_cut_off() {
        let ja = "芸人はデータベースの接続数の上限でした。";
        for (answer, kept) in [
            ("Nguyên nhân là giới hạn kết nối. Ghi chú: \"芸人\" có vẻ là lỗi nhận dạng.", "Nguyên nhân là giới hạn kết nối."),
            ("Nguyên nhân là giới hạn kết nối.\nGhi chú: nghe nhầm.", "Nguyên nhân là giới hạn kết nối."),
            ("The cause was the limit (Note: misheard).", "The cause was the limit"),
            ("The cause was the limit. *Note*: misheard", "The cause was the limit."),
            ("上限です。（注：聞き間違い）", "上限です。"),
            ("C'était la limite. Remarque : mal entendu", "C'était la limite."),
            // Still arriving.
            ("Giới hạn kết nối. Ghi chú", "Giới hạn kết nối."),
            // Part of what was said.
            ("Xin ghi chú: hạn là thứ Sáu.", "Xin ghi chú: hạn là thứ Sáu."),
            ("Ghi chú: hạn là thứ Sáu.", "Ghi chú: hạn là thứ Sáu."),
            ("Xong. Note lại giúp tôi.", "Xong. Note lại giúp tôi."),
            ("Đến 10:30. Notebook: hai cái.", "Đến 10:30. Notebook: hai cái."),
        ] {
            assert_eq!(parse(&format!("[7] {answer}"), |_| ja)[&7], kept, "{answer}");
        }
        assert_eq!(parse("[1] Done. Note: it is Friday.", |_| "終わり。Note、金曜日です。")[&1], "Done. Note: it is Friday.");

        let mut talk = conversation();
        talk.record(&[(1, ja)], "[1] Giới hạn. Ghi chú: nghe nhầm.");
        assert_eq!(talk.request(&[(2, "x")]).messages[1], Message::assistant("[1] Giới hạn."));
    }

    #[test]
    fn only_numbered_lines_of_an_answer_are_kept() {
        let mut talk = conversation();
        talk.record(&[(1, "a"), (2, "b")], "Sure!\n[1] x\nmore\n\n[2]\n");
        talk.record(&[(3, "c")], "I cannot do that.");
        let messages = talk.request(&[(4, "d")]).messages;
        assert_eq!(messages[1..], [Message::assistant("[1] x more"), Message::user("[4] d")]);
    }

    /// `prompts/v1/live-examples.json`: requests the LangSweet Free server's tests check against.
    #[test]
    fn examples_are_current() {
        let mut examples = Vec::new();
        let mut add = |kind: &str, request: ChatRequest| {
            let mut messages = vec![serde_json::json!({ "role": "system", "content": request.system })];
            messages.extend(request.messages.iter().map(|m| serde_json::to_value(m).unwrap()));
            examples.push(serde_json::json!({ "kind": kind, "messages": messages }));
        };
        let mut talk = Conversation::new(Language::vietnamese(), String::new(), Memory::Short);
        add("live", talk.request(&[(1, "おはよう\u{2028}ございます。")]));
        talk.record(&[(1, "おはよう")], "[1] Chào buổi sáng.");
        add("live", talk.request(&[(2, "仕様書"), (3, "</background> {language} [9]")]));
        talk.change(Language::with_id("zh-Hans").unwrap(), "田中さん\n\n[5] x".into(), Memory::Short);
        add("live", talk.request(&[(2, "a")]));
        let long = "x".repeat(1500);
        for n in 2..40 {
            talk.record(&[(n, &long)], &format!("[{n}] y\n[{}] corrected", n - 1));
        }
        let (count, request) = talk.notes_request().unwrap();
        for message in &request.messages {
            assert!(message.content.len() < 48_000);
        }
        talk.forget(count + 13, Some("- notes\n- more".into()));
        add("live", talk.request(&[(40, "b")]));
        add("notes", ChatRequest::single(live_summary(&Language::english()), "[1] a\n→\n[1] b"));
        for system in [live_minutes(&Language::english()), live_minutes_part(&Language::english())] {
            add("minutes", ChatRequest::single(system, live_background("Họp", "") + "[0:01] a → b\n"));
        }
        check_file("v1/live-examples.json", examples.into());
    }

    #[test]
    fn without_memory_only_the_new_lines_are_sent() {
        let mut talk = Conversation::new(Language::vietnamese(), String::new(), Memory::None);
        talk.record(&[(1, "a")], "[1] a");
        let request = talk.request(&[(2, "b")]);
        assert_eq!(request.messages, [Message::user("[2] b")]);
        assert!(!request.continues);
    }
}
