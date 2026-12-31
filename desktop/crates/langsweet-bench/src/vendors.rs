//! What can be compared. A new speech-to-text adapter or provider needs only an entry here.
//! API keys come from the environment, never from the command line.

use std::path::Path;
use std::sync::{Arc, Mutex};

use langsweet_asr::{TinyAsr, models};
use langsweet_core::llm::{
    ChatProvider, ChatRequest, FreeProvider, OpenAICompatibleProvider, ProviderConfig, TextStream, TokenStore, build_provider,
    reqwest::Client,
};
use langsweet_core::stt::SttProvider;

/// Shown when a name is not known.
pub const STT: &str = "tinyasr, reference (no recognition: the true text, to see the translation alone)";
pub const LLM: &str = "claude[/model], openai[/model], openrouter[/model], http://server/v1#model, free (LangSweet Free at LANGSWEET_FREE_URL), echo (repeats the text, needs no key)";

/// `None` for "reference".
pub async fn stt(name: &str, language: &str, client: &Client, cache: &Path) -> Result<Option<Arc<dyn SttProvider>>, String> {
    Ok(Some(match name {
        "reference" => return Ok(None),
        "tinyasr" => {
            let folder = cache.join("speech");
            models::download(client, &folder, &[language], |_, _| ()).await.map_err(|e| e.to_string())?;
            Arc::new(TinyAsr::load(&folder, &[language]).map_err(|e| e.to_string())?)
        }
        _ => return Err(format!("unknown speech-to-text \"{name}\". Known: {STT}")),
    }))
}

pub fn llm(name: &str, client: &Client) -> Result<Arc<dyn ChatProvider>, String> {
    if name == "echo" {
        return Ok(Arc::new(Echo));
    }
    let key = |variable: &str| std::env::var(variable).map_err(|_| format!("{name} needs the environment variable {variable}"));
    if name == "free" {
        return Ok(Arc::new(FreeProvider::new(client.clone(), &key("LANGSWEET_FREE_URL")?, Arc::new(Token::default()))));
    }
    let compatible = |url: &str, model: &str| ProviderConfig::OpenAICompatible { base_url: url.into(), model: model.into() };
    let (config, key) = if name.starts_with("http") {
        let (url, model) = name.split_once('#').ok_or("write the server as http://server/v1#model")?;
        (compatible(url, model), std::env::var("BENCH_API_KEY").unwrap_or_default())
    } else {
        let (vendor, model) = name.split_once('/').unwrap_or((name, ""));
        match vendor {
            "claude" => (ProviderConfig::Claude { model: model.into() }, key("ANTHROPIC_API_KEY")?),
            "openai" => (compatible(OpenAICompatibleProvider::DEFAULT_BASE_URL, model), key("OPENAI_API_KEY")?),
            "openrouter" => (compatible("https://openrouter.ai/api/v1", model), key("OPENROUTER_API_KEY")?),
            _ => return Err(format!("unknown model provider \"{name}\". Known: {LLM}")),
        }
    };
    Ok(build_provider(&config, &key, client.clone()))
}

/// A new device for each run.
#[derive(Default)]
struct Token(Mutex<String>);

impl TokenStore for Token {
    fn get(&self) -> String {
        self.0.lock().unwrap().clone()
    }
    fn set(&self, token: &str) {
        *self.0.lock().unwrap() = token.into();
    }
}

/// Answers with the lines it was asked to translate: to try the benchmark itself.
struct Echo;

impl ChatProvider for Echo {
    fn display_name(&self) -> String {
        "Echo".into()
    }

    fn stream(&self, request: ChatRequest) -> TextStream {
        let answer = request.messages.last().map(|m| m.content.clone()).unwrap_or_default();
        Box::pin(futures_util::stream::iter([Ok(answer)]))
    }
}
