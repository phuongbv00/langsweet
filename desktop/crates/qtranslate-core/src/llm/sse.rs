//! Line-oriented Server-Sent Events parser.

/// One Server-Sent Event: the optional `event:` name and its `data:` payload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SseEvent {
    pub event: Option<String>,
    pub data: String,
}

impl SseEvent {
    pub fn data(data: impl Into<String>) -> Self {
        Self { event: None, data: data.into() }
    }
}

/// Both Anthropic and OpenAI send exactly one `data:` line per event, so each `data:`
/// line is emitted as a complete event, tagged with the most recent `event:` name.
#[derive(Debug, Default)]
pub struct SseLineParser {
    current_event: Option<String>,
}

impl SseLineParser {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn feed(&mut self, raw_line: &str) -> Option<SseEvent> {
        let line = raw_line.strip_suffix('\r').unwrap_or(raw_line);

        if line.is_empty() {
            self.current_event = None;
            return None;
        }
        if line.starts_with(':') {
            return None; // comment / keep-alive
        }
        if let Some(value) = field(line, "event:") {
            self.current_event = Some(value.to_string());
            return None;
        }
        if let Some(value) = field(line, "data:") {
            return Some(SseEvent { event: self.current_event.take(), data: value.to_string() });
        }
        None
    }
}

fn field<'a>(line: &'a str, prefix: &str) -> Option<&'a str> {
    let value = line.strip_prefix(prefix)?;
    Some(value.strip_prefix(' ').unwrap_or(value))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_event_and_data() {
        let mut parser = SseLineParser::new();
        assert_eq!(parser.feed("event: content_block_delta"), None);
        assert_eq!(
            parser.feed("data: {\"x\":1}"),
            Some(SseEvent { event: Some("content_block_delta".into()), data: "{\"x\":1}".into() })
        );
    }

    #[test]
    fn ignores_comments_and_strips_cr() {
        let mut parser = SseLineParser::new();
        assert_eq!(parser.feed(": ping"), None);
        assert_eq!(parser.feed("data: [DONE]\r"), Some(SseEvent::data("[DONE]")));
    }

    #[test]
    fn blank_line_resets_event_name() {
        let mut parser = SseLineParser::new();
        parser.feed("event: ping");
        parser.feed("");
        assert_eq!(parser.feed("data: x"), Some(SseEvent::data("x")));
    }
}
