//! macOS: Apple's Vision framework (`VNRecognizeTextRequest`), accurate mode with automatic
//! language detection (macOS 13+). Latin scripts, CJK, Cyrillic, Thai… all on-device.

use objc2::AllocAnyThread;
use objc2::rc::{Retained, autoreleasepool};
use objc2_foundation::{NSArray, NSData, NSDictionary};
use objc2_vision::{
    VNImageRequestHandler, VNRecognizeTextRequest, VNRequest, VNRequestTextRecognitionLevel,
};
use qtranslate_core::screenshot::{OcrLine, Rect};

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
            lines.push(OcrLine { text, rect, confidence });
        }
        Ok(lines)
    })
}

#[cfg(test)]
mod tests {
    use qtranslate_core::screenshot::layout::group_lines;

    /// Manual check on a real picture:
    /// `QTRANSLATE_OCR_SAMPLE=/path/to.png cargo test -p qtranslate ocr -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn recognizes_a_sample() {
        let path = std::env::var("QTRANSLATE_OCR_SAMPLE").expect("set QTRANSLATE_OCR_SAMPLE");
        let png = std::fs::read(path).unwrap();
        let image = image::load_from_memory(&png).unwrap();
        let start = std::time::Instant::now();
        let lines = super::recognize(&png, image.width(), image.height()).unwrap();
        println!("{} lines in {:?}", lines.len(), start.elapsed());
        let rgba = image.to_rgba8();
        let pixels = qtranslate_core::screenshot::color::Pixels { width: rgba.width(), height: rgba.height(), rgba: rgba.as_raw() };
        for block in group_lines(lines) {
            let colors = qtranslate_core::screenshot::color::block_colors(&pixels, &block.rect, 3.0);
            println!("{:?} {:.0}px ink {:.3}  {}", block.rect, block.line_height, colors.ink, block.text);
        }
    }
}
