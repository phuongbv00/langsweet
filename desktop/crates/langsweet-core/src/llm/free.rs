//! LangSweet Free: the maintainer's proxy (`server/` in the repository). It needs no API key:
//! each install gets a device token the first time it translates, and has a daily quota. The
//! server picks the model.

use std::sync::Arc;
use std::time::Duration;

use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use tokio::sync::Mutex;

use super::{ChatProvider, ChatRequest, LlmError, OpenAICompatibleProvider, TextStream, http_error};

/// Where the device token is kept ("" = none yet).
pub trait TokenStore: Send + Sync {
    fn get(&self) -> String;
    fn set(&self, token: &str);
}

/// What is left of today's quota.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FreeQuota {
    /// 0–1.
    pub remaining: f64,
    /// The same for live translation, which is counted apart. `None`: the server does not say.
    #[serde(default)]
    pub live: Option<f64>,
    /// How many times minutes can still be written.
    #[serde(default)]
    pub minutes: Option<u32>,
    /// Seconds until it is full again.
    pub resets_in: u64,
}

#[derive(Clone)]
pub struct FreeProvider {
    client: reqwest::Client,
    base_url: String,
    tokens: Arc<dyn TokenStore>,
}

/// One registration at a time: a screenshot sends several requests at once.
static REGISTERING: Mutex<()> = Mutex::const_new(());

const TIMEOUT: Duration = Duration::from_secs(20);

impl FreeProvider {
    pub const NAME: &'static str = "LangSweet Free";

    /// `base_url` ends in `/v1`.
    pub fn new(client: reqwest::Client, base_url: &str, tokens: Arc<dyn TokenStore>) -> Self {
        Self { client, base_url: base_url.trim_end_matches('/').into(), tokens }
    }

    /// The stored token, or a new one when there is none or it is `refused`.
    async fn token(&self, refused: Option<&str>) -> Result<String, LlmError> {
        let usable = |token: &str| !token.is_empty() && Some(token) != refused;
        let _guard = REGISTERING.lock().await;
        let stored = self.tokens.get();
        if usable(&stored) {
            return Ok(stored);
        }
        #[derive(Deserialize)]
        struct Device {
            token: String,
        }
        let device: Device = self.send(self.client.post(format!("{}/devices", self.base_url))).await?;
        self.tokens.set(&device.token);
        Ok(device.token)
    }

    async fn send<T: serde::de::DeserializeOwned>(&self, request: reqwest::RequestBuilder) -> Result<T, LlmError> {
        let response = request.timeout(TIMEOUT).send().await?;
        let status = response.status();
        let retry_after = response.headers().get("retry-after").and_then(|v| v.to_str().ok()).map(str::to_string);
        let body = response.text().await?;
        if !status.is_success() {
            return Err(limit(http_error(status.as_u16(), &body, retry_after.as_deref())));
        }
        serde_json::from_str(&body).map_err(|_| LlmError::InvalidResponse)
    }

    /// `None` before the first translation: nothing is used yet.
    pub async fn quota(&self) -> Result<Option<FreeQuota>, LlmError> {
        let token = self.tokens.get();
        if token.is_empty() {
            return Ok(None);
        }
        self.send(self.client.get(format!("{}/quota", self.base_url)).bearer_auth(token)).await.map(Some)
    }

    fn chat(&self, token: &str, request: ChatRequest) -> TextStream {
        // The server picks the model; the name only has to be there.
        OpenAICompatibleProvider::new(self.client.clone(), &self.base_url, token, "default").stream(request)
    }
}

/// Every 429 of this server is a daily limit.
fn limit(error: LlmError) -> LlmError {
    match error {
        LlmError::RateLimited { retry_after } => {
            LlmError::FreeLimit { resets_in: retry_after.and_then(|s| s.parse().ok()).unwrap_or(24 * 3600) }
        }
        other => other,
    }
}

impl ChatProvider for FreeProvider {
    fn display_name(&self) -> String {
        Self::NAME.into()
    }

