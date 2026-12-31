//! Claude via the Messages API (raw HTTP + SSE streaming).

use serde_json::{Value, json};

use super::models::Endpoint;
use super::sse::SseEvent;
use super::{ChatProvider, ChatRequest, HttpRequest, LlmError, StreamOutput, TextStream, stream_sse};

pub struct ClaudeProvider {
    client: reqwest::Client,
    api_key: String,
    model: String,
    endpoint: String,
}

impl ClaudeProvider {
    pub const ENDPOINT: &'static str = "https://api.anthropic.com/v1/messages";
    pub const MODELS_ENDPOINT: &'static str = "https://api.anthropic.com/v1/models?limit=1000";
    pub const API_VERSION: &'static str = "2026-10-21";
    pub const DEFAULT_MODEL: &'static str = "claude-haiku-5-5";
    pub const FALLBACK_BETA: &'static str = "server-side-fallback-2026-07-01";

    /// Models that accept server-side refusal fallbacks (`fallbacks: "default"`).
    const FALLBACK_MODELS: &'static [&'static str] =
        &["claude-sonnet-5-6", "claude-sonnet-5-5", "claude-opus-5-6", "claude-opus-5-5", "claude-opus-5", "claude-fable-5-2", "claude-fable-5-1"];

    /// Model families that accept `output_config.effort`.
    const EFFORT_MODEL_PREFIXES: &'static [&'static str] = &[
        "claude-haiku-5",
        "claude-sonnet-5",
        "claude-opus-5",
        "claude-fable",
        "claude-mythos",
        "claude-opus-4-5",
        "claude-opus-4-6",
        "claude-opus-4-7",
        "claude-opus-4-8",
        "claude-sonnet-4-6",
    ];

    pub fn new(client: reqwest::Client, api_key: &str, model: &str) -> Self {
        let model = model.trim();
        Self {
            client,
            api_key: api_key.trim().to_string(),
            model: if model.is_empty() { Self::DEFAULT_MODEL.into() } else { model.into() },
            endpoint: Self::ENDPOINT.into(),
        }
    }

    /// Points the provider at another URL (tests).
    pub fn with_endpoint(mut self, endpoint: impl Into<String>) -> Self {
        self.endpoint = endpoint.into();
        self
    }

    pub fn model(&self) -> &str {
        &self.model
    }

    fn headers(&self) -> Result<Vec<(&'static str, String)>, LlmError> {
        if self.api_key.is_empty() {
            return Err(LlmError::MissingApiKey { provider: "Claude".into() });
        }
        Ok(vec![("x-api-key", self.api_key.clone()), ("anthropic-version", Self::API_VERSION.to_string())])
    }

    pub fn models_request(&self) -> Result<Endpoint, LlmError> {
        Ok(Endpoint { url: Self::MODELS_ENDPOINT.into(), headers: self.headers()? })
    }

    pub fn make_request(&self, request: &ChatRequest) -> Result<HttpRequest, LlmError> {
        let mut headers = self.headers()?;
        let mut body = json!({
            "model": self.model,
            "max_tokens": request.max_tokens,
            "stream": true,
            "system": request.system,
            "messages": request.messages,
        });
        if request.continues {
            body["cache_control"] = json!({ "type": "ephemeral" });
        }
        // Translation is a simple task: low effort keeps it fast and cheap.
        if Self::EFFORT_MODEL_PREFIXES.iter().any(|p| self.model.starts_with(p)) {
            body["output_config"] = json!({ "effort": "low" });
        }
        if Self::FALLBACK_MODELS.contains(&self.model.as_str()) {
            body["fallbacks"] = json!("default");
            headers.push(("anthropic-beta", Self::FALLBACK_BETA.to_string()));
        }
        Ok(HttpRequest { url: self.endpoint.clone(), headers, body })
    }

    pub fn parse(event: &SseEvent) -> Result<StreamOutput, LlmError> {
        let Ok(obj) = serde_json::from_str::<Value>(&event.data) else {
            return Ok(StreamOutput::Ignore);
        };
        let kind = obj["type"].as_str().or(event.event.as_deref()).unwrap_or_default();

        match kind {
            "content_block_delta" => {
                // Only visible text; thinking / signature deltas are skipped.
                let delta = &obj["delta"];
                if delta["type"] == "text_delta"
                    && let Some(text) = delta["text"].as_str()
                {
                    return Ok(StreamOutput::Text(text.to_string()));
                }
                Ok(StreamOutput::Ignore)
            }
            "message_delta" => {
                if obj["delta"]["stop_reason"] == "refusal" {
                    let category = obj["delta"]["stop_details"]["category"].as_str().map(str::to_string);
                    return Err(LlmError::Refusal { category });
                }
                Ok(StreamOutput::Ignore)
            }
            "message_stop" => Ok(StreamOutput::Done),
            "error" => {
                let message = obj["error"]["message"].as_str().unwrap_or("Unknown error").to_string();
                Err(match obj["error"]["type"].as_str() {
                    Some("overloaded_error") => LlmError::Overloaded(Some(message)),
                    Some("rate_limit_error") => LlmError::RateLimited { retry_after: None },
                    _ => LlmError::Api { status: None, message },
                })
            }
            _ => Ok(StreamOutput::Ignore),
        }
    }
}

impl ChatProvider for ClaudeProvider {
    fn display_name(&self) -> String {
        format!("Claude · {}", self.model)
    }

