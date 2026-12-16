//! Drops OCR noise before layout: icons read as characters ("白開始日" for a calendar icon
//! and "開始日", "•D Fields"), fragments cut by the edge of the picked region, and lines of
//! stray symbols or lone letters (chevrons read as "v" or "く"). Left in, they reach the
//! model as text and get painted over the icons they came from.

use super::color::{Pixels, ink_columns};
use super::{OcrLine, is_cjk, is_ideograph};

/// A gap of at least this many line heights separates a leading icon from its label
/// (between CJK characters the gap is about 0.1–0.2).
const ICON_GAP: f32 = 0.22;
/// An icon is at most about square.
const ICON_WIDTH: f32 = 1.3;

pub fn clean_lines(lines: Vec<OcrLine>, pixels: &Pixels) -> Vec<OcrLine> {
    lines.into_iter().filter_map(|line| clean_line(line, pixels)).collect()
}

fn clean_line(mut line: OcrLine, pixels: &Pixels) -> Option<OcrLine> {
    line.text = line.text.trim().to_string();
    if let Some((count, text_x)) = leading_icon(&line, pixels) {
        line.text = line.text.chars().skip(count).collect::<String>().trim_start().to_string();
        let skipped = line.chars.len() - line.text.chars().count();
        line.chars.drain(..skipped);
        line.rect.width = line.rect.right() - text_x;
        line.rect.x = text_x;
    }
    (!is_noise(&line, pixels.width as f32)).then_some(line)
}

/// `(characters to drop, x where the text starts)` when the line begins with an icon: a
/// narrow patch of ink, then a clear gap, read as one or two icon-like characters.
fn leading_icon(line: &OcrLine, pixels: &Pixels) -> Option<(usize, f32)> {
    if line.chars.len() != line.text.chars().count() {
        return None;
    }
    let height = line.rect.height;
    let columns = ink_columns(pixels, &line.rect);
    let start = columns.iter().position(|&ink| ink)?;
    let min_gap = (ICON_GAP * height).max(3.0) as usize;
    let (mut end, mut gap) = (start, 0);
    let mut found = false;
    for (i, &ink) in columns.iter().enumerate().skip(start) {
        if ink {
            (end, gap) = (i, 0);
        } else {
            gap += 1;
            if gap >= min_gap {
                found = true;
                break;
            }
        }
    }
    let next = (end + 1..columns.len()).find(|&i| columns[i])?;
    if !found || (end - start + 1) as f32 > ICON_WIDTH * height {
        return None;
    }

    let origin = line.rect.x.floor();
    let split = origin + (end + next) as f32 / 2.0;
    let count = line.chars.iter().take_while(|&&x| x < split).count();
    let prefix: String = line.text.chars().take(count).collect();
    let rest: String = line.text.chars().skip(count).collect();
    icon_like(prefix.trim(), rest.trim()).then_some((count, origin + next as f32))
}

/// "•", "&8", "•D", "J，", "【" (a symbol in it), a lone CJK character before CJK text
/// ("白" + "開始日"), or Latin letters glued to CJK text ("Je" + "担当者"). A plain word
/// such as "PB" or "A" before Latin text stays.
fn icon_like(prefix: &str, rest: &str) -> bool {
    let chars: Vec<char> = prefix.chars().filter(|c| !c.is_whitespace()).collect();
    if chars.is_empty() || chars.len() > 2 || rest.is_empty() {
        return false;
    }
    let has_symbol = chars.iter().any(|c| !c.is_alphanumeric());
    let rest_cjk = rest.chars().next().is_some_and(is_cjk);
    let lone_cjk = chars.len() == 1 && is_cjk(chars[0]) && rest_cjk;
    let latin_before_cjk = chars.iter().all(char::is_ascii_alphabetic) && rest_cjk;
    has_symbol || lone_cjk || latin_before_cjk
}

