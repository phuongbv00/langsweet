//! Which speech recognition is used. The rest of the feature knows only [`SttProvider`], so
//! another vendor means another adapter and a choice made here.

use std::sync::{Arc, Mutex};

use langsweet_asr::{TinyAsr, models};
use langsweet_core::stt::{SttError, SttProvider};
use tauri::{AppHandle, Manager};

use crate::app::Http;

/// The recognizer in memory (about 150 MB for each language), with its languages.
#[derive(Default)]
pub struct Loaded(Mutex<Option<Recognizer>>);

type Recognizer = (Vec<String>, Arc<dyn SttProvider>);

impl Loaded {
    pub fn forget(&self) {
        *self.0.lock().unwrap() = None;
    }
}

/// Ids of the languages that can be recognized, as in [`langsweet_core::translate::Language`].
pub fn languages() -> Vec<&'static str> {
    models::MODELS.iter().flat_map(|model| model.languages).copied().collect()
}

/// What to recognize in a talk in `source` that is translated into `target`: both, if possible.
pub fn spoken(source: &str, target: &str) -> Vec<String> {
    let base = |language: &str| language.split('-').next().unwrap_or(language).to_lowercase();
    let mut languages = vec![source.to_string()];
    if base(source) != base(target) && models::for_language(target).is_some() {
        languages.push(target.into());
    }
    languages
}

/// The recognizer for `languages`; their models are downloaded the first time, and `on_download` told
/// the percentage.
pub async fn provider(
    app: &AppHandle,
    loaded: &Loaded,
    languages: &[String],
    on_download: impl Fn(u8),
) -> Result<Arc<dyn SttProvider>, SttError> {
    if let Some((of, provider)) = &*loaded.0.lock().unwrap()
        && of == languages
    {
        return Ok(provider.clone());
    }
    let unavailable = |e: String| SttError::Unavailable(e);
    let folder = app.path().app_local_data_dir().map_err(|e| unavailable(e.to_string()))?.join("speech");
    let client = app.state::<Http>().0.clone();
    let codes: Vec<&str> = languages.iter().map(String::as_str).collect();
    models::download(&client, &folder, &codes, |done, total| on_download((done * 100 / total.max(1)).min(100) as u8)).await?;
    let of = languages.to_vec();
    let load = move || TinyAsr::load(&folder, &of.iter().map(String::as_str).collect::<Vec<_>>());
    let provider = tauri::async_runtime::spawn_blocking(load).await.map_err(|e| unavailable(e.to_string()))??;
    let provider: Arc<dyn SttProvider> = Arc::new(provider);
    *loaded.0.lock().unwrap() = Some((languages.to_vec(), provider.clone()));
    Ok(provider)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn listens_for_both_languages_if_it_can() {
        assert_eq!(spoken("ja", "vi"), ["ja", "vi"]);
        assert_eq!(spoken("ja", "ko"), ["ja"]);
        assert_eq!(spoken("en", "en-US"), ["en"]);
    }
}
