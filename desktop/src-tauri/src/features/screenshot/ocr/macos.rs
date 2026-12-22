//! macOS: Apple's Vision framework (`VNRecognizeTextRequest`), accurate mode with automatic
//! language detection (macOS 13+). Latin scripts, CJK, Cyrillic, Thai… all on-device.

use objc2::AllocAnyThread;
use objc2::rc::{Retained, autoreleasepool};
use objc2_foundation::{NSArray, NSData, NSDictionary, NSRange};
use objc2_vision::{
    VNImageRequestHandler, VNRecognizeTextRequest, VNRequest, VNRequestTextRecognitionLevel,
};
use langsweet_core::screenshot::{OcrLine, Rect};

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
        crate::features::screenshot::ocr::prepare();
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
