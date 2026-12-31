//! Windows and Linux: not yet.

use super::CaptureError;
use crate::app::settings::LiveAudio;

pub fn supported() -> bool {
    false
}

pub fn system_audio() -> bool {
    false
}

pub async fn permission(_audio: LiveAudio) -> Result<(), CaptureError> {
    Ok(())
}

pub struct Device;

impl Device {
    pub fn open<S>(_audio: LiveAudio, _sink: impl FnOnce(u32) -> S) -> Result<Self, CaptureError>
    where
        S: FnMut(&[f32]) + Send + 'static,
    {
        Err(CaptureError::Failed("not available on this system yet".into()))
    }

    pub fn current(&self) -> bool {
        true
    }
}
