//! On-device text recognition: lines of text with their boxes, nothing leaves the machine.

#[cfg(target_os = "macos")]
mod macos;

use std::sync::Once;

use langsweet_core::screenshot::OcrLine;

/// Vision has several models and prepares each one when a picture first needs it: about 15 s
/// apiece, again for each new build of the app (every update), then cached on disk. This
/// picture of Latin and CJK labels needs all four that ordinary screenshots use. Do not swap it
/// for a simpler one without checking on a build that never ran (the ignored test in
/// `macos.rs`): one line of text needs only three, a picture without text fewer still.
const COMMON: (&[u8], u32, u32) = (include_bytes!("warm-up.png"), 1512, 472);
/// Arabic has a model of its own.
const ARABIC: (&[u8], u32, u32) = (include_bytes!("warm-up-arabic.png"), 640, 64);

static PREPARED: Once = Once::new();

/// Prepares every model, the common ones first. Meant for a background thread at launch.
pub fn warm_up() {
    prepare();
    run_on(ARABIC);
}

/// Prepares the models ordinary screenshots need. Returns at once when that is done, and waits
/// for the run in progress if there is one.
pub fn prepare() {
    PREPARED.call_once(|| run_on(COMMON));
}

/// Whether [`prepare`] has finished.
pub fn ready() -> bool {
    PREPARED.is_completed()
}

fn run_on((png, width, height): (&[u8], u32, u32)) {
    let start = std::time::Instant::now();
    match recognize(png, width, height) {
        Ok(_) => log::info!("text recognition warm-up took {:?}", start.elapsed()),
        Err(error) => log::warn!("text recognition warm-up: {error}"),
    }
}

/// Recognises the text in a PNG of `width`×`height` pixels.
pub fn recognize(png: &[u8], width: u32, height: u32) -> Result<Vec<OcrLine>, String> {
    #[cfg(target_os = "macos")]
    {
        macos::recognize(png, width, height)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (png, width, height);
        Err("Text recognition is not supported on this system yet.".into())
    }
}
