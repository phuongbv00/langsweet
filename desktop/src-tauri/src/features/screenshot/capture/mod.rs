//! Lets the user pick a region of the screen and returns it as a PNG.

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;

#[derive(Debug, thiserror::Error)]
pub enum CaptureError {
    #[error("LangSweet needs Screen Recording access to read the screen.")]
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    PermissionDenied,
    #[error("Screenshots are not supported on this system yet.")]
    #[cfg_attr(not(target_os = "windows"), allow(dead_code))]
    Unsupported,
    #[error("Could not take the screenshot: {0}")]
    Failed(String),
}

/// Blocks until the user has picked a region; `Ok(None)` when they cancelled (Esc).
pub fn capture_region() -> Result<Option<Vec<u8>>, CaptureError> {
    #[cfg(target_os = "macos")]
    {
        macos::capture_region()
    }
    #[cfg(target_os = "linux")]
    {
        linux::capture_region()
    }
    #[cfg(target_os = "windows")]
    {
        Err(CaptureError::Unsupported)
    }
}

/// Whether the OS lets LangSweet read the screen (always true where no permission exists).
pub fn permission_granted() -> bool {
    #[cfg(target_os = "macos")]
    {
        macos::permission_granted()
    }
    #[cfg(not(target_os = "macos"))]
    {
        true
    }
}

pub const fn supported() -> bool {
    cfg!(any(target_os = "macos", target_os = "linux"))
}
