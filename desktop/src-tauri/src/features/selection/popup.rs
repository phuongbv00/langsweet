//! The floating popup next to the pointer. Created hidden at startup so it opens instantly.

use std::time::{Duration, Instant};

use tauri::{AppHandle, LogicalSize, Manager, PhysicalSize, WindowEvent};

use super::SelectionState;
use crate::app::windows::{self, DesktopPoint, FRAME_INSET, OverlayOptions};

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
    anchor: DesktopPoint,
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
            let scale = handle.get_webview_window(LABEL).and_then(|w| w.scale_factor().ok()).unwrap_or(1.0);
            let top_left = DesktopPoint::from_physical(position.cast(), scale);
            handle.state::<SelectionState>().popup.lock().unwrap().anchor = top_left;
        }
        _ => {}
    });
    Ok(())
}

/// Shows the popup with its top-left near `cursor` (or near the top-middle of the main screen).
pub fn show(app: &AppHandle, cursor: Option<DesktopPoint>) {
    let Some(window) = app.get_webview_window(LABEL) else { return };
    let Some(screen) = windows::screen_at(app, cursor) else { return };
    let size = windows::logical_size(&window).unwrap_or(LogicalSize::new(WIDTH, 160.0));

    let wanted = match cursor {
        // The panel's top-left lands just above-left of the pointer.
        Some(c) => screen.offset(c, -16.0 - FRAME_INSET, -14.0 - FRAME_INSET),
        None => screen.at_fraction(size, 0.5, 0.2),
    };
    let position = screen.fit(wanted, size, WINDOW_MARGIN);
    windows::move_to(&window, position);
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
    let anchor = state.popup.lock().unwrap().anchor;
    // The panel's corner: the window's own may be just outside the screen.
    let corner = DesktopPoint { x: anchor.x + FRAME_INSET, y: anchor.y + FRAME_INSET };
    let Some(screen) = windows::screen_at(app, Some(corner)) else { return };
    let position = screen.fit(anchor, LogicalSize::new(WIDTH, height), WINDOW_MARGIN);
    state.popup.lock().unwrap().anchor = position;
    // Also when only the size changed: growing may have moved the top-left.
    let at = window.outer_position().ok().map(|p| DesktopPoint::from_physical(p.cast(), scale));
    if at.is_none_or(|at| (at.x - position.x).abs() > 0.5 || (at.y - position.y).abs() > 0.5) {
        windows::move_to(&window, position);
    }
}
