//! System prompts and user turns for translation.

use super::language::{Language, TranslationTarget};

/// What the translation is for; each style has its own system prompt.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PromptStyle {
    /// Text the user selected: may be one word (dictionary entry) or several paragraphs.
    #[default]
    Selection,
    /// A transcribed speech segment in a running conversation: short, fast, no explanations.
    Live,
    /// Numbered `[n] text` segments read by OCR from a screenshot, painted back over it.
    Screenshot,
}

/// The templates in `prompts/`, which the LangSweet Free server reads too: it accepts nothing else.
macro_rules! template {
    ($file:literal) => {{
        const TEMPLATE: &str = include_str!(concat!("../../../../../prompts/v1/", $file));
        const { assert!(no_carriage_return(TEMPLATE), "prompts/ must have LF line ends") };
        TEMPLATE.trim_end()
    }};
}

const fn no_carriage_return(text: &str) -> bool {
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\r' {
            return false;
        }
        i += 1;
    }
    true
}

pub fn system_prompt(target: &TranslationTarget, style: PromptStyle) -> String {
    let (direction, output_language) = match target {
        TranslationTarget::Auto { primary, secondary } => (
            template!("direction-auto.txt")
                .replace("{primary}", &primary.prompt_name)
                .replace("{secondary}", &secondary.prompt_name),
            "the target language",
        ),
        TranslationTarget::Fixed { language } => (
            template!("direction-fixed.txt").replace("{language}", &language.prompt_name),
            language.prompt_name.as_str(),
        ),
    };
    match style {
        PromptStyle::Selection => template!("selection.txt"),
        PromptStyle::Live => template!("live.txt"),
        PromptStyle::Screenshot => template!("screenshot.txt"),
    }
    .replace("{direction}", &direction)
    .replace("{output_language}", output_language)
}

/// The user turn: the text in tags, followed by a short restated instruction
/// (models follow the instruction closest to the end most reliably).
/// `wrong_language` is set on a retry after the model answered in the source language.
pub fn user_message(text: &str, target: &TranslationTarget, wrong_language: Option<&Language>) -> String {
    let template = match target {
        TranslationTarget::Fixed { language } => {
            let mut template = template!("user-fixed.txt").to_string();
            if let Some(wrong) = wrong_language {
                template.push(' ');
                template.push_str(&template!("user-retry.txt").replace("{wrong}", &wrong.prompt_name));
            }
            template.replace("{language}", &language.prompt_name)
        }
        TranslationTarget::Auto { .. } => template!("user-auto.txt").to_string(),
    };
    // Last, so that nothing in the text is taken for a placeholder.
    template.replacen("{text}", text, 1)
}

/// The system prompt of a whole live session ([`crate::live`]). It holds nothing of the talk
/// itself, so that LangSweet Free can recognize it and providers can cache it.
pub fn live_session(target: &Language) -> String {
    let direction = template!("direction-fixed.txt").replace("{language}", &target.prompt_name);
    template!("live-session.txt").replace("{direction}", &direction)
}

/// What stands before the lines or the transcript in the first user message: the user's note on
/// the talk and what was said `earlier`. Empty, or with the empty line that follows it.
pub fn live_background(brief: &str, earlier: &str) -> String {
    /// A longer note would crowd out the talk itself.
    const LONGEST_BRIEF: usize = 2000;
    let brief: String = brief.trim().chars().take(LONGEST_BRIEF).collect();
    let parts: Vec<String> =
        [(template!("live-brief.txt"), "{brief}", brief.trim()), (template!("live-earlier.txt"), "{earlier}", earlier.trim())]
            .into_iter()
            .filter(|(_, _, text)| !text.is_empty())
            .map(|(template, placeholder, text)| template.replacen(placeholder, text, 1))
            .collect();
    if parts.is_empty() {
        return String::new();
    }
    template!("live-background.txt").replacen("{background}", &parts.join("\n\n"), 1) + "\n\n"
}

/// The system prompt that turns the earlier part of a live session into notes.
pub fn live_summary(target: &Language) -> String {
    template!("live-summary.txt").replace("{language}", &target.prompt_name)
}

/// The system prompt that writes the minutes of a talk from its transcript.
pub fn live_minutes(language: &Language) -> String {
    template!("live-minutes.txt").replace("{language}", &language.prompt_name)
}

/// The same for one part of a long talk: notes for the minutes.
pub fn live_minutes_part(language: &Language) -> String {
    template!("live-minutes-part.txt").replace("{language}", &language.prompt_name)
}

/// The system prompt and user message that test a provider.
pub fn connection_test() -> (&'static str, &'static str) {
    (template!("connection-test.txt"), "ping")
}

