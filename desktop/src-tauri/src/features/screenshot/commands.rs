//! Commands of the screenshot feature (prefix `screenshot_`).

use tauri::ipc::Response;
use tauri::{AppHandle, State};
use tauri_plugin_opener::OpenerExt;

use super::{ScreenshotState, ScreenshotView};

/// Current state, for a window page that (re)loads.
#[tauri::command]
pub fn screenshot_state(state: State<ScreenshotState>) -> ScreenshotView {
    state.view()
}

/// The current screenshot as PNG bytes (an ArrayBuffer on the JS side).
#[tauri::command]
pub fn screenshot_image(state: State<ScreenshotState>) -> Response {
    Response::new(state.image().map(|png| png.as_ref().clone()).unwrap_or_default())
}

/// Re-translates the current screenshot; `target` = language id, or `None` for automatic.
#[tauri::command]
pub fn screenshot_translate(app: AppHandle, target: Option<String>) {
    super::start_translation(&app, target);
}

#[tauri::command]
pub fn screenshot_close(app: AppHandle) {
    super::close(&app);
}

#[tauri::command]
pub fn screenshot_trigger(app: AppHandle) {
    super::trigger(&app);
}

/// Whether screenshots work here and the OS lets LangSweet read the screen.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScreenshotSupport {
    supported: bool,
    permission_granted: bool,
}

#[tauri::command]
pub fn screenshot_support() -> ScreenshotSupport {
    ScreenshotSupport {
        supported: super::capture::supported(),
        permission_granted: super::capture::permission_granted(),
    }
}

/// macOS: System Settings → Privacy & Security → Screen Recording.
#[tauri::command]
pub fn screenshot_open_permission_settings(app: AppHandle) {
    if cfg!(target_os = "macos") {
        let url = "x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture";
        if let Err(error) = app.opener().open_url(url, None::<&str>) {
            log::warn!("could not open System Settings: {error}");
        }
    }
}
