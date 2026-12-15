//! The request format for many short texts in one call: one `[n] text` line per segment,
//! answered the same way. Much cheaper than JSON, and it streams: each segment can be shown
//! as soon as its line arrives.

use std::collections::BTreeMap;
use std::ops::Range;

/// `["Sign in", "Forgot password?"]` → "[1] Sign in\n[2] Forgot password?" (1-based).
pub fn numbered(texts: &[&str]) -> String {
    texts
        .iter()
        .enumerate()
        .map(|(i, text)| format!("[{}] {}", i + 1, text.split_whitespace().collect::<Vec<_>>().join(" ")))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Splits segments (in screen order) into at most `max_chunks` runs of neighbours, each of
/// about `chunk_chars` characters or more, to send as parallel requests: the answer's
/// length, not the request's, sets the wait, so a few smaller answers arrive much sooner.
/// Short screens stay one request.
pub fn chunks(texts: &[&str], chunk_chars: usize, max_chunks: usize) -> Vec<Range<usize>> {
    let total: usize = texts.iter().map(|t| t.chars().count()).sum();
    let count = total.div_ceil(chunk_chars.max(1)).clamp(1, max_chunks.max(1)).min(texts.len().max(1));
    if texts.is_empty() {
        return Vec::new();
    }
    let share = total.div_ceil(count);
    let mut ranges = Vec::with_capacity(count);
    let (mut start, mut size) = (0, 0);
    for (i, text) in texts.iter().enumerate() {
        size += text.chars().count();
        let left = texts.len() - i - 1;
        let chunks_left = count - ranges.len() - 1;
        // Close the run once it has its share, keeping one segment for each run still to come.
        if chunks_left > 0 && (size >= share || left == chunks_left) {
            ranges.push(start..i + 1);
            (start, size) = (i + 1, 0);
        }
    }
    ranges.push(start..texts.len());
    ranges
}

/// Parses a (possibly still streaming) answer into 0-based segment index → text.
///
/// Lines that do not start with a marker continue the previous segment. A trailing marker
/// still being written (`"[1"`) is ignored until it is complete.
pub fn parse(answer: &str) -> BTreeMap<usize, String> {
    let mut segments: BTreeMap<usize, String> = BTreeMap::new();
    let mut current: Option<usize> = None;
    for line in answer.lines() {
        let trimmed = line.trim();
        if let Some((index, rest)) = marker(trimmed) {
            current = Some(index);
            segments.insert(index, rest.trim().to_string());
        } else if let Some(index) = current {
            if trimmed.is_empty() || is_partial_marker(trimmed) {
                continue;
            }
            let text = segments.entry(index).or_default();
            if !text.is_empty() {
                text.push(' ');
            }
            text.push_str(trimmed);
        }
    }
    segments
}

/// "[12] text" → (11, "text").
fn marker(line: &str) -> Option<(usize, &str)> {
    let rest = line.strip_prefix('[')?;
    let end = rest.find(']')?;
    let number: usize = rest[..end].trim().parse().ok()?;
    number.checked_sub(1).map(|index| (index, &rest[end + 1..]))
}

fn is_partial_marker(line: &str) -> bool {
    line.strip_prefix('[').is_some_and(|rest| rest.chars().all(|c| c.is_ascii_digit()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_screens_stay_one_chunk() {
        assert_eq!(chunks(&["Sign in", "Cancel"], 500, 4), vec![0..2]);
        assert!(chunks(&[], 500, 4).is_empty());
    }

    #[test]
    fn long_screens_split_into_balanced_runs() {
        let texts = vec!["x".repeat(100); 20]; // 2000 chars
        let refs: Vec<&str> = texts.iter().map(String::as_str).collect();
        assert_eq!(chunks(&refs, 500, 4), vec![0..5, 5..10, 10..15, 15..20]);
        // Capped at max_chunks.
        assert_eq!(chunks(&refs, 100, 3).len(), 3);
    }

    #[test]
    fn every_segment_lands_in_exactly_one_chunk() {
        let texts = ["a very long paragraph of text that goes on and on", "b", "c", "d", "e"];
        let ranges = chunks(&texts, 10, 4);
        assert_eq!(ranges.len(), 4);
        assert_eq!(ranges.first().unwrap().start, 0);
        assert_eq!(ranges.last().unwrap().end, texts.len());
        assert!(ranges.windows(2).all(|w| w[0].end == w[1].start && !w[0].is_empty()));
        assert!(!ranges.last().unwrap().is_empty());
    }

    #[test]
    fn numbers_segments_on_single_lines() {
        assert_eq!(numbered(&["Sign in", "Forgot\npassword?"]), "[1] Sign in\n[2] Forgot password?");
    }

    #[test]
    fn parses_complete_answer() {
        let parsed = parse("[1] Đăng nhập\n[2] Quên mật khẩu?\n");
        assert_eq!(parsed[&0], "Đăng nhập");
        assert_eq!(parsed[&1], "Quên mật khẩu?");
    }

    #[test]
    fn parses_while_streaming() {
        let parsed = parse("[1] Đăng nhập\n[2] Quên mật");
        assert_eq!(parsed[&1], "Quên mật");
        let parsed = parse("[1] Đăng nhập\n[");
        assert_eq!(parsed.len(), 1);
        let parsed = parse("[1] Đăng nhập\n[2");
        assert_eq!(parsed[&0], "Đăng nhập");
    }

    #[test]
    fn continuation_lines_and_noise() {
        let parsed = parse("Here you go:\n[1] Dòng một\ntiếp tục\n\n[ 2 ] Hai\n[0] bad");
        assert_eq!(parsed[&0], "Dòng một tiếp tục");
        // "[0]" is no marker (numbers start at 1), so it continues segment 2.
        assert_eq!(parsed[&1], "Hai [0] bad");
        assert_eq!(parsed.len(), 2);
    }
}
