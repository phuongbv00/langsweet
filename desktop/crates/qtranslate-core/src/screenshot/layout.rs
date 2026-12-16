//! Groups OCR lines into paragraphs.
//!
//! Translating line by line loses the sentence and leaves no room for a translation that is
//! longer or shorter than the original, so lines stacked like a paragraph (similar height,
//! small vertical gap, horizontally aligned) become one [`Block`] whose text reflows in the
//! union of their boxes.

use super::{Block, OcrLine, Rect, is_cjk};

/// Two lines of one paragraph differ in height by at most this factor.
const MAX_HEIGHT_RATIO: f32 = 1.35;
/// The gap between two lines of one paragraph is at most this many line heights.
const MAX_GAP: f32 = 0.9;
/// Up to this gap (in line heights) lines stack like a paragraph whatever their length...
const TIGHT_GAP: f32 = 0.45;
/// ...beyond it, only after a line this wide (in line heights), one that wrapped: a short
/// line followed by a looser one is a UI label above its value.
const WRAPPED_WIDTH: f32 = 6.0;

pub fn group_lines(lines: Vec<OcrLine>) -> Vec<Block> {
    group_lines_with(lines, |_, _| false)
}

/// As [`group_lines`], but two lines with `separated(upper, lower)` (a border or a divider
/// drawn between them) never join.
pub fn group_lines_with(mut lines: Vec<OcrLine>, separated: impl Fn(&Rect, &Rect) -> bool) -> Vec<Block> {
    lines.retain(|l| !l.text.trim().is_empty() && l.rect.width > 0.0 && l.rect.height > 0.0);
    lines.sort_by(|a, b| a.rect.y.total_cmp(&b.rect.y).then(a.rect.x.total_cmp(&b.rect.x)));

    let mut blocks: Vec<Draft> = Vec::new();
    for line in lines {
        let best = blocks
            .iter()
            .enumerate()
            .filter_map(|(i, block)| block.gap_to(&line.rect).filter(|_| !separated(block.last(), &line.rect)).map(|gap| (i, gap)))
            .min_by(|a, b| a.1.total_cmp(&b.1));
        match best {
            Some((i, _)) => blocks[i].push(line),
            None => blocks.push(Draft::new(line)),
        }
    }
    blocks.into_iter().map(Draft::finish).collect()
}

struct Draft {
    text: String,
    rect: Rect,
    lines: Vec<Rect>,
}

impl Draft {
    fn new(line: OcrLine) -> Self {
        Self { text: line.text.trim().to_string(), rect: line.rect, lines: vec![line.rect] }
    }

    fn last(&self) -> &Rect {
        self.lines.last().expect("a draft has at least one line")
    }

    /// The vertical gap if `next` continues this paragraph, `None` if it does not.
    fn gap_to(&self, next: &Rect) -> Option<f32> {
        let last = self.last();
        let ratio = next.height.max(last.height) / next.height.min(last.height);
        if ratio > MAX_HEIGHT_RATIO {
            return None;
        }
        let height = (next.height + last.height) / 2.0;
        let gap = next.y - last.bottom();
        if gap < -0.4 * height || gap > MAX_GAP * height {
            return None;
        }
        if gap > TIGHT_GAP * height && last.width < WRAPPED_WIDTH * height {
            return None;
        }
        let overlap = next.horizontal_overlap(last);
        if overlap <= 0.0 {
            return None;
        }
        // Left-aligned (ordinary paragraph) or mostly overlapping (centred text).
        let left_aligned = (next.x - last.x).abs() < 1.5 * height;
        let mostly_overlapping = overlap > 0.6 * next.width.min(last.width);
        (left_aligned || mostly_overlapping).then_some(gap)
    }

    fn push(&mut self, line: OcrLine) {
        let next = line.text.trim();
        let ends_cjk = self.text.chars().last().is_some_and(is_cjk);
        let starts_cjk = next.chars().next().is_some_and(is_cjk);
        let hyphenated = self.text.ends_with('-') && next.chars().next().is_some_and(char::is_lowercase);
        if hyphenated {
            self.text.pop();
        } else if !(ends_cjk || starts_cjk) {
            self.text.push(' ');
        }
        self.text.push_str(next);
        self.rect = self.rect.union(&line.rect);
        self.lines.push(line.rect);
    }

