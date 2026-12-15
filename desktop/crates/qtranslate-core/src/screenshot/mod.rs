//! Screenshot translation, independent of the OS: text found by on-device OCR is grouped
//! into paragraphs, sent to the model as numbered segments (text only, no image), and the
//! translations are painted back over the original picture by the UI.
//!
//! - [`layout`]: OCR lines → paragraph [`Block`]s.
//! - [`color`]: background / text colour of a block, sampled from the pixels.
//! - [`protocol`]: the `[n] text` request format and its streaming parser.
//! - [`cache`]: translations already seen, so repeated text costs no tokens.

pub mod cache;
pub mod color;
pub mod layout;
pub mod protocol;

use serde::Serialize;

use crate::translate::{Language, detect_with_confidence};

/// A rectangle in image pixels, origin at the top-left.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl Rect {
    pub fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self { x, y, width, height }
    }

    pub fn right(&self) -> f32 {
        self.x + self.width
    }

    pub fn bottom(&self) -> f32 {
        self.y + self.height
    }

    pub fn union(&self, other: &Rect) -> Rect {
        let (x, y) = (self.x.min(other.x), self.y.min(other.y));
        Rect::new(x, y, self.right().max(other.right()) - x, self.bottom().max(other.bottom()) - y)
    }

    /// Width of the overlap of the two horizontal ranges (negative when apart).
    pub fn horizontal_overlap(&self, other: &Rect) -> f32 {
        self.right().min(other.right()) - self.x.max(other.x)
    }
}

/// One line of text as the OCR engine reported it.
#[derive(Debug, Clone, PartialEq)]
pub struct OcrLine {
    pub text: String,
    pub rect: Rect,
    pub confidence: f32,
}

/// A paragraph: lines that belong together and are translated as one segment.
#[derive(Debug, Clone, PartialEq)]
pub struct Block {
    /// The lines joined into one string (no line breaks).
    pub text: String,
    pub rect: Rect,
    pub lines: Vec<Rect>,
    /// Average height of its lines, in pixels.
    pub line_height: f32,
}

/// Whether a block is worth sending to the model. Numbers, symbols, URLs and text already
/// in the target language are kept as they are, which saves tokens.
pub fn should_translate(text: &str, target: Option<&Language>) -> bool {
    let text = text.trim();
    let letters = text.chars().filter(|c| c.is_alphabetic()).count();
    let has_cjk = text.chars().any(is_cjk);
    if letters == 0 || (letters < 2 && !has_cjk) {
        return false;
    }
    let no_space = !text.contains(char::is_whitespace);
    if no_space && (text.contains("://") || text.starts_with("www.") || (text.contains('@') && text.contains('.'))) {
        return false;
    }
    // Only long enough text is detected reliably; short UI labels are left to the model.
    if let Some(target) = target
        && text.chars().count() >= 20
        && detect_with_confidence(text, 0.5).as_ref() == Some(target)
    {
        return false;
    }
    true
}

/// Chinese, Japanese or Korean characters: written without spaces between words.
pub fn is_cjk(c: char) -> bool {
    matches!(c as u32,
        0x3040..=0x30FF   // Hiragana, Katakana
        | 0x3400..=0x4DBF // CJK Extension A
        | 0x4E00..=0x9FFF // CJK Unified Ideographs
        | 0xAC00..=0xD7AF // Hangul syllables
        | 0xF900..=0xFAFF // CJK Compatibility Ideographs
        | 0xFF00..=0xFFEF // Fullwidth forms
        | 0x3000..=0x303F // CJK punctuation
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skips_what_needs_no_translation() {
        assert!(!should_translate("12:45", None));
        assert!(!should_translate("$1,299.00", None));
        assert!(!should_translate("https://example.com/a", None));
        assert!(!should_translate("someone@example.com", None));
        assert!(!should_translate("A", None));
        assert!(should_translate("OK", None));
        assert!(should_translate("閉", None));
        assert!(should_translate("Sign in to continue", None));
    }

    #[test]
    fn skips_text_already_in_the_target_language() {
        let vi = Language::vietnamese();
        assert!(!should_translate("Hôm nay trời đẹp quá, chúng ta đi dạo công viên nhé.", Some(&vi)));
        assert!(should_translate("The meeting has been moved to next Tuesday afternoon.", Some(&vi)));
    }

    #[test]
    fn rect_helpers() {
        let a = Rect::new(0.0, 0.0, 10.0, 10.0);
        let b = Rect::new(5.0, 20.0, 10.0, 5.0);
        assert_eq!(a.union(&b), Rect::new(0.0, 0.0, 15.0, 25.0));
        assert_eq!(a.horizontal_overlap(&b), 5.0);
    }
}
