//! Linux: the desktop's own screenshot dialog, through the XDG portal. It works the same on
//! X11 and Wayland, and asks for no permission, since the user takes the picture themself.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use ashpd::desktop::ResponseError;
use ashpd::desktop::screenshot::Screenshot;

use super::CaptureError;
use crate::app::linux::system_command;

/// How long GNOME may take to save a picture it did not announce.
const SAVE_WAIT: Duration = Duration::from_millis(1000);

pub fn capture_region() -> Result<Option<Vec<u8>>, CaptureError> {
    let start = SystemTime::now();
    let response = tauri::async_runtime::block_on(async {
        Screenshot::request().interactive(true).modal(true).send().await?.response()
    });
    let screenshot = match response {
        Ok(screenshot) => screenshot,
        Err(ashpd::Error::Response(ResponseError::Cancelled)) => return Ok(None),
        // GNOME answers this when the user cancels, but also, with animations turned off,
        // when its dialog closes before the picture is saved.
        Err(ashpd::Error::Response(ResponseError::Other)) => return Ok(saved_since(start)),
        Err(error) => return Err(CaptureError::Failed(format!("the desktop's screenshot service answered: {error}"))),
    };
    let path = tauri::Url::parse(screenshot.uri().as_str())
        .ok()
        .and_then(|uri| uri.to_file_path().ok())
        .ok_or_else(|| CaptureError::Failed("the desktop returned no file".into()))?;
    let png = std::fs::read(&path).map_err(|e| CaptureError::Failed(e.to_string()))?;
    // GNOME keeps the picture in Pictures/Screenshots: this one was only meant for LangSweet.
    let _ = std::fs::remove_file(&path);
    Ok(Some(png))
}

/// The picture GNOME saved after `start`, if any. It is left where it is, since nothing says
/// for sure that it is the one LangSweet asked for.
fn saved_since(start: SystemTime) -> Option<Vec<u8>> {
    let output = system_command("xdg-user-dir").arg("PICTURES").output().ok()?;
    let pictures = PathBuf::from(String::from_utf8_lossy(&output.stdout).trim());
    let deadline = SystemTime::now() + SAVE_WAIT;
    loop {
        if let Some(path) = newest_png(&pictures, start)
            && let Ok(png) = std::fs::read(path)
            // Whole, not still being written.
            && image::load_from_memory(&png).is_ok()
        {
            return Some(png);
        }
        if SystemTime::now() > deadline {
            return None;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// Looks in the folders of `pictures`: the name of "Screenshots" is translated.
fn newest_png(pictures: &Path, start: SystemTime) -> Option<PathBuf> {
    let entries = |folder: &Path| std::fs::read_dir(folder).into_iter().flatten().flatten().map(|entry| entry.path());
    entries(pictures)
        .filter(|folder| folder.is_dir())
        .flat_map(|folder| entries(&folder).collect::<Vec<_>>())
        .filter(|path| path.extension().is_some_and(|extension| extension == "png"))
        .filter_map(|path| Some((std::fs::metadata(&path).ok()?.modified().ok()?, path)))
        .filter(|(modified, _)| *modified >= start)
        .max_by_key(|(modified, _)| *modified)
        .map(|(_, path)| path)
}
