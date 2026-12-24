//! The models an account can use, from the provider's `/models` endpoint.

use std::time::Duration;

use serde::Serialize;
use serde_json::Value;

use super::{ClaudeProvider, LlmError, OpenAICompatibleProvider, ProviderConfig, http_error};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ModelInfo {
    pub id: String,
    /// The provider's own name for it, when it has one ("Claude Opus 5.6").
    pub name: Option<String>,
}

/// A URL and its auth headers, as plain data.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Endpoint {
    pub url: String,
    pub headers: Vec<(&'static str, String)>,
}

/// Every model of the provider, newest first.
pub async fn list_models(config: &ProviderConfig, api_key: &str, client: reqwest::Client) -> Result<Vec<ModelInfo>, LlmError> {
    let request = match config {
        ProviderConfig::Claude { model } => ClaudeProvider::new(client.clone(), api_key, model).models_request(),
        ProviderConfig::OpenAICompatible { base_url, model } => {
            OpenAICompatibleProvider::new(client.clone(), base_url, api_key, model).models_request()
        }
    }?;
    fetch(client, request).await
}

async fn fetch(client: reqwest::Client, request: Endpoint) -> Result<Vec<ModelInfo>, LlmError> {
    let mut builder = client.get(&request.url).timeout(Duration::from_secs(20));
    for (name, value) in &request.headers {
        builder = builder.header(*name, value);
    }
    let response = builder.send().await?;
    let status = response.status();
    let body = response.text().await?;
    if !status.is_success() {
        let body: String = body.chars().take(8_000).collect();
        return Err(http_error(status.as_u16(), &body, None));
    }
    parse(&body).ok_or_else(|| LlmError::Api { status: None, message: "The server sent no model list.".into() })
}

/// `{"data": [{"id", …}]}`, the shape Anthropic and OpenAI-compatible servers share.
fn parse(body: &str) -> Option<Vec<ModelInfo>> {
    let value: Value = serde_json::from_str(body).ok()?;
    let mut entries: Vec<&Value> = value["data"].as_array()?.iter().collect();
    // OpenAI's list is in no order. Anthropic has no `created`, but sends the newest first (the sort is stable).
    entries.sort_by_key(|m| std::cmp::Reverse(m["created"].as_i64().unwrap_or(0)));
    let info = |m: &Value| {
        let name = m["display_name"].as_str().or(m["name"].as_str()).map(str::to_string);
        Some(ModelInfo { id: m["id"].as_str()?.to_string(), name })
    };
    Some(entries.into_iter().filter_map(info).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::llm::http_client;
    use wiremock::matchers::{header, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    fn ids(models: &[ModelInfo]) -> Vec<&str> {
        models.iter().map(|m| m.id.as_str()).collect()
    }

    #[test]
    fn claude_request() {
        let request = ClaudeProvider::new(http_client(), " k ", "").models_request().unwrap();
        assert_eq!(request.url, "https://api.anthropic.com/v1/models?limit=1000");
        assert!(request.headers.contains(&("x-api-key", "k".into())));
        assert!(request.headers.contains(&("anthropic-version", ClaudeProvider::API_VERSION.into())));
        let no_key = ClaudeProvider::new(http_client(), "", "").models_request();
        assert_eq!(no_key, Err(LlmError::MissingApiKey { provider: "Claude".into() }));
    }

    #[test]
    fn keeps_the_order_without_dates_and_reads_names() {
        let models = parse(r#"{"data":[{"id":"b","display_name":"B"},{"id":"a"}]}"#).unwrap();
        assert_eq!(ids(&models), ["b", "a"]);
        assert_eq!(models[0].name.as_deref(), Some("B"));
        assert_eq!(models[1].name, None);
        assert_eq!(parse("<html>"), None);
        assert_eq!(parse("{}"), None);
    }

    #[tokio::test]
    async fn openai_compatible_newest_first() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/v1/models"))
            .and(header("authorization", "Bearer k"))
            .respond_with(ResponseTemplate::new(200).set_body_string(r#"{"data":[{"id":"old","created":1},{"id":"new","created":2}]}"#))
            .mount(&server)
            .await;
        let config = ProviderConfig::OpenAICompatible { base_url: format!("{}/v1/", server.uri()), model: String::new() };
        assert_eq!(ids(&list_models(&config, "k", http_client()).await.unwrap()), ["new", "old"]);
    }

    #[tokio::test]
    async fn reports_a_wrong_key() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .respond_with(ResponseTemplate::new(401).set_body_string(r#"{"error":{"message":"bad key"}}"#))
            .mount(&server)
            .await;
        let config = ProviderConfig::OpenAICompatible { base_url: server.uri(), model: String::new() };
        assert!(matches!(list_models(&config, "k", http_client()).await, Err(LlmError::Unauthorized(_))));
    }
}