fn is_noise(line: &OcrLine, image_width: f32) -> bool {
    let chars: Vec<char> = line.text.chars().filter(|c| !c.is_whitespace()).collect();
    if !chars.iter().any(|c| c.is_alphanumeric()) {
        return true; // "•", "←→", ")"
    }
    let at_edge = line.rect.x <= 1.0 || line.rect.right() >= image_width - 1.0;
    if at_edge && chars.len() <= 3 {
        return true; // the end of a word cut off by the region's edge
    }
    match chars.len() {
        // A lone ideograph can be a word ("高"); a lone letter or kana is an icon.
        1 => !(chars[0].is_ascii_digit() || (is_ideograph(chars[0]) && line.confidence >= 0.5)),
        // Two CJK characters are often a word ("領域"); two stray Latin letters are not.
        2 => line.confidence < 0.5 && !chars.iter().all(|&c| is_cjk(c)),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::screenshot::Rect;

    /// White image, `h` rows, with black ink in the given column ranges.
    fn image(width: u32, h: u32, ink: &[(u32, u32)]) -> Vec<u8> {
        let mut rgba = vec![255u8; (width * h * 4) as usize];
        for y in 2..h - 2 {
            for &(x0, x1) in ink {
                for x in x0..x1 {
                    let i = ((y * width + x) * 4) as usize;
                    rgba[i..i + 3].copy_from_slice(&[0, 0, 0]);
                }
            }
        }
        rgba
    }

    fn line(text: &str, rect: Rect, chars: Vec<f32>, confidence: f32) -> OcrLine {
        OcrLine { text: text.into(), rect, confidence, chars }
    }

    #[test]
    fn trims_an_icon_read_as_a_character() {
        // Icon at 10..38, gap of 11, then three characters of about 26 px with 4 px gaps.
        let rgba = image(200, 40, &[(10, 38), (49, 73), (77, 103), (107, 125)]);
        let pixels = Pixels { width: 200, height: 40, rgba: &rgba };
        let raw = line("白開始日", Rect::new(8.0, 3.0, 120.0, 33.0), vec![27.0, 61.0, 90.0, 116.0], 0.3);
        let cleaned = clean_lines(vec![raw], &pixels);
        assert_eq!(cleaned[0].text, "開始日");
        assert_eq!(cleaned[0].rect.x, 49.0);
        assert_eq!(cleaned[0].rect.right(), 128.0);
        assert_eq!(cleaned[0].chars, vec![61.0, 90.0, 116.0]);

        // The same icon read as Latin letters.
        let raw = line("Je開始日", Rect::new(8.0, 3.0, 120.0, 33.0), vec![20.0, 30.0, 61.0, 90.0, 116.0], 0.3);
        assert_eq!(clean_lines(vec![raw], &pixels)[0].text, "開始日");
    }

    #[test]
    fn keeps_a_real_first_word() {
        // "PB Phuong": a 2-letter word and a wide space, still a word.
        let rgba = image(300, 34, &[(10, 39), (58, 160)]);
        let pixels = Pixels { width: 300, height: 34, rgba: &rgba };
        let raw = line("PB Phuong", Rect::new(8.0, 3.0, 160.0, 26.0), vec![24.0, 24.0, 48.0, 109.0, 109.0, 109.0, 109.0, 109.0, 109.0], 1.0);
        assert_eq!(clean_lines(vec![raw], &pixels)[0].text, "PB Phuong");
        // A CJK line with tight gaps keeps its first character.
        let rgba = image(200, 40, &[(10, 36), (40, 66), (70, 96)]);
        let pixels = Pixels { width: 200, height: 40, rgba: &rgba };
        let raw = line("開始日", Rect::new(8.0, 3.0, 90.0, 33.0), vec![23.0, 53.0, 83.0], 1.0);
        assert_eq!(clean_lines(vec![raw], &pixels)[0].text, "開始日");
    }

    #[test]
    fn drops_symbols_lone_letters_and_cut_off_fragments() {
        let rgba = image(400, 40, &[]);
        let pixels = Pixels { width: 400, height: 40, rgba: &rgba };
        let at = |x: f32| Rect::new(x, 3.0, 30.0, 30.0);
        let lines = vec![
            line("•", at(100.0), vec![], 1.0),
            line("v", at(100.0), vec![], 1.0),
            line("く", at(100.0), vec![], 1.0),
            line("日", at(100.0), vec![], 0.3),
            line("ir", at(0.0), vec![], 1.0), // cut by the left edge
            line("lO", at(100.0), vec![], 0.3),
            line("領域", at(100.0), vec![], 0.3),
            line("高", at(100.0), vec![], 1.0),
            line("15", at(100.0), vec![], 1.0),
            line("OK", at(100.0), vec![], 1.0),
        ];
        let kept: Vec<String> = clean_lines(lines, &pixels).into_iter().map(|l| l.text).collect();
        assert_eq!(kept, ["領域", "高", "15", "OK"]);
    }
}
