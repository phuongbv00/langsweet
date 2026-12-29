//! On-device text recognition: lines of text with their boxes, nothing leaves the machine.

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;

use langsweet_core::screenshot::OcrLine;
use tauri::AppHandle;

/// Gets everything ready, for ordinary screenshots first. Meant for a background thread at launch.
pub fn warm_up(app: &AppHandle) {
    if let Err(error) = prepare(app) {
        log::warn!("text recognition: {error}");
    }
    #[cfg(target_os = "macos")]
    macos::prepare_arabic();
}

/// Gets ready what ordinary screenshots need: Vision's models on macOS, a download on Linux.
/// Returns at once when that is done, and waits for the run in progress if there is one.
pub fn prepare(app: &AppHandle) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        let _ = app;
        macos::prepare();
        Ok(())
    }
    #[cfg(target_os = "linux")]
    {
        linux::prepare(app)
    }
    #[cfg(target_os = "windows")]
    {
        let _ = app;
        Ok(())
    }
}

/// Whether [`prepare`] has finished.
pub fn ready() -> bool {
    #[cfg(target_os = "macos")]
    {
        macos::ready()
    }
    #[cfg(target_os = "linux")]
    {
        linux::ready()
    }
    #[cfg(target_os = "windows")]
    {
        true
    }
}

/// Recognises the text in a PNG of `width`×`height` pixels.
pub fn recognize(png: &[u8], width: u32, height: u32) -> Result<Vec<OcrLine>, String> {
    #[cfg(target_os = "macos")]
    {
        macos::recognize(png, width, height)
    }
    #[cfg(target_os = "linux")]
    {
        let _ = (width, height);
        linux::recognize(png)
    }
    #[cfg(target_os = "windows")]
    {
        let _ = (png, width, height);
        Err("Text recognition is not supported on this system yet.".into())
    }
}
