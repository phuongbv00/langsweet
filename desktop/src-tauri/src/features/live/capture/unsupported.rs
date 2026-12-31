//! Windows and Linux: not yet.

use super::{CaptureError, Microphone, Sound};

pub fn supported() -> bool {
    false
}

pub fn system_audio() -> bool {
    false
}

pub async fn permission(_sound: &Sound) -> Result<(), CaptureError> {
    Ok(())
}

pub fn microphones() -> Vec<Microphone> {
    Vec::new()
}

pub struct Device;

impl Device {
    pub fn open<S>(_sound: &Sound, _sink: impl FnOnce(u32) -> S) -> Result<Self, CaptureError>
    where
        S: FnMut(&[f32]) + Send + 'static,
    {
        Err(CaptureError::Failed("not available on this system yet".into()))
    }

    pub fn current(&self) -> bool {
        true
    }
}

pub fn watch_microphones(_changed: impl Fn() + Send + Sync + 'static) {}
