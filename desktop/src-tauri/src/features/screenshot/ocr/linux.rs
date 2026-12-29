//! Linux has no text recognition of its own: `langsweet-ocr` runs PaddleOCR's models. The
//! model files (about 60 MB) are downloaded once, at the first launch, and kept in the
//! app's data folder. Pictures never leave the machine.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use langsweet_core::screenshot::OcrLine;
use langsweet_ocr::{MODELS, ModelFile, Ocr};
use sha2::{Digest, Sha256};
use tauri::{AppHandle, Manager};

use crate::app::Http;

/// Where the files are, once they are all there.
static FOLDER: OnceLock<PathBuf> = OnceLock::new();
/// One download at a time; a second caller waits for it.
static DOWNLOAD: Mutex<()> = Mutex::new(());
/// Loaded at the first screenshot, which takes a fraction of a second.
static LOADED: Mutex<Option<Arc<Ocr>>> = Mutex::new(None);

pub fn ready() -> bool {
    FOLDER.get().is_some()
}

/// Downloads the files that are missing. After a failure, the next call tries again.
pub fn prepare(app: &AppHandle) -> Result<(), String> {
    let _one = DOWNLOAD.lock().unwrap_or_else(|e| e.into_inner());
    if ready() {
        return Ok(());
    }
    let folder = app.path().app_local_data_dir().map_err(|e| e.to_string())?.join("ocr");
    std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    let client = app.state::<Http>().0.clone();
    for file in MODELS {
        let path = folder.join(file.name);
        if std::fs::metadata(&path).is_ok_and(|m| m.len() == file.size) {
            continue;
        }
        tauri::async_runtime::block_on(download(&client, file, &path))
            .map_err(|e| format!("could not download the text recognition models: {e}"))?;
    }
    let _ = FOLDER.set(folder);
    Ok(())
}

async fn download(client: &langsweet_core::llm::reqwest::Client, file: &ModelFile, path: &Path) -> Result<(), String> {
    let response = client.get(file.url).send().await.and_then(|r| r.error_for_status()).map_err(|e| e.to_string())?;
    let bytes = response.bytes().await.map_err(|e| e.to_string())?;
    if !genuine(file, &bytes) {
        return Err(format!("{} is not the expected file", file.name));
    }
    // Written aside first, so a file under its own name is always whole.
    let partial = path.with_extension("part");
    std::fs::write(&partial, &bytes).and_then(|_| std::fs::rename(&partial, path)).map_err(|e| e.to_string())
}

fn genuine(file: &ModelFile, bytes: &[u8]) -> bool {
    let hash: String = Sha256::digest(bytes).iter().map(|byte| format!("{byte:02x}")).collect();
    hash == file.sha256
}

fn loaded() -> Result<Arc<Ocr>, String> {
    let mut loaded = LOADED.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(ocr) = loaded.as_ref() {
        return Ok(ocr.clone());
    }
    let folder = FOLDER.get().ok_or("the text recognition models are not there yet")?;
    let mut files = Vec::new();
    for file in MODELS {
        let path = folder.join(file.name);
        let bytes = std::fs::read(&path).map_err(|e| e.to_string())?;
        if !genuine(file, &bytes) {
            let _ = std::fs::remove_file(&path); // downloaded again at the next launch
            return Err(format!("{} is damaged; restart LangSweet to download it again", file.name));
        }
        files.push(bytes);
    }
    let ocr = Arc::new(Ocr::load(files)?);
    *loaded = Some(ocr.clone());
    Ok(ocr)
}

pub fn recognize(png: &[u8]) -> Result<Vec<OcrLine>, String> {
    let image = image::load_from_memory(png).map_err(|e| e.to_string())?.to_rgb8();
    loaded()?.recognize(&image)
}
