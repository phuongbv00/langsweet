//! Languages offered in the UI, and on-device language detection (no network).

use std::sync::LazyLock;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Language {
    /// Stable identifier stored in settings.
    pub id: String,
    /// Name used inside the prompt (English, so every model understands it).
    pub prompt_name: String,
    /// Name shown in the UI.
    pub display_name: String,
}

impl Language {
    fn known(id: &str, name: &str) -> Self {
        Self { id: id.into(), prompt_name: name.into(), display_name: name.into() }
    }

    pub fn all() -> &'static [Language] {
        &ALL
    }

    pub fn with_id(id: &str) -> Option<Language> {
        ALL.iter().find(|l| l.id == id).cloned()
    }

    /// The offered language of a system locale such as "vi-VN", "zh-Hant-HK" or "pt_BR.UTF-8".
    pub fn from_locale(locale: &str) -> Option<Language> {
        let mut parts = locale.split(['-', '_', '.', '@']);
        let language = parts.next()?.to_ascii_lowercase();
        if language != "zh" {
            return Self::with_id(&language);
        }
        // The script decides; without one, the region does.
        let parts: Vec<_> = parts.map(str::to_ascii_lowercase).collect();
        let has = |names: &[&str]| parts.iter().any(|part| names.contains(&part.as_str()));
        let traditional = has(&["hant"]) || (!has(&["hans"]) && has(&["tw", "hk", "mo"]));
        Self::with_id(if traditional { "zh-Hant" } else { "zh-Hans" })
    }

    pub fn vietnamese() -> Language {
        ALL[0].clone()
    }

    pub fn english() -> Language {
        ALL[1].clone()
    }
}

static ALL: LazyLock<Vec<Language>> = LazyLock::new(|| {
    [
        ("vi", "Vietnamese"),
        ("en", "English"),
        ("ja", "Japanese"),
        ("ko", "Korean"),
        ("zh-Hans", "Simplified Chinese"),
        ("zh-Hant", "Traditional Chinese"),
        ("fr", "French"),
        ("de", "German"),
        ("es", "Spanish"),
        ("pt", "Portuguese"),
        ("it", "Italian"),
        ("ru", "Russian"),
        ("th", "Thai"),
        ("id", "Indonesian"),
    ]
    .into_iter()
    .map(|(id, name)| Language::known(id, name))
    .collect()
});

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum TranslationTarget {
    /// Translate into `primary`, or into `secondary` when the text is already in `primary`.
    Auto { primary: Language, secondary: Language },
    /// Always translate into this language.
    Fixed { language: Language },
}

impl TranslationTarget {
    pub fn fixed(language: Language) -> Self {
        Self::Fixed { language }
    }
}

/// Returns the dominant language, or `None` when the text is too short or ambiguous
/// (the model is then asked to detect it itself).
///
/// whatlang's confidence runs lower than Apple's NaturalLanguage on ordinary sentences
/// (e.g. 0.32 for an English pangram), while one or two words stay well under 0.1, hence 0.3.
pub fn detect(text: &str) -> Option<Language> {
    detect_with_confidence(text, 0.3)
}

pub fn detect_with_confidence(text: &str, minimum_confidence: f64) -> Option<Language> {
    let sample: String = text.chars().take(1_000).collect();
    if !sample.chars().any(char::is_alphabetic) {
        return None;
    }
    let info = whatlang::detect(&sample)?;
    if info.confidence() < minimum_confidence {
        return None;
    }
    Some(language_for(info.lang()))
}

fn language_for(lang: whatlang::Lang) -> Language {
    use whatlang::Lang;
    let id = match lang {
        Lang::Vie => "vi",
        Lang::Eng => "en",
        Lang::Jpn => "ja",
        Lang::Kor => "ko",
        // whatlang cannot tell the two scripts apart; Simplified is far more common.
        Lang::Cmn => "zh-Hans",
        Lang::Fra => "fr",
        Lang::Deu => "de",
        Lang::Spa => "es",
        Lang::Por => "pt",
        Lang::Ita => "it",
        Lang::Rus => "ru",
        Lang::Tha => "th",
        Lang::Ind => "id",
        other => return Language::known(other.code(), other.eng_name()),
    };
    Language::with_id(id).expect("known language id")
}

/// The prompt name of every language [`detect`] can answer.
#[cfg(test)]
pub(super) fn detectable() -> Vec<String> {
    whatlang::Lang::all().iter().map(|&lang| language_for(lang).prompt_name).collect()
}

/// Picks the target: `primary`, unless the text is already in `primary` → `secondary`.
pub fn target_for(source: Option<&Language>, primary: &Language, secondary: &Language) -> TranslationTarget {
    match source {
        None => TranslationTarget::Auto { primary: primary.clone(), secondary: secondary.clone() },
        Some(source) if source == primary => TranslationTarget::fixed(secondary.clone()),
        Some(_) => TranslationTarget::fixed(primary.clone()),
    }
}

/// The fallback language for text already in `primary`.
pub fn secondary_for(primary: &Language) -> Language {
    if *primary == Language::english() { Language::vietnamese() } else { Language::english() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_english_vietnamese_japanese() {
        assert_eq!(detect("The quick brown fox jumps over the lazy dog near the river bank.").unwrap().id, "en");
        assert_eq!(detect("Hôm nay trời đẹp quá, chúng ta đi dạo công viên nhé.").unwrap().id, "vi");
        assert_eq!(detect("今日はとても良い天気ですね。散歩に行きましょう。").unwrap().id, "ja");
    }

    #[test]
    fn system_locales() {
        let id = |locale: &str| Language::from_locale(locale).map(|l| l.id);
        assert_eq!(id("vi-VN").as_deref(), Some("vi"));
        assert_eq!(id("en").as_deref(), Some("en"));
        assert_eq!(id("pt_BR.UTF-8").as_deref(), Some("pt"));
        assert_eq!(id("zh-CN").as_deref(), Some("zh-Hans"));
        assert_eq!(id("zh_TW.UTF-8").as_deref(), Some("zh-Hant"));
        assert_eq!(id("zh-Hant-HK").as_deref(), Some("zh-Hant"));
        assert_eq!(id("zh-Hans-HK").as_deref(), Some("zh-Hans"));
        assert_eq!(id("nl-NL"), None);
        assert_eq!(id("C"), None);
    }

    #[test]
    fn no_letters_returns_none() {
        assert_eq!(detect("12345 !!!"), None);
    }

    #[test]
    fn single_words_are_left_to_the_model() {
        assert_eq!(detect("hello"), None);
        assert_eq!(detect("xin chào"), None);
    }

    #[test]
    fn target_selection() {
        let (vi, en) = (Language::vietnamese(), Language::english());
        assert_eq!(target_for(Some(&en), &vi, &en), TranslationTarget::fixed(vi.clone()));
        assert_eq!(target_for(Some(&vi), &vi, &en), TranslationTarget::fixed(en.clone()));
        assert_eq!(
            target_for(None, &vi, &en),
            TranslationTarget::Auto { primary: vi.clone(), secondary: en.clone() }
        );
    }

    #[test]
    fn secondary_language() {
        assert_eq!(secondary_for(&Language::vietnamese()), Language::english());
        assert_eq!(secondary_for(&Language::english()), Language::vietnamese());
        assert_eq!(secondary_for(&Language::with_id("ja").unwrap()), Language::english());
    }
}
