use std::pin::Pin;
use std::sync::Arc;

use futures_util::{Stream, StreamExt};

use super::language::{self, Language, TranslationTarget};
use super::prompt::{self, PromptStyle};
use crate::llm::{ChatProvider, ChatRequest, LlmError, Message};

/// One piece of text to translate.
#[derive(Debug, Clone)]
pub struct TranslateJob {
    pub text: String,
    pub target: TranslationTarget,
    /// Source language detected on-device, if any (used to spot answers in the wrong language).
    pub source: Option<Language>,
    pub style: PromptStyle,
    /// Earlier (source, translation) pairs, oldest first, sent as prior turns for context.
    pub context: Vec<(String, String)>,
}

impl TranslateJob {
    pub fn new(text: impl Into<String>, target: TranslationTarget, source: Option<Language>) -> Self {
        Self { text: text.into(), target, source, style: PromptStyle::Selection, context: Vec::new() }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TranslateEvent {
    /// More translated text.
    Delta(String),
    /// Discard everything received so far: a retry is starting.
    Restart,
}

pub type TranslateStream = Pin<Box<dyn Stream<Item = Result<TranslateEvent, LlmError>> + Send>>;

fn request_for(job: &TranslateJob, wrong_language: Option<&Language>) -> ChatRequest {
    let mut messages = Vec::with_capacity(job.context.len() * 2 + 1);
    for (source, translation) in &job.context {
        messages.push(Message::user(prompt::user_message(source, &job.target, None)));
        messages.push(Message::assistant(translation.clone()));
    }
    messages.push(Message::user(prompt::user_message(&job.text, &job.target, wrong_language)));
    ChatRequest::new(prompt::system_prompt(&job.target, job.style), messages)
}

/// Streams the translation of `job`.
///
/// Small models sometimes rewrite the text in its own language instead of translating it.
/// When the target is fixed and the answer is detected in the source language, the request
/// is retried once with a firmer instruction (a [`TranslateEvent::Restart`] precedes it).
pub fn translate(provider: Arc<dyn ChatProvider>, job: TranslateJob) -> TranslateStream {
    Box::pin(async_stream::try_stream! {
        let mut wrong_language: Option<Language> = None;
        for attempt in 0..2 {
            if attempt > 0 {
                yield TranslateEvent::Restart;
            }
            let mut output = String::new();
            let mut chunks = provider.stream(request_for(&job, wrong_language.as_ref()));
            while let Some(chunk) = chunks.next().await {
                let chunk = chunk?;
                output.push_str(&chunk);
                yield TranslateEvent::Delta(chunk);
            }

            let TranslationTarget::Fixed { language: wanted } = &job.target else { break };
            let Some(detected) = language::detect(&output) else { break };
            if attempt > 0 || detected == *wanted || Some(&detected) != job.source.as_ref() {
                break;
            }
            wrong_language = Some(detected);
        }
    })
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use futures_util::stream;

    use super::*;
    use crate::llm::{Role, TextStream};

    /// Replies with queued answers and records the requests it got.
    struct FakeProvider {
        replies: Mutex<Vec<&'static str>>,
        requests: Mutex<Vec<ChatRequest>>,
    }

    impl FakeProvider {
        fn new(replies: &[&'static str]) -> Arc<Self> {
            Arc::new(Self { replies: Mutex::new(replies.to_vec()), requests: Mutex::new(Vec::new()) })
        }
    }

    impl ChatProvider for FakeProvider {
        fn display_name(&self) -> String {
            "fake".into()
        }
        fn stream(&self, request: ChatRequest) -> TextStream {
            self.requests.lock().unwrap().push(request);
            let reply = self.replies.lock().unwrap().remove(0);
            Box::pin(stream::iter(reply.split_inclusive(' ').map(|s| Ok(s.to_string())).collect::<Vec<_>>()))
        }
    }

    async fn collect(stream: TranslateStream) -> Vec<TranslateEvent> {
        stream.map(|e| e.unwrap()).collect().await
    }

    fn text_of(events: &[TranslateEvent]) -> String {
        let mut text = String::new();
        for event in events {
            match event {
                TranslateEvent::Delta(d) => text.push_str(d),
                TranslateEvent::Restart => text.clear(),
            }
        }
        text
    }

    const ENGLISH: &str = "The meeting has been moved to next Tuesday afternoon because the client is busy.";
    const VIETNAMESE: &str = "Cuộc họp đã được dời sang chiều thứ Ba tuần sau vì khách hàng đang bận.";

    #[tokio::test]
    async fn streams_a_translation() {
        let provider = FakeProvider::new(&[VIETNAMESE]);
        let job = TranslateJob::new(ENGLISH, TranslationTarget::fixed(Language::vietnamese()), language::detect(ENGLISH));
        let events = collect(translate(provider.clone(), job)).await;
        assert_eq!(text_of(&events), VIETNAMESE);
        assert_eq!(provider.requests.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn retries_once_when_answer_is_in_source_language() {
        let provider = FakeProvider::new(&[ENGLISH, VIETNAMESE]);
        let job = TranslateJob::new(ENGLISH, TranslationTarget::fixed(Language::vietnamese()), language::detect(ENGLISH));
        let events = collect(translate(provider.clone(), job)).await;

        assert!(events.contains(&TranslateEvent::Restart));
        assert_eq!(text_of(&events), VIETNAMESE);
        let requests = provider.requests.lock().unwrap();
        assert_eq!(requests.len(), 2);
        assert!(requests[1].messages.last().unwrap().content.contains("previous answer was in English"));
    }

    #[tokio::test]
    async fn context_becomes_prior_turns() {
        let provider = FakeProvider::new(&["Xin chào"]);
        let mut job = TranslateJob::new("Hello", TranslationTarget::fixed(Language::vietnamese()), None);
        job.style = PromptStyle::Live;
        job.context = vec![("Good morning".into(), "Chào buổi sáng".into())];
        collect(translate(provider.clone(), job)).await;

        let requests = provider.requests.lock().unwrap();
        let messages = &requests[0].messages;
        assert_eq!(messages.iter().map(|m| m.role).collect::<Vec<_>>(), [Role::User, Role::Assistant, Role::User]);
        assert_eq!(messages[1].content, "Chào buổi sáng");
        assert!(messages[2].content.contains("Hello"));
        assert!(requests[0].system.contains("live interpreter"));
    }
}