    fn stream(&self, request: ChatRequest) -> TextStream {
        let this = self.clone();
        Box::pin(async_stream::try_stream! {
            let mut token = this.token(None).await?;
            let mut chunks = this.chat(&token, request.clone());
            let mut first = chunks.next().await;
            if matches!(first, Some(Err(LlmError::Unauthorized(_)))) {
                // The server no longer knows this token: get another one, once.
                token = this.token(Some(&token)).await?;
                chunks = this.chat(&token, request);
                first = chunks.next().await;
            }
            while let Some(chunk) = first {
                yield chunk.map_err(limit)?;
                first = chunks.next().await;
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex as StdMutex;

    use wiremock::matchers::{header, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    use super::*;
    use crate::llm::{complete, http_client};

    #[derive(Default)]
    struct Memory(StdMutex<String>);

    impl TokenStore for Memory {
        fn get(&self) -> String {
            self.0.lock().unwrap().clone()
        }
        fn set(&self, token: &str) {
            *self.0.lock().unwrap() = token.into();
        }
    }

    fn provider(server: &MockServer, token: &str) -> (FreeProvider, Arc<Memory>) {
        let store = Arc::new(Memory(StdMutex::new(token.into())));
        (FreeProvider::new(http_client(), &format!("{}/v1/", server.uri()), store.clone()), store)
    }

    /// Issues "new" (`times` times) and accepts only that token.
    async fn server(times: u64) -> MockServer {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/v1/devices"))
            .respond_with(ResponseTemplate::new(200).set_body_string(r#"{"token":"new"}"#).set_delay(Duration::from_millis(30)))
            .expect(times)
            .mount(&server)
            .await;
        Mock::given(path("/v1/chat/completions"))
            .and(header("authorization", "Bearer new"))
            .respond_with(ResponseTemplate::new(200).set_body_string("data: {\"choices\":[{\"delta\":{\"content\":\"Chào\"}}]}\n\ndata: [DONE]\n\n"))
            .mount(&server)
            .await;
        Mock::given(path("/v1/chat/completions"))
            .respond_with(ResponseTemplate::new(401).set_body_string(r#"{"error":{"message":"Unknown device token."}}"#))
            .mount(&server)
            .await;
        server
    }

    fn ping() -> ChatRequest {
        ChatRequest::single("S", "Hello")
    }

    #[tokio::test]
    async fn registers_once_for_requests_at_the_same_time() {
        let server = server(1).await;
        let (free, store) = provider(&server, "");
        assert_eq!(free.quota().await, Ok(None));
        let (a, b) = tokio::join!(complete(&free, ping()), complete(&free, ping()));
        assert_eq!((a.unwrap().as_str(), b.unwrap().as_str()), ("Chào", "Chào"));
        assert_eq!(store.get(), "new");
    }

    #[tokio::test]
    async fn replaces_a_refused_token() {
        let server = server(1).await;
        let (free, store) = provider(&server, "old");
        assert_eq!(complete(&free, ping()).await.unwrap(), "Chào");
        assert_eq!(store.get(), "new");
    }

    #[tokio::test]
    async fn reports_the_daily_limit() {
        let server = MockServer::start().await;
        Mock::given(path("/v1/chat/completions"))
            .respond_with(ResponseTemplate::new(429).insert_header("retry-after", "17000").set_body_string("{}"))
            .mount(&server)
            .await;
        Mock::given(path("/v1/quota"))
            .and(header("authorization", "Bearer t"))
            .respond_with(ResponseTemplate::new(200).set_body_string(r#"{"remaining":0.25,"live":0.5,"minutes":5,"resetsIn":17000}"#))
            .mount(&server)
            .await;
        let (free, _) = provider(&server, "t");
        let error = complete(&free, ping()).await.unwrap_err();
        assert_eq!(error, LlmError::FreeLimit { resets_in: 17000 });
        assert!(error.needs_settings());
        assert_eq!(free.quota().await, Ok(Some(FreeQuota { remaining: 0.25, live: Some(0.5), minutes: Some(5), resets_in: 17000 })));
    }
}