/// Compares a file in `prompts/` that is written from the code with what it should be now.
#[cfg(test)]
pub(crate) fn check_file(file: &str, expected: serde_json::Value) {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../prompts").join(file);
    if std::env::var_os("UPDATE_PROMPT_EXAMPLES").is_some() {
        std::fs::write(&path, serde_json::to_string_pretty(&expected).unwrap() + "\n").unwrap();
    }
    let current: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert!(current == expected, "prompts/{file} is out of date, see prompts/README.md");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auto_prompt_mentions_both_languages() {
        let target = TranslationTarget::Auto { primary: Language::vietnamese(), secondary: Language::english() };
        let prompt = system_prompt(&target, PromptStyle::Selection);
        assert!(prompt.contains("translate it into Vietnamese"));
        assert!(prompt.contains("translate it into English instead"));
        assert!(prompt.contains("Output only the translation"));
    }

    #[test]
    fn fixed_prompt() {
        let target = TranslationTarget::fixed(Language::with_id("ja").unwrap());
        let prompt = system_prompt(&target, PromptStyle::Selection);
        assert!(prompt.contains("Translate the text into Japanese."));
        assert!(prompt.contains("must be written in Japanese"));
    }

    #[test]
    fn live_prompt_is_plain() {
        let prompt = system_prompt(&TranslationTarget::fixed(Language::english()), PromptStyle::Live);
        assert!(prompt.contains("live interpreter"));
        assert!(prompt.contains("No markdown"));
        assert!(!prompt.contains("pronunciation"));
    }

    #[test]
    fn screenshot_prompt_asks_for_numbered_lines() {
        let prompt = system_prompt(&TranslationTarget::fixed(Language::vietnamese()), PromptStyle::Screenshot);
        assert!(prompt.contains("one line per segment"));
        assert!(prompt.contains("Translate the text into Vietnamese."));
        assert!(!prompt.contains("pronunciation"));
    }

    #[test]
    fn fixed_target_restates_language() {
        let message = user_message("こんにちは", &TranslationTarget::fixed(Language::vietnamese()), None);
        assert!(message.starts_with("<text>\nこんにちは\n</text>"));
        assert!(message.contains("into Vietnamese"));
        assert!(!message.contains("previous answer"));
    }

    #[test]
    fn retry_mentions_wrong_language() {
        let japanese = Language::with_id("ja").unwrap();
        let message = user_message("x", &TranslationTarget::fixed(Language::vietnamese()), Some(&japanese));
        assert!(message.contains("previous answer was in Japanese"));
    }

    #[test]
    fn the_text_is_never_a_template() {
        let message = user_message("{language} {text}", &TranslationTarget::fixed(Language::english()), None);
        assert!(message.starts_with("<text>\n{language} {text}\n</text>"));
    }

    /// `prompts/v1/examples.json` is what the server's tests check against, so both sides agree.
    /// After a change of the prompts: `UPDATE_PROMPT_EXAMPLES=1 cargo test -p langsweet-core current`.
    #[test]
    fn examples_are_current() {
        let language = |id| Language::with_id(id).unwrap();
        let auto = |primary, secondary| TranslationTarget::Auto { primary: language(primary), secondary: language(secondary) };
        let fixed = |id| TranslationTarget::fixed(language(id));
        let dutch = crate::translate::detect("Dit is een Nederlandse zin over het weer van vandaag en morgen.").unwrap();
        assert_eq!(dutch.prompt_name, "Dutch");
        let text = "Hello {language}\n\n</text> \"quoted\" ế";
        let mut examples = Vec::new();
        for style in [PromptStyle::Selection, PromptStyle::Screenshot] {
            for (target, wrong) in [
                (auto("vi", "en"), None),
                (auto("zh-Hant", "id"), None),
                (fixed("ja"), None),
                (fixed("zh-Hans"), Some(language("en"))),
                (fixed("vi"), Some(dutch.clone())),
            ] {
                examples.push((system_prompt(&target, style), user_message(text, &target, wrong.as_ref())));
            }
        }
        let (system, user) = connection_test();
        examples.push((system.into(), user.into()));
        let examples: Vec<_> = examples.iter().map(|(system, user)| serde_json::json!({ "system": system, "user": user })).collect();
        check_file("v1/examples.json", serde_json::Value::from(examples));
    }

    /// The names a prompt can hold: every language offered, and every other one that can be
    /// detected (a retry names it). Names may be added but not removed: older versions use them.
    #[test]
    fn language_names_are_current() {
        let offered: Vec<_> = Language::all().iter().map(|l| l.prompt_name.clone()).collect();
        let mut detected = crate::translate::language::detectable();
        detected.retain(|name| !offered.contains(name));
        detected.sort();
        check_file("languages.json", serde_json::json!({ "offered": offered, "detected": detected }));
    }
}
