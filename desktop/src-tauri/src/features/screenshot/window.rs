//! The result window. Created hidden at startup; each screenshot resizes it to the picture
//! and places it over the captured region, so the translation appears where the text was.

use tauri::{AppHandle, LogicalSize, Manager, PhysicalPosition, PhysicalSize};

use crate::app::windows::{self, FRAME_INSET, OverlayOptions};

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
pub fn show(app: &AppHandle, image: Option<(u32, u32)>, cursor: Option<PhysicalPosition<i32>>) {
    let Some(window) = app.get_webview_window(LABEL) else { return };
    let monitor = cursor
        .and_then(|c| app.monitor_from_point(c.x as f64, c.y as f64).ok().flatten())
        .or_else(|| window.current_monitor().ok().flatten())
        .or_else(|| app.primary_monitor().ok().flatten());
    let scale = monitor.as_ref().map(|m| m.scale_factor()).unwrap_or(1.0);
    let (max_w, max_h) = monitor
        .as_ref()
        .map(|m| {
            let area = m.work_area();
            (area.size.width as f64 / scale * MAX_FRACTION, area.size.height as f64 / scale * MAX_FRACTION)
        })
        .unwrap_or((1200.0, 800.0));

    let (image_w, image_h) = image
        .map(|(w, h)| (w as f64 / scale, h as f64 / scale))
        .unwrap_or((MIN_WIDTH, MESSAGE_HEIGHT - TOOLBAR_HEIGHT - 2.0 * BORDER));
    let panel_w = (image_w + 2.0 * BORDER).clamp(MIN_WIDTH, max_w.max(MIN_WIDTH));
    let panel_h = (image_h + TOOLBAR_HEIGHT + 2.0 * BORDER).clamp(MIN_HEIGHT, max_h.max(MIN_HEIGHT));
    let size = LogicalSize::new(panel_w + 2.0 * FRAME_INSET, panel_h + 2.0 * FRAME_INSET);
    let _ = window.set_size(size);
    let physical: PhysicalSize<u32> = size.to_physical(scale);

    let wanted = match (image, cursor) {
        (Some((w, h)), Some(c)) => PhysicalPosition::new(
            c.x - w as i32 - ((FRAME_INSET + BORDER) * scale) as i32,
            c.y - h as i32 - ((FRAME_INSET + BORDER + TOOLBAR_HEIGHT) * scale) as i32,
        ),
        _ => centered(app, physical),
    };
    let _ = window.set_position(windows::clamp_to_work_area(app, wanted, physical, SCREEN_MARGIN));
    let _ = window.show();
    let _ = window.set_focus();
}

fn centered(app: &AppHandle, size: PhysicalSize<u32>) -> PhysicalPosition<i32> {
    let Some(monitor) = app.primary_monitor().ok().flatten() else { return PhysicalPosition::new(200, 200) };
    let area = monitor.work_area();
    PhysicalPosition::new(
        area.position.x + (area.size.width as i32 - size.width as i32) / 2,
        area.position.y + (area.size.height as i32 - size.height as i32) / 3,
    )
}

pub fn hide(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(LABEL) {
        let _ = window.hide();
    }
}
