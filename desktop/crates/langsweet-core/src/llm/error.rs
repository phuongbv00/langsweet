use thiserror::Error;

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum LlmError {
    #[error("No API key for {provider}. Add one in Settings.")]
    MissingApiKey { provider: String },

    /// The server has no default model and none was picked.
    #[error("No model selected. Choose one in Settings → AI Service.")]
    MissingModel,

    #[error("Invalid base URL: {0}")]
    InvalidBaseUrl(String),

    #[error("The API key is invalid or lacks permission.{}", suffix(.0))]
    Unauthorized(Option<String>),

    #[error("{}", rate_limited(.retry_after))]
    RateLimited { retry_after: Option<String> },

    /// LangSweet Free: today's quota (of this device, or of everyone) is used up.
    #[error("LangSweet Free has reached today's limit. Try again in {}, or add an AI service with your own API key.", wait(*.resets_in))]
    FreeLimit { resets_in: u64 },

    #[error("The server is overloaded. Please try again.{}", suffix(.0))]
    Overloaded(Option<String>),

    #[error("The model declined to translate this text{}.", category.as_ref().map(|c| format!(" ({c})")).unwrap_or_default())]
    Refusal { category: Option<String> },

    #[error("{}{message}", status.map(|s| format!("Error {s}: ")).unwrap_or_else(|| "Error: ".into()))]
    Api { status: Option<u16>, message: String },

    #[error("Invalid response from the server.")]
    InvalidResponse,

    #[error("Network error: {0}")]
    Network(String),
}

impl LlmError {
    /// True when Settings can fix it (a missing key or model…): the UI then offers to open it.
    pub fn needs_settings(&self) -> bool {
        matches!(self, Self::MissingApiKey { .. } | Self::MissingModel | Self::FreeLimit { .. } | Self::Unauthorized(_) | Self::InvalidBaseUrl(_))
    }
}

fn suffix(message: &Option<String>) -> String {
    match message {
        Some(m) if !m.is_empty() => format!("\n{m}"),
        _ => String::new(),
    }
}

/// "about 5 hours", "20 minutes".
fn wait(seconds: u64) -> String {
    match seconds.div_ceil(60) {
        minutes @ 0..90 => format!("{} minutes", minutes.max(2)),
        minutes => format!("about {} hours", (minutes + 30) / 60),
    }
}

fn rate_limited(retry_after: &Option<String>) -> String {
    match retry_after {
        Some(s) => format!("Rate limited. Try again in {s} seconds."),
        None => "Rate limited. Try again in a few minutes.".into(),
    }
}

impl From<reqwest::Error> for LlmError {
    fn from(error: reqwest::Error) -> Self {
        if error.is_timeout() {
            return Self::Network("the request timed out".into());
        }
        if error.is_connect() {
            return Self::Network(format!("could not connect to the server ({})", root_cause(&error)));
        }
        Self::Network(root_cause(&error))
    }
}

fn root_cause(error: &(dyn std::error::Error + 'static)) -> String {
    let mut current = error;
    while let Some(source) = current.source() {
        current = source;
    }
    current.to_string()
}

/// Pulls `error.message` out of an error body, falling back to the raw body.
pub(crate) fn error_message(body: &str) -> Option<String> {
    if let Ok(value) = serde_json::from_str::<serde_json::Value>(body)
        && let Some(message) = value.pointer("/error/message").and_then(|m| m.as_str())
    {
        return Some(message.to_string());
    }
    let trimmed = body.trim();
    (!trimmed.is_empty()).then(|| trimmed.chars().take(500).collect())
}

/// Maps a non-2xx HTTP status (shared by both providers).
pub fn http_error(status: u16, body: &str, retry_after: Option<&str>) -> LlmError {
    let message = error_message(body);
    match status {
        401 | 403 => LlmError::Unauthorized(message),
        429 => LlmError::RateLimited { retry_after: retry_after.map(str::to_string) },
        500..=599 => LlmError::Overloaded(message),
        _ => LlmError::Api {
            status: Some(status),
            message: message.unwrap_or_else(|| {
                reqwest::StatusCode::from_u16(status)
                    .ok()
                    .and_then(|s| s.canonical_reason())
                    .unwrap_or("Unknown error")
                    .to_string()
            }),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn http_error_mapping() {
        let body = r#"{"type":"error","error":{"type":"authentication_error","message":"invalid x-api-key"}}"#;
        assert_eq!(http_error(401, body, None), LlmError::Unauthorized(Some("invalid x-api-key".into())));
        assert_eq!(http_error(429, "", Some("12")), LlmError::RateLimited { retry_after: Some("12".into()) });
        assert_eq!(http_error(529, "", None), LlmError::Overloaded(None));
        assert_eq!(http_error(404, "", None), LlmError::Api { status: Some(404), message: "Not Found".into() });
    }

    #[test]
    fn messages_match_the_swift_app() {
        assert_eq!(
            LlmError::MissingApiKey { provider: "Claude".into() }.to_string(),
            "No API key for Claude. Add one in Settings."
        );
        assert_eq!(
            LlmError::Refusal { category: Some("cyber".into()) }.to_string(),
            "The model declined to translate this text (cyber)."
        );
        assert_eq!(
            LlmError::Unauthorized(Some("bad".into())).to_string(),
            "The API key is invalid or lacks permission.\nbad"
        );
        assert_eq!(
            LlmError::FreeLimit { resets_in: 17000 }.to_string(),
            "LangSweet Free has reached today's limit. Try again in about 5 hours, or add an AI service with your own API key."
        );
        assert!(LlmError::FreeLimit { resets_in: 1200 }.to_string().contains("in 20 minutes,"));
        assert_eq!(LlmError::Api { status: None, message: "x".into() }.to_string(), "Error: x");
    }
}
