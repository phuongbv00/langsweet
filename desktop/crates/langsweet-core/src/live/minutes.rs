//! The minutes of a talk, written from its transcript when someone asks for them.

use std::sync::Arc;

use async_stream::try_stream;
use futures_util::StreamExt;

use super::Line;
use super::conversation::tokens;
use crate::llm::{ChatProvider, ChatRequest, TextStream, complete};
use crate::translate::{Language, live_background, live_minutes, live_minutes_part};

/// A longer transcript (in tokens, estimated) is read in parts of this size first: many models
/// take no more, and miss things in the middle of a long text. About an hour of talk.
/// LangSweet Free takes 99,000 bytes, and a token counts as at most 3 of them (4 for emoji).
const PART: usize = 28_000;

/// Streams the minutes as Markdown, in `language`.
pub fn minutes(provider: Arc<dyn ChatProvider>, lines: &[Line], language: &Language, brief: &str) -> TextStream {
    let parts = parts(lines, PART);
    let (language, background) = (language.clone(), live_background(brief, ""));
    Box::pin(try_stream! {
        let text = if parts.len() > 1 {
            let system = live_minutes_part(&language);
            let mut notes = Vec::new();
            for part in &parts {
                notes.push(complete(provider.as_ref(), request(&system, &format!("{background}{part}"))).await?);
            }
            // Notes instead of the transcript itself; they carry the times too.
            notes.join("\n\n")
        } else {
            parts.concat()
        };
        let mut answer = provider.stream(request(&live_minutes(&language), &format!("{background}{text}")));
        while let Some(chunk) = answer.next().await {
            yield chunk?;
        }
    })
}

fn request(system: &str, text: &str) -> ChatRequest {
    let mut request = ChatRequest::single(system, text);
    request.max_tokens = 8192;
    request
}

/// "[1:02:03] what was said → its translation", one line each, in runs of at most `size` tokens.
fn parts(lines: &[Line], size: usize) -> Vec<String> {
    let mut parts = vec![String::new()];
    let mut used = 0;
    for line in lines.iter().filter(|line| !line.source.is_empty()) {
        let mut text = format!("[{}] {}", clock(line.start_ms), line.source);
        if let Some(translation) = &line.translation {
            text.push_str(" → ");
            text.push_str(translation);
        }
        text.push('\n');
        let cost = tokens(&text);
        if used + cost > size && used > 0 {
            parts.push(String::new());
            used = 0;
        }
        used += cost;
        parts.last_mut().expect("never empty").push_str(&text);
    }
    parts
}

fn clock(ms: u64) -> String {
    let (hours, minutes, seconds) = (ms / 3_600_000, ms / 60_000 % 60, ms / 1000 % 60);
    if hours > 0 { format!("{hours}:{minutes:02}:{seconds:02}") } else { format!("{minutes}:{seconds:02}") }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;

    #[derive(Default)]
    struct Model(Mutex<Vec<ChatRequest>>);

    impl ChatProvider for Model {
        fn display_name(&self) -> String {
            "Model".into()
        }
        fn stream(&self, request: ChatRequest) -> TextStream {
            let mut requests = self.0.lock().unwrap();
            requests.push(request);
            let answer = format!("answer {}", requests.len());
            Box::pin(futures_util::stream::iter([Ok(answer)]))
        }
    }

    fn line(start_ms: u64, source: &str, translation: Option<&str>) -> Line {
        Line { start_ms, source: source.into(), translation: translation.map(str::to_string), ..Line::default() }
    }

    async fn write(lines: &[Line]) -> (String, Vec<ChatRequest>) {
        let model = Arc::new(Model::default());
        let text = minutes(model.clone(), lines, &Language::vietnamese(), "Họp {language}").map(Result::unwrap).collect().await;
        let requests = model.0.lock().unwrap().clone();
        (text, requests)
    }

    #[tokio::test]
    async fn a_talk_is_one_request() {
        let lines = [line(65_000, "仕様書は", Some("Bản đặc tả")), line(66_000, "", None), line(3_661_000, "ok", None)];
        let (text, requests) = write(&lines).await;
        assert_eq!((text.as_str(), requests.len()), ("answer 1", 1));
        assert_eq!(requests[0].messages[0].content, "<background>\nWhat the user noted about this talk (topic, people, terms); use it to understand and spell things right:\nHọp {language}\n</background>\n\n[1:05] 仕様書は → Bản đặc tả\n[1:01:01] ok\n");
        assert!(requests[0].system.contains("Write everything in Vietnamese"));
    }

    #[tokio::test]
    async fn a_long_talk_is_read_in_parts() {
        let lines: Vec<_> = (0..70).map(|n| line(n * 1000, &"あ".repeat(1000), None)).collect();
        let (text, requests) = write(&lines).await;
        assert_eq!((text.as_str(), requests.len()), ("answer 4", 4));
        assert!(requests[3].messages[0].content.ends_with("</background>\n\nanswer 1\n\nanswer 2\n\nanswer 3"));
        // Nothing is lost between the parts.
        let sent: usize = requests[..3].iter().map(|r| r.messages[0].content.matches('あ').count() / 1000).sum();
        assert_eq!(sent, 70);
    }
}
