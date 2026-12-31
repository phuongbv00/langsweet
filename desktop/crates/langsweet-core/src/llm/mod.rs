//! Generic streaming chat over LLM HTTP APIs.

mod claude;
mod error;
mod free;
mod models;
mod openai;
pub mod sse;

use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use futures_util::{Stream, StreamExt};
use serde::{Deserialize, Serialize};

pub use claude::ClaudeProvider;
/// Re-exported so apps share the same HTTP client type.
pub use reqwest;
pub use error::{LlmError, http_error};
pub use free::{FreeProvider, FreeQuota, TokenStore};
pub use models::{ModelInfo, list_models};
pub use openai::OpenAICompatibleProvider;
use sse::{SseEvent, SseLineParser};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    User,
    Assistant,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Message {
    pub role: Role,
    pub content: String,
}

impl Message {
    pub fn user(content: impl Into<String>) -> Self {
        Self { role: Role::User, content: content.into() }
    }
    pub fn assistant(content: impl Into<String>) -> Self {
        Self { role: Role::Assistant, content: content.into() }
    }
}

/// One chat completion: a system prompt plus any number of turns (the last one is the user's).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatRequest {
    pub system: String,
    pub messages: Vec<Message>,
    pub max_tokens: u32,
    /// The next request will repeat this one and go on from there: worth caching, where the
    /// provider has to be told (Claude). Others cache by themselves.
    pub continues: bool,
}

impl ChatRequest {
    pub fn new(system: impl Into<String>, messages: Vec<Message>) -> Self {
        Self { system: system.into(), messages, max_tokens: 4096, continues: false }
    }

    /// A single-turn request.
    pub fn single(system: impl Into<String>, user: impl Into<String>) -> Self {
        Self::new(system, vec![Message::user(user)])
    }
}

/// A stream of visible text chunks.
pub type TextStream = Pin<Box<dyn Stream<Item = Result<String, LlmError>> + Send>>;

/// A backend that turns a [`ChatRequest`] into a stream of text chunks.
pub trait ChatProvider: Send + Sync {
    /// Human-readable label, e.g. "Claude · claude-haiku-5-5".
    fn display_name(&self) -> String;

    fn stream(&self, request: ChatRequest) -> TextStream;
}

/// Collects the whole stream into one string.
pub async fn complete(provider: &dyn ChatProvider, request: ChatRequest) -> Result<String, LlmError> {
    let mut stream = provider.stream(request);
    let mut result = String::new();
    while let Some(chunk) = stream.next().await {
        result.push_str(&chunk?);
    }
    Ok(result)
}

/// The provider the user configured, with everything needed to build it except the key.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum ProviderConfig {
    #[serde(rename_all = "camelCase")]
    Claude { model: String },
    #[serde(rename_all = "camelCase")]
    OpenAICompatible { base_url: String, model: String },
}

impl ProviderConfig {
    /// The model requests are sent to: the picked one, else the provider's default, if it has one.
    pub fn model(&self) -> Option<String> {
        let client = reqwest::Client::new();
        let model = match self {
            Self::Claude { model } => ClaudeProvider::new(client, "", model).model().to_string(),
            Self::OpenAICompatible { base_url, model } => OpenAICompatibleProvider::new(client, base_url, "", model).model().to_string(),
        };
        (!model.is_empty()).then_some(model)
    }
}

pub fn build_provider(config: &ProviderConfig, api_key: &str, client: reqwest::Client) -> Arc<dyn ChatProvider> {
    match config {
        ProviderConfig::Claude { model } => Arc::new(ClaudeProvider::new(client, api_key, model)),
        ProviderConfig::OpenAICompatible { base_url, model } => {
            Arc::new(OpenAICompatibleProvider::new(client, base_url, api_key, model))
        }
    }
}

/// An HTTP client suited to streaming: a connect timeout and a per-read idle timeout
/// (an overall timeout would cut long answers off).
pub fn http_client() -> reqwest::Client {
    reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(15))
        .read_timeout(Duration::from_secs(120))
        .user_agent(concat!("LangSweet/", env!("CARGO_PKG_VERSION")))
        .build()
        .expect("HTTP client")
}

/// A request as plain data, so its shape can be unit-tested without the network.
#[derive(Debug, Clone)]
pub struct HttpRequest {
    pub url: String,
    pub headers: Vec<(&'static str, String)>,
    pub body: serde_json::Value,
}

impl HttpRequest {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str())
    }
}

/// What one SSE event means for the text stream.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StreamOutput {
    Text(String),
    Done,
    Ignore,
}

/// Sends `request` and turns the SSE response into text chunks using `parse`.
#[allow(clippy::collapsible_if)] // the try_stream! body is parsed as edition 2021: no let-chains
pub(crate) fn stream_sse(
    client: reqwest::Client,
    request: Result<HttpRequest, LlmError>,
    parse: fn(&SseEvent) -> Result<StreamOutput, LlmError>,
) -> TextStream {
    Box::pin(async_stream::try_stream! {
        let request = request?;
        let mut builder = client.post(&request.url).json(&request.body);
        for (name, value) in &request.headers {
            builder = builder.header(*name, value);
        }
        let response = builder.send().await?;

        let status = response.status();
        if !status.is_success() {
            let retry_after = response
                .headers()
                .get("retry-after")
                .and_then(|v| v.to_str().ok())
                .map(str::to_string);
            let body = response.text().await.unwrap_or_default();
            let body: String = body.chars().take(8_000).collect();
            Err(http_error(status.as_u16(), &body, retry_after.as_deref()))?;
            return;
        }

        let mut bytes = response.bytes_stream();
        let mut buffer: Vec<u8> = Vec::new();
        let mut parser = SseLineParser::new();
        let mut finished = false;

        'outer: while let Some(chunk) = bytes.next().await {
            buffer.extend_from_slice(&chunk?);
            while let Some(newline) = buffer.iter().position(|&b| b == b'\n') {
                let line: Vec<u8> = buffer.drain(..=newline).collect();
                let line = String::from_utf8_lossy(&line[..line.len() - 1]);
                let Some(event) = parser.feed(&line) else { continue };
                match parse(&event)? {
                    StreamOutput::Text(text) => yield text,
                    StreamOutput::Done => { finished = true; break 'outer; }
                    StreamOutput::Ignore => {}
                }
            }
        }
        if !finished && !buffer.is_empty() {
            // Last line without a trailing newline.
            let line = String::from_utf8_lossy(&buffer).into_owned();
            if let Some(event) = parser.feed(&line) {
                if let StreamOutput::Text(text) = parse(&event)? {
                    yield text;
                }
            }
        }
    })
}
