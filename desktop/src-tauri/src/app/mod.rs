//! The app shell: everything shared by features.

pub mod commands;
pub mod jobs;
pub mod secrets;
pub mod settings;
pub mod shortcuts;
pub mod tray;
pub mod windows;

use std::sync::Arc;

use qtranslate_core::llm::{ChatProvider, build_provider};
use qtranslate_core::translate::{Language, TranslationTarget, secondary_for, target_for};
use tauri::{AppHandle, Manager};

/// One HTTP client for every request (connection reuse).
pub struct Http(pub qtranslate_core::llm::reqwest::Client);

/// The provider configured in Settings, with its key from the credential store.
pub fn current_provider(app: &AppHandle) -> Arc<dyn ChatProvider> {
    let provider = app.state::<settings::SettingsState>().get().provider;
    let key = app.state::<secrets::Secrets>().get(provider.kind.key_account());
    build_provider(&provider.config(), &key, app.state::<Http>().0.clone())
}

/// Where text in `source` goes: the language picked in a window (`target_override`, a
/// language id) or, automatically, the primary language from Settings.
pub fn effective_target(source: Option<&Language>, settings: &settings::Settings, target_override: Option<&str>) -> TranslationTarget {
    if let Some(language) = target_override.and_then(Language::with_id) {
        return TranslationTarget::fixed(language);
    }
    let primary = settings.general.primary();
    target_for(source, &primary, &secondary_for(&primary))
}

/// "Vietnamese", or "Vietnamese / English" when the model picks between the two.
pub fn target_label(target: &TranslationTarget) -> String {
    match target {
        TranslationTarget::Fixed { language } => language.display_name.clone(),
        TranslationTarget::Auto { primary, secondary } => {
            format!("{} / {}", primary.display_name, secondary.display_name)
        }
    }
}

/// Whether the configured provider is Claude without an API key (the error then points to Settings).
pub fn missing_claude_key(app: &AppHandle) -> bool {
    let settings = app.state::<settings::SettingsState>().get();
    settings.provider.kind == settings::ProviderKind::Claude
        && app.state::<secrets::Secrets>().get(settings::ProviderKind::Claude.key_account()).is_empty()
}

pub fn current_os() -> &'static str {
    if cfg!(target_os = "macos") {
        "macos"
    } else if cfg!(target_os = "windows") {
        "windows"
    } else {
        "linux"
    }
}

/// macOS: whether qTranslate may read other apps' UI (Accessibility); always true elsewhere.
pub fn accessibility_trusted() -> bool {
    #[cfg(target_os = "macos")]
    {
        macos_accessibility_client::accessibility::application_is_trusted()
    }
    #[cfg(not(target_os = "macos"))]
    {
        true
    }
}

/// macOS: shows the system prompt that leads to System Settings → Accessibility.
pub fn request_accessibility() {
    #[cfg(target_os = "macos")]
    {
        macos_accessibility_client::accessibility::application_is_trusted_with_prompt();
    }
}
