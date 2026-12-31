//! The same words, heard twice: played by the computer, and again by the microphone.

use std::collections::HashMap;

/// How much of what the microphone heard must also have been played, in text and in time.
const SAME: f32 = 0.6;

/// Whether the microphone `heard` what the computer `played`, each with its time (ms). Compared
/// by pairs of characters, since the two are not recognized exactly alike.
pub fn is_echo((heard, heard_at): (&str, (u64, u64)), (played, played_at): (&str, (u64, u64))) -> bool {
    let together = heard_at.1.min(played_at.1).saturating_sub(heard_at.0.max(played_at.0));
    if (together as f32) < SAME * (heard_at.1 - heard_at.0).max(1) as f32 {
        return false;
    }
    let (heard, mut played) = (pairs(heard), pairs(played));
    let total: usize = heard.values().sum();
    let same: usize = heard.iter().map(|(pair, &count)| count.min(played.remove(pair).unwrap_or(0))).sum();
    total > 0 && same as f32 >= SAME * total as f32
}

fn pairs(text: &str) -> HashMap<(char, char), usize> {
    let letters: Vec<char> = text.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect();
    let mut pairs = HashMap::new();
    for pair in letters.windows(2) {
        *pairs.entry((pair[0], pair[1])).or_default() += 1;
    }
    pairs
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_same_words_at_the_same_time() {
        let played = ("この機能の設計について、もう少し詳しく説明してもらえますか?", (1000, 6000));
        assert!(is_echo(("この機能の設定について、もう少し詳しく説明してもらえますか。", (1100, 6100)), played));
        // A part of it, cut differently.
        assert!(is_echo(("もう少し詳しく説明して", (3000, 5200)), played));
        // The user repeats it afterwards, or speaks at the same time.
        assert!(!is_echo(("この機能の設計について", (6500, 8000)), played));
        assert!(!is_echo(("Vâng, em sẽ giải thích thêm.", (4000, 5500)), played));
        assert!(!is_echo(("", (1000, 2000)), played));
    }
}
