//! Sound for speech recognition: what the computer plays, the microphone, or a recording.

#[cfg_attr(target_os = "macos", path = "macos.rs")]
#[cfg_attr(not(target_os = "macos"), path = "unsupported.rs")]
mod os;

use std::sync::Arc;
use std::time::Duration;

use langsweet_core::stt::{PcmFrame, audio::Converter};
use tokio::sync::{mpsc, oneshot};
use tokio::time::Instant;

use crate::app::settings::LiveAudio;

pub use os::{permission, supported, system_audio};

/// Without sound for this long, silence is sent instead: the recognizer waits for it to finish a line.
const GAP: Duration = Duration::from_millis(300);
/// How often to look whether the sound device is still the right one.
const CHECK: Duration = Duration::from_secs(2);

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CaptureError {
    /// The user does not let LangSweet listen.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    #[error("{}", denied(*.0))]
    Denied(LiveAudio),
    #[error("Could not listen: {0}")]
    Failed(String),
}

fn denied(audio: LiveAudio) -> &'static str {
    match audio {
        LiveAudio::Microphone => "LangSweet may not use the microphone. Allow it in System Settings, then start again.",
        LiveAudio::System => "LangSweet may not listen to this Mac's sound. Allow it in System Settings, then start again.",
    }
}

/// Listens until it is dropped.
pub struct Capture {
    _stop: oneshot::Sender<()>,
}

/// Sends sound to `to` from now on; `to` is dropped when the capture is.
pub async fn start(audio: LiveAudio, rate: u32, to: mpsc::Sender<PcmFrame>) -> Result<Capture, CaptureError> {
    let (sender, frames) = mpsc::unbounded_channel();
    let device = open(audio, rate, sender.clone()).await?;
    // The system may have asked while the device was opened, and the user said no.
    permission(audio).await?;
    let (stop, stopped) = oneshot::channel();
    tauri::async_runtime::spawn(pump(audio, rate, device, sender, frames, to, stopped));
    Ok(Capture { _stop: stop })
}

/// Plays `recording` as if it were heard now.
pub fn play(recording: Arc<PcmFrame>, rate: u32, to: mpsc::Sender<PcmFrame>) -> Capture {
    let (stop, mut stopped) = oneshot::channel();
    tauri::async_runtime::spawn(async move {
        let start = Instant::now();
        let step = rate as usize / 10;
        for n in 0u32.. {
            tokio::select! {
                _ = &mut stopped => return,
                () = tokio::time::sleep_until(start + Duration::from_millis(100) * (n + 1)) => {}
            }
            let at = (n as usize * step).min(recording.len());
            let mut frame = recording[at..(at + step).min(recording.len())].to_vec();
            frame.resize(step, 0);
            if to.send(frame).await.is_err() {
                return;
            }
        }
    });
    Capture { _stop: stop }
}

async fn open(audio: LiveAudio, rate: u32, frames: mpsc::UnboundedSender<PcmFrame>) -> Result<os::Device, CaptureError> {
    // Opening a device can take a while, a Bluetooth headset's above all.
    let open = move || {
        os::Device::open(audio, move |device_rate| {
            let mut converter = Converter::new(device_rate, 1, rate);
            move |samples: &[f32]| {
                let _ = frames.send(converter.push(samples));
            }
        })
    };
    tauri::async_runtime::spawn_blocking(open).await.unwrap_or_else(|e| Err(CaptureError::Failed(e.to_string())))
}

async fn pump(
    audio: LiveAudio,
    rate: u32,
    device: os::Device,
    sender: mpsc::UnboundedSender<PcmFrame>,
    mut frames: mpsc::UnboundedReceiver<PcmFrame>,
    to: mpsc::Sender<PcmFrame>,
    mut stopped: oneshot::Receiver<()>,
) {
    let mut device = Some(device);
    let mut check = tokio::time::interval(CHECK);
    let mut last = Instant::now();
    loop {
        let frame = tokio::select! {
            _ = &mut stopped => break,
            _ = check.tick() => {
                // Another microphone was plugged in, or the device is gone. Until one opens, silence.
                if !device.as_ref().is_some_and(os::Device::current) {
                    drop(device.take());
                    match open(audio, rate, sender.clone()).await {
                        Ok(new) => device = Some(new),
                        Err(error) => log::warn!("could not listen again: {error}"),
                    }
                }
                continue;
            }
            Some(frame) = frames.recv() => {
                last = Instant::now();
                frame
            }
            () = tokio::time::sleep_until(last + GAP) => {
                last += GAP;
                vec![0; (rate as u64 * GAP.as_millis() as u64 / 1000) as usize]
            }
        };
        if !frame.is_empty() && to.send(frame).await.is_err() {
            break;
        }
    }
    // Stopping a device can wait for its last sound.
    let _ = tauri::async_runtime::spawn_blocking(move || drop(device)).await;
}