    fn finish(self) -> Block {
        let line_height = self.lines.iter().map(|r| r.height).sum::<f32>() / self.lines.len() as f32;
        Block { text: self.text, rect: self.rect, lines: self.lines, line_height }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(text: &str, x: f32, y: f32, width: f32, height: f32) -> OcrLine {
        OcrLine { text: text.into(), rect: Rect::new(x, y, width, height), confidence: 1.0, chars: Vec::new() }
    }

    #[test]
    fn stacks_paragraph_lines() {
        let blocks = group_lines(vec![
            line("The quick brown fox", 10.0, 10.0, 200.0, 20.0),
            line("jumps over the dog.", 10.0, 34.0, 180.0, 20.0),
        ]);
        assert_eq!(blocks.len(), 1);
        assert_eq!(blocks[0].text, "The quick brown fox jumps over the dog.");
        assert_eq!(blocks[0].rect, Rect::new(10.0, 10.0, 200.0, 44.0));
        assert_eq!(blocks[0].line_height, 20.0);
    }

    #[test]
    fn separates_title_columns_and_distant_lines() {
        let blocks = group_lines(vec![
            line("Settings", 10.0, 0.0, 120.0, 40.0),         // big title
            line("Account", 10.0, 44.0, 80.0, 18.0),          // smaller: new block
            line("Sign out", 400.0, 44.0, 80.0, 18.0),        // same row, far right
            line("Privacy", 10.0, 120.0, 80.0, 18.0),         // too far below
        ]);
        let texts: Vec<_> = blocks.iter().map(|b| b.text.as_str()).collect();
        assert_eq!(texts, ["Settings", "Account", "Sign out", "Privacy"]);
    }

    #[test]
    fn joins_cjk_without_spaces_and_mends_hyphens() {
        let blocks = group_lines(vec![
            line("今日はとても良い", 0.0, 0.0, 160.0, 20.0),
            line("天気ですね。", 0.0, 24.0, 120.0, 20.0),
            line("An extra-", 300.0, 0.0, 90.0, 20.0),
            line("ordinary day", 300.0, 24.0, 120.0, 20.0),
        ]);
        let texts: Vec<_> = blocks.iter().map(|b| b.text.as_str()).collect();
        assert_eq!(texts, ["今日はとても良い天気ですね。", "An extraordinary day"]);
    }

    #[test]
    fn centred_lines_group() {
        let blocks = group_lines(vec![
            line("Welcome back", 100.0, 0.0, 200.0, 24.0),
            line("to qTranslate", 120.0 + 40.0, 28.0, 120.0, 24.0),
        ]);
        assert_eq!(blocks.len(), 1);
    }

    #[test]
    fn keeps_a_label_apart_from_the_value_below() {
        let blocks = group_lines(vec![
            line("Fields", 0.0, 0.0, 110.0, 31.0),
            line("優先度*", 0.0, 57.0, 150.0, 34.0), // gap 0.8h after a short line
            line("A long paragraph line that wrapped at the edge", 0.0, 200.0, 600.0, 30.0),
            line("and its loosely spaced next line", 0.0, 255.0, 400.0, 30.0), // gap 0.83h
        ]);
        let texts: Vec<_> = blocks.iter().map(|b| b.text.as_str()).collect();
        assert_eq!(texts, ["Fields", "優先度*", "A long paragraph line that wrapped at the edge and its loosely spaced next line"]);
    }

    #[test]
    fn a_border_between_lines_keeps_them_apart() {
        let lines = vec![line("Demo", 0.0, 0.0, 300.0, 20.0), line("yyyy/mm/dd", 0.0, 24.0, 300.0, 20.0)];
        assert_eq!(group_lines(lines.clone()).len(), 1);
        assert_eq!(group_lines_with(lines, |_, _| true).len(), 2);
    }

    #[test]
    fn ignores_empty_lines() {
        assert!(group_lines(vec![line("  ", 0.0, 0.0, 10.0, 10.0)]).is_empty());
    }
}
