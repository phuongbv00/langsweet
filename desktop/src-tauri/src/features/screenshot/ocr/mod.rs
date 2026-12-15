//! On-device text recognition: lines of text with their boxes, nothing leaves the machine.

#[cfg(target_os = "macos")]
mod macos;

use qtranslate_core::screenshot::OcrLine;

/// Runs recognition once on a tiny picture so the first real screenshot is fast.
pub fn warm_up() {
    let image = image::RgbaImage::from_fn(64, 32, |x, _| if x % 8 < 4 { image::Rgba([0, 0, 0, 255]) } else { image::Rgba([255; 4]) });
    let mut png = std::io::Cursor::new(Vec::new());
    if image.write_to(&mut png, image::ImageFormat::Png).is_ok() {
        let _ = recognize(png.get_ref(), 64, 32);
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
