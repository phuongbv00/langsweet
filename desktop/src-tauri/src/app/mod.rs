//! The app shell: everything shared by features.

pub mod commands;
pub mod jobs;
#[cfg(target_os = "linux")]
pub mod linux;
pub mod llm;
pub mod secrets;
pub mod settings;
pub mod shortcuts;
pub mod tray;
pub mod updater;
pub mod windows;

use langsweet_core::translate::{Language, TranslationTarget, secondary_for, target_for};

/// One HTTP client for every request (connection reuse).
pub struct Http(pub langsweet_core::llm::reqwest::Client);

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

pub fn current_os() -> &'static str {
    if cfg!(target_os = "macos") {
        "macos"
    } else if cfg!(target_os = "windows") {
        "windows"
    } else {
        "linux"
    }
}

/// Linux: whether this is a Wayland session, where apps cannot grab keys.
#[cfg(target_os = "linux")]
pub fn wayland() -> bool {
    std::env::var_os("WAYLAND_DISPLAY").is_some_and(|display| !display.is_empty())
}

/// Whether the user must bind LangSweet's commands to keys in the desktop's own settings:
/// a Wayland session of a desktop other than GNOME (see `linux`).
pub fn manual_shortcuts() -> bool {
    #[cfg(target_os = "linux")]
    {
        wayland() && !linux::gnome_shortcuts()
    }
    #[cfg(not(target_os = "linux"))]
    {
        false
    }
}

/// macOS: whether LangSweet may read other apps' UI (Accessibility); always true elsewhere.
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
