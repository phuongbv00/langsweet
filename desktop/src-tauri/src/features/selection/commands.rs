//! Commands of the selection feature (prefix `selection_`).

use serde::Serialize;
use tauri::{AppHandle, State};

use super::{Session, SelectionState, TranslationView};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PopupState {
    session: Option<Session>,
    translation: TranslationView,
    /// The OS draws the popup background (glass / vibrancy / Mica).
    native_backdrop: bool,
}

/// Current session + translation, for a popup page that (re)loads.
#[tauri::command]
pub fn selection_state(state: State<SelectionState>) -> PopupState {
    let (session, translation) = state.snapshot();
    let native_backdrop = state.popup.lock().unwrap().native_backdrop;
    PopupState { session, translation, native_backdrop }
}

/// Re-translates the current text; `target` = language id, or `None` for automatic.
#[tauri::command]
pub fn selection_translate(app: AppHandle, target: Option<String>) {
    super::start_translation(&app, target);
}

#[tauri::command]
pub fn selection_close(app: AppHandle) {
    super::close(&app);
}

/// The popup page measured its content: fit the window to `height` logical pixels.
#[tauri::command]
pub fn selection_resize(app: AppHandle, height: f64) {
    super::popup::resize(&app, height);
}

/// Tray-free way to start a translation (e.g. from a future UI button).
#[tauri::command]
pub fn selection_trigger(app: AppHandle) {
    super::trigger(&app);
}
