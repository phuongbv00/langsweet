//! The result window. Created hidden at startup; each screenshot resizes it to the picture
//! and places it over the captured region, so the translation appears where the text was.

use tauri::{AppHandle, LogicalSize, Manager};

use crate::app::windows::{self, DesktopPoint, FRAME_INSET, OverlayOptions};

pub const LABEL: &str = "screenshot";
/// Height of the toolbar above the picture (logical px). Keep in sync with the page.
const TOOLBAR_HEIGHT: f64 = 48.0;
/// The panel's 1px border.
const BORDER: f64 = 1.0;
const MIN_WIDTH: f64 = 480.0;
const MIN_HEIGHT: f64 = 160.0;
/// Panel height without a picture (an error or a notice), enough for the banner and its button.
const MESSAGE_HEIGHT: f64 = 230.0;
/// Fraction of the work area the panel may cover.
const MAX_FRACTION: f64 = 0.92;
const SCREEN_MARGIN: f64 = 8.0 - FRAME_INSET;

pub fn create(app: &AppHandle) -> tauri::Result<()> {
    let window = windows::create_overlay(
        app,
        OverlayOptions { label: LABEL, page: "screenshot.html", width: 640.0, height: 420.0 },
    )?;
    window.set_resizable(true)?;
    Ok(())
}

/// Shows the window. With an image size (pixels), the panel is sized to the picture and,
/// when the pointer position is known, placed so the picture covers the captured region.
pub fn show(app: &AppHandle, image: Option<(u32, u32)>, cursor: Option<DesktopPoint>) {
    let Some(window) = app.get_webview_window(LABEL) else { return };
    let Some(screen) = windows::screen_at(app, cursor) else { return };
    let (max_w, max_h) = (screen.size().width * MAX_FRACTION, screen.size().height * MAX_FRACTION);

    let (image_w, image_h) = image
        .map(|(w, h)| (w as f64 / screen.scale, h as f64 / screen.scale))
        .unwrap_or((MIN_WIDTH, MESSAGE_HEIGHT - TOOLBAR_HEIGHT - 2.0 * BORDER));
    let panel_w = (image_w + 2.0 * BORDER).clamp(MIN_WIDTH, max_w.max(MIN_WIDTH));
    let panel_h = (image_h + TOOLBAR_HEIGHT + 2.0 * BORDER).clamp(MIN_HEIGHT, max_h.max(MIN_HEIGHT));
    let size = LogicalSize::new(panel_w + 2.0 * FRAME_INSET, panel_h + 2.0 * FRAME_INSET);
    let _ = window.set_size(size);

    let wanted = match (image, cursor) {
        (Some(_), Some(c)) => {
            let edge = FRAME_INSET + BORDER;
            screen.offset(c, -image_w - edge, -image_h - edge - TOOLBAR_HEIGHT)
        }
        _ => screen.at_fraction(size, 0.5, 1.0 / 3.0),
    };
    windows::move_to(&window, screen.fit(wanted, size, SCREEN_MARGIN));
    let _ = window.show();
    let _ = window.set_focus();
}

pub fn hide(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(LABEL) {
        let _ = window.hide();
    }
}
