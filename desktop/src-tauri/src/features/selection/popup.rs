//! The floating popup next to the pointer. Created hidden at startup so it opens instantly.

use std::time::{Duration, Instant};

use tauri::{AppHandle, LogicalSize, Manager, PhysicalPosition, PhysicalSize, WindowEvent};

use super::SelectionState;
use crate::app::windows::{self, FRAME_INSET, OverlayOptions};

pub const LABEL: &str = "popup";
/// Width of the visible panel; the window adds `FRAME_INSET` on each side.
const PANEL_WIDTH: f64 = 560.0;
const WIDTH: f64 = PANEL_WIDTH + 2.0 * FRAME_INSET;
/// Visible panel stays this far (logical px) from the screen edges.
const SCREEN_MARGIN: f64 = 8.0;
/// The window's edge may come this close: its transparent inset is not visible.
const WINDOW_MARGIN: f64 = SCREEN_MARGIN - FRAME_INSET;

#[derive(Debug, Default)]
pub struct PopupPlacement {
    /// Top-left corner the popup stays pinned to while its content grows.
    anchor: PhysicalPosition<i32>,
    shown_at: Option<Instant>,
}

pub fn create(app: &AppHandle) -> tauri::Result<()> {
    let window =
        windows::create_overlay(app, OverlayOptions { label: LABEL, page: "popup.html", width: PANEL_WIDTH, height: 160.0 })?;

    let handle = app.clone();
    window.on_window_event(move |event| match event {
        // Clicking anywhere else closes it (like the macOS original). The short grace
        // period ignores the focus shuffle while it is being shown.
        WindowEvent::Focused(false) => {
            let shown_at = handle.state::<SelectionState>().popup.lock().unwrap().shown_at;
            if shown_at.is_some_and(|t| t.elapsed() > Duration::from_millis(300)) {
                super::close(&handle);
            }
        }
        // The user dragged it: remember the new top-left.
        WindowEvent::Moved(position) => {
            handle.state::<SelectionState>().popup.lock().unwrap().anchor = *position;
        }
        _ => {}
    });
    Ok(())
}

/// Shows the popup with its top-left near `cursor` (or near the top-middle of the main screen).
pub fn show(app: &AppHandle, cursor: Option<PhysicalPosition<i32>>) {
    let Some(window) = app.get_webview_window(LABEL) else { return };
    let scale = window.scale_factor().unwrap_or(1.0);
    let size = window.outer_size().unwrap_or(PhysicalSize::new((WIDTH * scale) as u32, (160.0 * scale) as u32));

    let wanted = match cursor {
        // The panel's top-left lands just above-left of the pointer.
        Some(c) => PhysicalPosition::new(
            c.x - ((16.0 + FRAME_INSET) * scale) as i32,
            c.y - ((14.0 + FRAME_INSET) * scale) as i32,
        ),
        None => default_position(app, size),
    };
    let position = windows::clamp_to_work_area(app, wanted, size, WINDOW_MARGIN);
    let _ = window.set_position(position);
    {
        let state = app.state::<SelectionState>();
        let mut placement = state.popup.lock().unwrap();
        placement.anchor = position;
        placement.shown_at = Some(Instant::now());
    }
    let _ = window.show();
    let _ = window.set_focus();
}

/// Shows the popup again where it was, e.g. to report an error after it was hidden.
pub fn show_again(app: &AppHandle) {
    let Some(window) = app.get_webview_window(LABEL) else { return };
    app.state::<SelectionState>().popup.lock().unwrap().shown_at = Some(Instant::now());
    let _ = window.show();
    let _ = window.set_focus();
}

fn default_position(app: &AppHandle, size: PhysicalSize<u32>) -> PhysicalPosition<i32> {
    let Some(monitor) = app.primary_monitor().ok().flatten() else { return PhysicalPosition::new(200, 200) };
    let area = monitor.work_area();
    PhysicalPosition::new(
        area.position.x + (area.size.width as i32 - size.width as i32) / 2,
        area.position.y + area.size.height as i32 / 5,
    )
}

pub fn hide(app: &AppHandle) {
    app.state::<SelectionState>().popup.lock().unwrap().shown_at = None;
    if let Some(window) = app.get_webview_window(LABEL) {
        let _ = window.hide();
    }
}

/// Fits the window to its content height (logical px), keeping the top-left corner fixed
/// unless the popup would run off the screen.
pub fn resize(app: &AppHandle, height: f64) {
    let Some(window) = app.get_webview_window(LABEL) else { return };
    let height = height.clamp(60.0, 900.0);
    let scale = window.scale_factor().unwrap_or(1.0);
    let size = PhysicalSize::new((WIDTH * scale).round() as u32, (height * scale).round() as u32);
    if window.inner_size().ok() != Some(size) {
        let _ = window.set_size(LogicalSize::new(WIDTH, height));
    }

    let state = app.state::<SelectionState>();
    let mut placement = state.popup.lock().unwrap();
    let position = windows::clamp_to_work_area(app, placement.anchor, size, WINDOW_MARGIN);
    if position != placement.anchor {
        placement.anchor = position;
    }
    drop(placement);
    if window.outer_position().ok() != Some(position) {
        let _ = window.set_position(position);
    }
}
