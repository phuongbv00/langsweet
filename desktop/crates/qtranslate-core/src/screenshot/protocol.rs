//! The request format for many short texts in one call: one `[n] text` line per segment,
//! answered the same way. Much cheaper than JSON, and it streams: each segment can be shown
//! as soon as its line arrives.

use std::collections::BTreeMap;

/// `["Sign in", "Forgot password?"]` → "[1] Sign in\n[2] Forgot password?" (1-based).
pub fn numbered(texts: &[&str]) -> String {
    texts
        .iter()
        .enumerate()
        .map(|(i, text)| format!("[{}] {}", i + 1, text.split_whitespace().collect::<Vec<_>>().join(" ")))
        .collect::<Vec<_>>()
        .join("\n")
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
