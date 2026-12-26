//! Any OpenAI-compatible `/chat/completions` endpoint (OpenAI, OpenRouter, Ollama, LM Studio…).

use serde_json::{Value, json};

use super::models::Endpoint;
use super::sse::SseEvent;
use super::{ChatProvider, ChatRequest, HttpRequest, LlmError, StreamOutput, TextStream, stream_sse};

pub struct OpenAICompatibleProvider {
    client: reqwest::Client,
    base_url: String,
    api_key: String,
    /// Empty when none was picked and the server has no default.
    model: String,
}

/// Servers the app knows; anything else is a custom one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Service {
    OpenAI,
    OpenRouter,
    Custom,
}

impl Service {
    fn of(base_url: &str) -> Self {
        match reqwest::Url::parse(base_url).ok().as_ref().and_then(|u| u.host_str()) {
            Some("api.openai.com") => Self::OpenAI,
            Some("openrouter.ai") => Self::OpenRouter,
            _ => Self::Custom,
        }
    }
}

impl OpenAICompatibleProvider {
    pub const DEFAULT_BASE_URL: &'static str = "https://api.openai.com/v1";
    /// The lightest model of each known service.
    const OPENAI_DEFAULT_MODEL: &'static str = "gpt-6-luna";
    /// An OpenRouter alias of the newest DeepSeek Flash.
    const OPENROUTER_DEFAULT_MODEL: &'static str = "~deepseek/deepseek-flash-latest";

    pub fn new(client: reqwest::Client, base_url: &str, api_key: &str, model: &str) -> Self {
        let base_url = match base_url.trim() {
            "" => Self::DEFAULT_BASE_URL,
            url => url,
        };
        let model = match model.trim() {
            "" => Self::default_model(base_url).unwrap_or_default(),
            model => model,
        };
        Self {
            client,
            base_url: base_url.into(),
            api_key: api_key.trim().to_string(),
            model: model.into(),
        }
    }

    /// The model used when none is picked; `None` for a custom server, whose models are unknown.
    fn default_model(base_url: &str) -> Option<&'static str> {
        match Service::of(base_url) {
            Service::OpenAI => Some(Self::OPENAI_DEFAULT_MODEL),
            Service::OpenRouter => Some(Self::OPENROUTER_DEFAULT_MODEL),
            Service::Custom => None,
        }
    }

    pub fn model(&self) -> &str {
        &self.model
    }

    /// The URL of `path` and the auth headers.
    fn endpoint(&self, path: &str) -> Result<Endpoint, LlmError> {
        let base = self.base_url.trim_end_matches('/');
        let url = format!("{base}/{path}");
        if reqwest::Url::parse(&url).map(|u| !u.scheme().starts_with("http")).unwrap_or(true) {
            return Err(LlmError::InvalidBaseUrl(self.base_url.clone()));
        }

        let mut headers = Vec::new();
        // Local servers like Ollama need no key.
        if !self.api_key.is_empty() {
            headers.push(("Authorization", format!("Bearer {}", self.api_key)));
        }
        Ok(Endpoint { url, headers })
    }

    pub fn models_request(&self) -> Result<Endpoint, LlmError> {
        self.endpoint("models")
    }

    pub fn make_request(&self, request: &ChatRequest) -> Result<HttpRequest, LlmError> {
        let Endpoint { url, headers } = self.endpoint("chat/completions")?;
        if self.model.is_empty() {
            return Err(LlmError::MissingModel);
        }
        let mut messages = vec![json!({ "role": "system", "content": request.system })];
        messages.extend(request.messages.iter().map(|m| json!(m)));
        let mut body = json!({ "model": self.model, "stream": true, "messages": messages });
        // The default models reason before they answer, which only delays a translation. Other
        // models are left alone: some refuse the setting.
        match Service::of(&self.base_url) {
            Service::OpenAI if self.model == Self::OPENAI_DEFAULT_MODEL => body["reasoning_effort"] = json!("none"),
            Service::OpenRouter if self.model == Self::OPENROUTER_DEFAULT_MODEL => body["reasoning"] = json!({ "effort": "none" }),
            _ => {}
        }
        Ok(HttpRequest { url, headers, body })
    }

    pub fn parse(event: &SseEvent) -> Result<StreamOutput, LlmError> {
        if event.data == "[DONE]" {
            return Ok(StreamOutput::Done);
        }
        let Ok(obj) = serde_json::from_str::<Value>(&event.data) else {
            return Ok(StreamOutput::Ignore);
        };
        if let Some(error) = obj.get("error") {
            let message = error["message"].as_str().unwrap_or("Unknown error").to_string();
            return Err(LlmError::Api { status: None, message });
        }
        match obj["choices"][0]["delta"]["content"].as_str() {
            Some(content) if !content.is_empty() => Ok(StreamOutput::Text(content.to_string())),
            _ => Ok(StreamOutput::Ignore),
        }
    }
}

