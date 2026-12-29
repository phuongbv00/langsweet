//! macOS: Apple's Vision framework (`VNRecognizeTextRequest`), accurate mode with automatic
//! language detection (macOS 13+). Latin scripts, CJK, Cyrillic, Thai… all on-device.

use std::sync::Once;

use objc2::AllocAnyThread;
use objc2::rc::{Retained, autoreleasepool};
use objc2_foundation::{NSArray, NSData, NSDictionary, NSRange};
use objc2_vision::{
    VNImageRequestHandler, VNRecognizeTextRequest, VNRequest, VNRequestTextRecognitionLevel,
};
use langsweet_core::screenshot::{OcrLine, Rect};

/// Vision has several models and prepares each one when a picture first needs it: about 15 s
/// apiece, again for each new build of the app (every update), then cached on disk. This
/// picture of Latin and CJK labels needs all four that ordinary screenshots use. Do not swap it
/// for a simpler one without checking on a build that never ran (the ignored test below): one
/// line of text needs only three, a picture without text fewer still.
const COMMON: (&[u8], u32, u32) = (include_bytes!("warm-up.png"), 1512, 472);
/// Arabic has a model of its own.
const ARABIC: (&[u8], u32, u32) = (include_bytes!("warm-up-arabic.png"), 640, 64);

static PREPARED: Once = Once::new();

pub fn prepare() {
    PREPARED.call_once(|| run_on(COMMON));
}

pub fn prepare_arabic() {
    run_on(ARABIC);
}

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

pub fn recognize(png: &[u8], width: u32, height: u32) -> Result<Vec<OcrLine>, String> {
    autoreleasepool(|_| {
        let data = NSData::with_bytes(png);
        let handler = VNImageRequestHandler::initWithData_options(VNImageRequestHandler::alloc(), &data, &NSDictionary::new());

        let request = VNRecognizeTextRequest::new();
        request.setRecognitionLevel(VNRequestTextRecognitionLevel::Accurate);
        request.setUsesLanguageCorrection(true);
        request.setAutomaticallyDetectsLanguage(true);

        let as_request: Retained<VNRequest> = Retained::into_super(Retained::into_super(request.clone()));
        handler.performRequests_error(&NSArray::from_retained_slice(&[as_request])).map_err(|e| e.localizedDescription().to_string())?;

        let (w, h) = (width as f32, height as f32);
        let mut lines = Vec::new();
        for observation in request.results().unwrap_or_default().iter() {
            let Some(candidate) = observation.topCandidates(1).firstObject() else { continue };
            let text = candidate.string().to_string();
            // SAFETY: plain property getters on a live observation.
            let (bounds, confidence) = unsafe { (observation.boundingBox(), candidate.confidence()) };
            // Vision: normalised, origin at the bottom-left → pixels, origin at the top-left.
            let rect = Rect::new(
                bounds.origin.x as f32 * w,
                (1.0 - bounds.origin.y as f32 - bounds.size.height as f32) * h,
                bounds.size.width as f32 * w,
                bounds.size.height as f32 * h,
            );
            // Each character's centre, so a leading icon read as a character can be cut off.
            let mut chars = Vec::with_capacity(text.chars().count());
            let mut offset = 0; // UTF-16
            for c in text.chars() {
                let len = c.len_utf16();
                // SAFETY: the range lies within the candidate's string.
                let centre = unsafe { candidate.boundingBoxForRange_error(NSRange::new(offset, len)) }
                    .ok()
                    .map(|b| unsafe { b.boundingBox() })
                    .filter(|b| b.size.width > 0.0)
                    .map(|b| (b.origin.x + b.size.width / 2.0) as f32 * w);
                // A space has no box: it sits where the previous character ends.
                chars.push(centre.or(chars.last().copied()).unwrap_or(rect.x));
                offset += len;
            }
            lines.push(OcrLine { text, rect, confidence, chars });
        }
        Ok(lines)
    })
}

#[cfg(test)]
mod tests {
    use langsweet_core::screenshot::clean::clean_lines;
    use langsweet_core::screenshot::color::separated;
    use langsweet_core::screenshot::layout::group_lines_with;

    /// Manual check on a real picture:
    /// `LANGSWEET_OCR_SAMPLE=/path/to.png cargo test -p langsweet ocr -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn recognizes_a_sample() {
        let path = std::env::var("LANGSWEET_OCR_SAMPLE").expect("set LANGSWEET_OCR_SAMPLE");
        let png = std::fs::read(path).unwrap();
        let image = image::load_from_memory(&png).unwrap();
        let start = std::time::Instant::now();
        super::prepare();
        println!("warm-up in {:?}", start.elapsed());
        let start = std::time::Instant::now();
        let lines = super::recognize(&png, image.width(), image.height()).unwrap();
        println!("{} lines in {:?}", lines.len(), start.elapsed());
        let rgba = image.to_rgba8();
        let pixels = langsweet_core::screenshot::color::Pixels { width: rgba.width(), height: rgba.height(), rgba: rgba.as_raw() };
        let lines = clean_lines(lines, &pixels);
        for block in group_lines_with(lines, |a, b| separated(&pixels, a, b)) {
            let colors = langsweet_core::screenshot::color::block_colors(&pixels, &block.rect, 3.0);
            println!("{:?} {:.0}px ink {:.3}  {}", block.rect, block.line_height, colors.ink, block.text);
        }
    }
}
