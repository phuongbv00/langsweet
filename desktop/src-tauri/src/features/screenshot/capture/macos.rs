//! macOS: the system's own region picker (`screencapture -i`, as ⌘⇧4), which already handles
//! several displays, Retina scaling, Esc to cancel and Space to pick a window.

use std::path::PathBuf;
use std::process::Command;

use core_graphics::access::ScreenCaptureAccess;

use super::CaptureError;

pub fn permission_granted() -> bool {
    ScreenCaptureAccess.preflight()
}

pub fn capture_region() -> Result<Option<Vec<u8>>, CaptureError> {
    if !permission_granted() {
        // Adds qTranslate to System Settings → Screen Recording and shows the system prompt once.
        ScreenCaptureAccess.request();
        return Err(CaptureError::PermissionDenied);
    }

    let path = temp_path();
    let _ = std::fs::remove_file(&path);
    // -i interactive, -x no sound, -o no window shadow.
    let status = Command::new("/usr/sbin/screencapture")
        .args(["-i", "-x", "-o", "-t", "png"])
        .arg(&path)
        .status()
        .map_err(|e| CaptureError::Failed(e.to_string()))?;
    if !status.success() {
        return Err(CaptureError::Failed(format!("screencapture exited with {status}")));
    }
    // No file: the user pressed Esc.
    let Ok(png) = std::fs::read(&path) else { return Ok(None) };
    let _ = std::fs::remove_file(&path);
    Ok(Some(png))
}

fn temp_path() -> PathBuf {
    std::env::temp_dir().join(format!("qtranslate-screenshot-{}.png", std::process::id()))
}
