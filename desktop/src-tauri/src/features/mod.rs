//! Features plug into the app shell through [`Feature`]: each one owns its windows,
//! state, shortcuts, tray items, CLI flags, commands (prefixed with its id) and events
//! (`<id>://…`). The shell only iterates over [`all`].
//!
//! Adding a feature = a new module here implementing
//! [`Feature`], a settings section in `app::settings::FeatureSettings` (with its own
//! `LlmChoice`s, listed in `FeatureSettings::llm_choices`), its commands in
//! `lib.rs`, and its windows in the frontend. Existing features stay untouched.

pub mod live;
pub mod screenshot;
pub mod selection;

use std::sync::Arc;

use tauri::AppHandle;

use crate::app::settings::Settings;
use crate::app::shortcuts::ShortcutStatus;

pub type Action = Arc<dyn Fn(&AppHandle) + Send + Sync>;

pub struct ShortcutSpec {
    /// Unique id, e.g. "selection.translate".
    pub id: &'static str,
    /// Shown in Settings / the tray.
    pub label: &'static str,
    pub accelerator: String,
    /// The flag that does the same from the command line ("--translate"), for desktops that
    /// run a command on a key press.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    pub cli_flag: &'static str,
    pub action: Action,
}

pub struct TrayItem {
    /// Menu id, prefixed with the feature id ("selection.translate").
    pub id: String,
    pub text: String,
    pub enabled: bool,
}

pub trait Feature: Send + Sync {
    fn id(&self) -> &'static str;

    /// Called once at startup, on the main thread: create windows, manage state.
    fn setup(&self, app: &AppHandle) -> tauri::Result<()>;

    /// Global shortcuts wanted with the current settings.
    fn shortcuts(&self, settings: &Settings) -> Vec<ShortcutSpec>;

    /// Tray menu entries; `shortcuts` tells which of this feature's shortcuts registered.
    fn tray_items(&self, settings: &Settings, shortcuts: &[ShortcutStatus]) -> Vec<TrayItem>;

    /// A tray item of this feature was clicked.
    fn on_tray(&self, app: &AppHandle, id: &str);

    /// Command-line flags, at launch or forwarded from a second instance.
    /// Returns true when the flags were for this feature.
    fn on_cli(&self, app: &AppHandle, args: &[String]) -> bool;

    /// Settings were saved. A feature must react only to changes in its own section of
    /// `features` (or in `general`), never to another feature's: e.g. a new screenshot model
    /// must not cancel a selection translation in flight. Shortcuts are re-registered by the
    /// shell when any accelerator changes.
    fn on_settings_changed(&self, _app: &AppHandle, _previous: &Settings, _current: &Settings) {}

    /// LangSweet is about to quit or restart: the last chance to save something.
    fn on_exit(&self, _app: &AppHandle) {}
}

pub fn all() -> &'static [Arc<dyn Feature>] {
    static FEATURES: std::sync::LazyLock<Vec<Arc<dyn Feature>>> =
        std::sync::LazyLock::new(|| vec![Arc::new(selection::SelectionFeature), Arc::new(screenshot::ScreenshotFeature), Arc::new(live::LiveFeature)]);
    &FEATURES
}
