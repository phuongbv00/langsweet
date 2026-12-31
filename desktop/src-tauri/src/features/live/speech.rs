//! Which speech recognition is used. The rest of the feature knows only [`SttProvider`], so
//! another vendor means another adapter and a choice made here.

use std::sync::{Arc, Mutex};

use langsweet_asr::{TinyAsr, models};
use langsweet_core::stt::{SttError, SttProvider};
use tauri::{AppHandle, Manager};

use crate::app::Http;

/// The recognizer in memory (about 150 MB), with its language.
#[derive(Default)]
pub struct Loaded(Mutex<Option<(String, Arc<dyn SttProvider>)>>);

impl Loaded {
    pub fn forget(&self) {
        *self.0.lock().unwrap() = None;
    }
}

/// Ids of the languages that can be recognized, as in [`langsweet_core::translate::Language`].
pub fn languages() -> Vec<&'static str> {
    models::MODELS.iter().flat_map(|model| model.languages).copied().collect()
}

/// The recognizer for `language`; its model is downloaded the first time.
pub async fn provider(app: &AppHandle, loaded: &Loaded, language: &str) -> Result<Arc<dyn SttProvider>, SttError> {
    if let Some((of, provider)) = &*loaded.0.lock().unwrap()
        && of == language
    {
        return Ok(provider.clone());
    }
    let unavailable = |e: String| SttError::Unavailable(e);
    let folder = app.path().app_local_data_dir().map_err(|e| unavailable(e.to_string()))?.join("speech");
    let client = app.state::<Http>().0.clone();
    models::download(&client, &folder, language).await?;
    let of = language.to_string();
    let provider = tauri::async_runtime::spawn_blocking(move || TinyAsr::load(&folder, &of)).await.map_err(|e| unavailable(e.to_string()))??;
    let provider: Arc<dyn SttProvider> = Arc::new(provider);
    *loaded.0.lock().unwrap() = Some((language.into(), provider.clone()));
    Ok(provider)
}
