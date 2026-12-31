//! What is measured.

use std::time::Duration;

use langsweet_core::live::Line;
use langsweet_core::llm::{ChatProvider, ChatRequest, complete};
use langsweet_core::translate::Language;

use crate::case::Case;

/// Wrong, missing and extra characters, per character of the true text (0 = perfect).
/// Punctuation, spaces and case do not count.
pub fn character_errors(truth: &str, heard: &str) -> f64 {
    let letters = |text: &str| -> Vec<char> { text.chars().flat_map(char::to_lowercase).filter(|c| c.is_alphanumeric()).collect() };
    let (truth, heard) = (letters(truth), letters(heard));
    let mut row: Vec<usize> = (0..=heard.len()).collect();
    for (i, a) in truth.iter().enumerate() {
        let mut diagonal = std::mem::replace(&mut row[0], i + 1);
        for (j, b) in heard.iter().enumerate() {
            let cost = (diagonal + usize::from(a != b)).min(row[j] + 1).min(row[j + 1] + 1);
            diagonal = std::mem::replace(&mut row[j + 1], cost);
        }
    }
    row[heard.len()] as f64 / truth.len().max(1) as f64
}

pub fn has_term(text: &str, forms: &str) -> bool {
    let text = text.to_lowercase();
    forms.split('|').any(|form| text.contains(&form.to_lowercase()))
}

/// The recognized line in which `end_ms` falls: the last one that starts before it.
pub fn line_at(lines: &[Line], end_ms: u64) -> Option<usize> {
    lines.iter().rposition(|line| !line.source.is_empty() && line.start_ms + 200 < end_ms)
}

/// Terms found and terms expected. Lines can be cut elsewhere than in the case, so the
/// neighbours count too.
pub fn terms(case: &Case, lines: &[Line]) -> (usize, usize) {
    let (mut found, mut expected) = (0, 0);
    for said in &case.lines {
        let near = line_at(lines, said.end_ms).map(|i| &lines[i.saturating_sub(1)..(i + 2).min(lines.len())]).unwrap_or_default();
        let text = near.iter().filter_map(|l| l.translation.as_deref()).collect::<Vec<_>>().join(" ");
        expected += said.terms.len();
        found += said.terms.iter().filter(|term| has_term(&text, term)).count();
    }
    (found, expected)
}

pub fn percentile(values: &mut [Duration], percent: usize) -> Option<Duration> {
    values.sort_unstable();
    values.get((values.len().max(1) - 1) * percent / 100).copied()
}

/// 0–100, by a model that sees the whole talk, what it should read like, and the result.
pub async fn judge(judge: &dyn ChatProvider, case: &Case, lines: &[Line]) -> Result<f64, String> {
    let language = Language::with_id(&case.target).map(|l| l.prompt_name).unwrap_or_default();
    let system = format!(
        "You grade a live interpreter. You get what was said, a reference translation into {language}, and the interpreter's lines, which may be cut in other places. \
Grade how well someone who reads only the interpreter's lines understands the talk: meaning, who does what, names, numbers and terms first, natural wording second. \
Other wording than the reference is fine. 100: nothing lost or wrong. 70: some details wrong. 40: the main points are hard to follow. 0: useless. \
Answer with the number only."
    );
    let said: Vec<_> = case.lines.iter().map(|l| l.text.as_str()).collect();
    let reference: Vec<_> = case.lines.iter().map(|l| l.translation.as_str()).collect();
    let result: Vec<_> = lines.iter().filter_map(|l| l.translation.as_deref()).collect();
    let user = format!("Said:\n{}\n\nReference:\n{}\n\nInterpreter:\n{}", said.join("\n"), reference.join("\n"), result.join("\n"));
    let answer = complete(judge, ChatRequest::single(system, user)).await.map_err(|e| e.to_string())?;
    let number: String = answer.chars().skip_while(|c| !c.is_ascii_digit()).take_while(|c| c.is_ascii_digit() || *c == '.').collect();
    number.parse().ok().filter(|n| (0.0..=100.0).contains(n)).ok_or_else(|| format!("the judge answered \"{answer}\""))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_character_errors() {
        assert_eq!(character_errors("Hello, world!", "hello world"), 0.0);
        assert_eq!(character_errors("仕様書は", "使用書は。"), 0.5);
        assert_eq!(character_errors("abcd", ""), 1.0);
        assert_eq!(character_errors("ab", "abxy"), 1.0);
    }

    #[test]
    fn terms_have_several_forms() {
        assert!(has_term("Trước Thứ Ba tuần sau", "thứ ba|thứ 3"));
        assert!(!has_term("thứ tư", "thứ ba|thứ 3"));
    }

    #[test]
    fn finds_the_line_of_a_moment() {
        let line = |start_ms| Line { start_ms, source: "x".into(), ..Line::default() };
        let lines = [line(0), line(3000), Line { source: String::new(), ..line(4000) }];
        assert_eq!(line_at(&lines, 2500), Some(0));
        assert_eq!(line_at(&lines, 6000), Some(1));
        assert_eq!(line_at(&[], 6000), None);
    }

    #[test]
    fn percentiles() {
        let mut values: Vec<_> = (1..=10).rev().map(Duration::from_secs).collect();
        assert_eq!(percentile(&mut values, 50), Some(Duration::from_secs(5)));
        assert_eq!(percentile(&mut values, 90), Some(Duration::from_secs(9)));
        assert_eq!(percentile(&mut [], 50), None);
    }
}
