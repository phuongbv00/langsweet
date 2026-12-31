//! The popup, and the window with the saved transcripts.
//!
//! The popup is created hidden at startup; it stays where the user puts it, above other windows,
//! and does not close when another app is clicked.

use tauri::{AppHandle, Emitter, LogicalSize, Manager, PhysicalPosition};

use super::transcripts::TranscriptId;
use crate::app::windows::{self, FRAME_INSET, OverlayOptions};

pub const LABEL: &str = "live";
pub const TRANSCRIPTS_LABEL: &str = "transcripts";
/// Tells the open transcripts window which one to show.
const SELECT_EVENT: &str = "live://select";
/// The whole window. Keep in sync with src/windows/live/ResizeHandles.tsx.
const MIN_SIZE: LogicalSize<f64> = LogicalSize::new(380.0, 200.0);

pub fn create(app: &AppHandle) -> tauri::Result<()> {
    let window = windows::create_overlay(app, OverlayOptions { label: LABEL, page: "live.html", width: 560.0, height: 340.0 })?;
    window.set_resizable(true)?;
    window.set_min_size(Some(MIN_SIZE))
}

pub fn visible(app: &AppHandle) -> bool {
    app.get_webview_window(LABEL).is_some_and(|w| w.is_visible().unwrap_or(false))
}

/// Shows it, the first time at the bottom of the screen with the pointer, where subtitles are.
pub fn show(app: &AppHandle, first: bool) {
    let Some(window) = app.get_webview_window(LABEL) else { return };
    if first
        && let Ok(size) = window.outer_size()
        && let Some(monitor) = app
            .cursor_position()
            .ok()
            .and_then(|p| app.monitor_from_point(p.x, p.y).ok().flatten())
            .or_else(|| app.primary_monitor().ok().flatten())
    {
        let area = monitor.work_area();
        let wanted = PhysicalPosition::new(
            area.position.x + (area.size.width as i32 - size.width as i32) / 2,
            area.position.y + area.size.height as i32 - size.height as i32,
        );
        let _ = window.set_position(windows::clamp_to_work_area(app, wanted, size, 24.0 - FRAME_INSET));
    }
    let _ = window.show();
    let _ = window.set_focus();
}

pub fn hide(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(LABEL) {
        let _ = window.hide();
    }
}

/// Opens the saved transcripts, at `id` or where the window was.
pub fn open_transcripts(app: &AppHandle, id: Option<TranscriptId>) {
    if windows::focus(app, TRANSCRIPTS_LABEL) {
        if let Some(id) = id {
            let _ = app.emit_to(TRANSCRIPTS_LABEL, SELECT_EVENT, id);
        }
        return;
    }
    let page = id.map_or_else(|| "transcripts.html".into(), |id| format!("transcripts.html#{id}"));
    windows::open_page(app, TRANSCRIPTS_LABEL, "LangSweet Transcripts", page, 860.0, 600.0);
}