    fn stream(&self, request: ChatRequest) -> TextStream {
        stream_sse(self.client.clone(), self.make_request(&request), Self::parse)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::llm::{Message, complete, http_client};

    fn event(json: &str) -> SseEvent {
        SseEvent::data(json)
    }

    fn provider(key: &str, model: &str) -> ClaudeProvider {
        ClaudeProvider::new(http_client(), key, model)
    }

    #[test]
    fn text_delta() {
        let out = ClaudeProvider::parse(&event(
            r#"{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"Xin chào"}}"#,
        ));
        assert_eq!(out, Ok(StreamOutput::Text("Xin chào".into())));
    }

    #[test]
    fn thinking_delta_ignored() {
        let out = ClaudeProvider::parse(&event(
            r#"{"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":""}}"#,
        ));
        assert_eq!(out, Ok(StreamOutput::Ignore));
    }

    #[test]
    fn message_stop() {
        assert_eq!(ClaudeProvider::parse(&event(r#"{"type":"message_stop"}"#)), Ok(StreamOutput::Done));
    }

    #[test]
    fn refusal_errors() {
        let out = ClaudeProvider::parse(&event(
            r#"{"type":"message_delta","delta":{"stop_reason":"refusal","stop_details":{"type":"refusal","category":"cyber"}}}"#,
        ));
        assert_eq!(out, Err(LlmError::Refusal { category: Some("cyber".into()) }));
    }

    #[test]
    fn overloaded_error_event() {
        let out = ClaudeProvider::parse(&event(r#"{"type":"error","error":{"type":"overloaded_error","message":"Overloaded"}}"#));
        assert_eq!(out, Err(LlmError::Overloaded(Some("Overloaded".into()))));
    }

    #[test]
    fn haiku_request_shape() {
        let request = provider(" sk-test ", "").make_request(&ChatRequest::single("SYS", "hello")).unwrap();
        assert_eq!(request.url, ClaudeProvider::ENDPOINT);
        assert_eq!(request.header("x-api-key"), Some("sk-test"));
        assert_eq!(request.header("anthropic-version"), Some("2026-10-21"));
        assert_eq!(request.header("anthropic-beta"), None);

        let body = &request.body;
        assert_eq!(body["model"], "claude-haiku-5-5");
        assert_eq!(body["stream"], true);
        assert_eq!(body["system"], "SYS");
        assert_eq!(body["output_config"]["effort"], "low");
        assert!(body.get("temperature").is_none());
        assert!(body.get("thinking").is_none());
        assert!(body.get("fallbacks").is_none());
        assert_eq!(body["messages"][0]["role"], "user");
        assert_eq!(body["messages"][0]["content"], "hello");
    }

    #[test]
    fn multi_turn_messages_keep_order() {
        let request = ChatRequest::new(
            "S",
            vec![Message::user("a"), Message::assistant("b"), Message::user("c")],
        );
        let body = provider("k", "").make_request(&request).unwrap().body;
        let roles: Vec<_> = body["messages"].as_array().unwrap().iter().map(|m| m["role"].clone()).collect();
        assert_eq!(roles, ["user", "assistant", "user"]);
    }

    #[test]
    fn sonnet_adds_fallbacks() {
        for model in ["claude-sonnet-5-6", "claude-sonnet-5-5"] {
            let request = provider("k", model).make_request(&ChatRequest::single("S", "t")).unwrap();
            assert_eq!(request.header("anthropic-beta"), Some("server-side-fallback-2026-07-01"));
            assert_eq!(request.body["fallbacks"], "default");
        }
    }

    #[test]
    fn older_model_skips_effort() {
        let request = provider("k", "claude-haiku-4-5").make_request(&ChatRequest::single("S", "t")).unwrap();
        assert!(request.body.get("output_config").is_none());
    }

    #[test]
    fn missing_key_errors() {
        let error = provider("", "").make_request(&ChatRequest::single("S", "t")).unwrap_err();
        assert_eq!(error, LlmError::MissingApiKey { provider: "Claude".into() });
    }

    mod http {
        use super::*;
        use wiremock::matchers::{header, method};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        const STREAM: &str = "event: message_start\n\
data: {\"type\":\"message_start\",\"message\":{\"id\":\"msg_1\",\"type\":\"message\"}}\n\n\
event: content_block_start\n\
data: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"text\",\"text\":\"\"}}\n\n\
event: content_block_delta\n\
data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"Xin \"}}\n\n\
event: content_block_delta\n\
data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"chào\"}}\n\n\
event: message_delta\n\
data: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\"},\"usage\":{\"output_tokens\":3}}\n\n\
event: message_stop\n\
data: {\"type\":\"message_stop\"}\n\n";

        #[tokio::test]
        async fn streams_text() {
            let server = MockServer::start().await;
            Mock::given(method("POST"))
                .and(header("x-api-key", "k"))
                .respond_with(ResponseTemplate::new(200).insert_header("content-type", "text/event-stream").set_body_string(STREAM))
                .mount(&server)
                .await;
            let provider = provider("k", "").with_endpoint(server.uri());
            let text = complete(&provider, ChatRequest::single("S", "Hello")).await.unwrap();
            assert_eq!(text, "Xin chào");
        }

        #[tokio::test]
        async fn unauthorized() {
            let server = MockServer::start().await;
            Mock::given(method("POST"))
                .respond_with(ResponseTemplate::new(401).set_body_string(
                    r#"{"type":"error","error":{"type":"authentication_error","message":"invalid x-api-key"}}"#,
                ))
                .mount(&server)
                .await;
            let provider = provider("bad", "").with_endpoint(server.uri());
            let error = complete(&provider, ChatRequest::single("S", "Hello")).await.unwrap_err();
            assert_eq!(error, LlmError::Unauthorized(Some("invalid x-api-key".into())));
        }
    }
}