impl ChatProvider for OpenAICompatibleProvider {
    fn display_name(&self) -> String {
        let service = match Service::of(&self.base_url) {
            Service::OpenAI => "OpenAI",
            Service::OpenRouter => "OpenRouter",
            Service::Custom => "OpenAI-compatible",
        };
        if self.model.is_empty() { service.into() } else { format!("{service} · {}", self.model) }
    }

    fn stream(&self, request: ChatRequest) -> TextStream {
        stream_sse(self.client.clone(), self.make_request(&request), Self::parse)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::llm::{complete, http_client};

    #[test]
    fn delta_and_done() {
        let chunk = SseEvent::data(r#"{"choices":[{"index":0,"delta":{"content":"Hi"}}]}"#);
        assert_eq!(OpenAICompatibleProvider::parse(&chunk), Ok(StreamOutput::Text("Hi".into())));
        assert_eq!(OpenAICompatibleProvider::parse(&SseEvent::data("[DONE]")), Ok(StreamOutput::Done));
    }

    #[test]
    fn request_url_and_auth() {
        let provider = OpenAICompatibleProvider::new(http_client(), "http://localhost:11434/v1/", "", "llama3");
        let request = provider.make_request(&ChatRequest::single("S", "t")).unwrap();
        assert_eq!(request.url, "http://localhost:11434/v1/chat/completions");
        assert_eq!(request.header("Authorization"), None);
        assert_eq!(request.body["messages"][0]["role"], "system");
        assert_eq!(request.body["messages"][1]["content"], "t");
    }

    #[test]
    fn bearer_when_key_set() {
        let provider = OpenAICompatibleProvider::new(http_client(), "", " sk ", "");
        let request = provider.make_request(&ChatRequest::single("S", "t")).unwrap();
        assert_eq!(request.url, "https://api.openai.com/v1/chat/completions");
        assert_eq!(request.header("authorization"), Some("Bearer sk"));
        assert_eq!(request.body["model"], "gpt-6-luna");
        assert_eq!(request.body["reasoning_effort"], "none");
    }

    #[test]
    fn default_models_do_not_reason() {
        let body = |url: &str, model: &str| {
            let provider = OpenAICompatibleProvider::new(http_client(), url, "k", model);
            provider.make_request(&ChatRequest::single("S", "t")).map(|r| r.body)
        };
        let openrouter = body("https://openrouter.ai/api/v1", "").unwrap();
        assert_eq!(openrouter["model"], "~deepseek/deepseek-flash-latest");
        assert_eq!(openrouter["reasoning"]["effort"], "none");
        // Another model may refuse the setting.
        let picked = body("https://openrouter.ai/api/v1", "openai/gpt-5").unwrap();
        assert!(picked.get("reasoning").is_none() && picked.get("reasoning_effort").is_none());
        // A custom server has no default model.
        assert_eq!(body("http://localhost:11434/v1", " "), Err(LlmError::MissingModel));
        assert!(LlmError::MissingModel.needs_settings());
    }

    #[test]
    fn invalid_base_url() {
        let provider = OpenAICompatibleProvider::new(http_client(), "ftp://x", "", "m");
        assert_eq!(
            provider.make_request(&ChatRequest::single("S", "t")).unwrap_err(),
            LlmError::InvalidBaseUrl("ftp://x".into())
        );
    }

    #[tokio::test]
    async fn streams_text() {
        use wiremock::matchers::{method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let server = MockServer::start().await;
        let body = "data: {\"choices\":[{\"delta\":{\"role\":\"assistant\"}}]}\n\n\
data: {\"choices\":[{\"delta\":{\"content\":\"Bon\"}}]}\n\n\
data: {\"choices\":[{\"delta\":{\"content\":\"jour\"}}]}\n\n\
data: [DONE]\n\n";
        Mock::given(method("POST"))
            .and(path("/v1/chat/completions"))
            .respond_with(ResponseTemplate::new(200).set_body_string(body))
            .mount(&server)
            .await;
        let provider = OpenAICompatibleProvider::new(http_client(), &format!("{}/v1", server.uri()), "", "m");
        assert_eq!(complete(&provider, ChatRequest::single("S", "Hello")).await.unwrap(), "Bonjour");
    }
}
