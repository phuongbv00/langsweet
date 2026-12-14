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
use tauri::{AppHandle, Manager};

/// One HTTP client for every request (connection reuse).
pub struct Http(pub qtranslate_core::llm::reqwest::Client);

/// The provider configured in Settings, with its key from the credential store.
pub fn current_provider(app: &AppHandle) -> Arc<dyn ChatProvider> {
    let provider = app.state::<settings::SettingsState>().get().provider;
    let key = app.state::<secrets::Secrets>().get(provider.kind.key_account());
    build_provider(&provider.config(), &key, app.state::<Http>().0.clone())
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
