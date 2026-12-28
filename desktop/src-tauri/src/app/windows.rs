//! Window helpers shared by features: the Welcome and Settings windows, and frameless floating
//! "overlay" windows (the translation popup; later, live subtitles).

use tauri::{
    AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindow, WebviewWindowBuilder,
};

pub const SETTINGS_LABEL: &str = "settings";

/// Transparent margin (logical px) around the panel each frameless window paints itself,
/// so the page can draw the same rounded corners and shadow on every OS.
/// Keep in sync with `FRAME_INSET` in src/components/WindowFrame.tsx.
pub const FRAME_INSET: f64 = 12.0;

pub const WELCOME_LABEL: &str = "welcome";

/// How long a new window may stay hidden before it is shown anyway.
const SHOW_FALLBACK: std::time::Duration = std::time::Duration::from_millis(1500);

/// Tells an open Settings window which tab to show.
pub const SETTINGS_TAB_EVENT: &str = "settings://tab";

/// LangSweet was launched again: the Welcome window if it is still open, else Settings.
pub fn reopen(app: &AppHandle) {
    if !focus(app, WELCOME_LABEL) {
        open_settings(app);
    }
}

/// The first window of a new install: language, permission, a first translation.
pub fn open_welcome(app: &AppHandle) {
    if !focus(app, WELCOME_LABEL) {
        open_page(app, WELCOME_LABEL, "Welcome to LangSweet", "welcome.html".into(), 540.0, 440.0);
    }
}

pub fn open_settings(app: &AppHandle) {
    open_settings_at(app, None);
}

/// Opens Settings on `tab` (an id of Settings.tsx, e.g. "providers"), or where it was.
pub fn open_settings_at(app: &AppHandle, tab: Option<&str>) {
    if focus(app, SETTINGS_LABEL) {
        if let Some(tab) = tab {
            let _ = app.emit_to(SETTINGS_LABEL, SETTINGS_TAB_EVENT, tab);
        }
        return;
    }
    let page = tab.map_or_else(|| "settings.html".into(), |tab| format!("settings.html#{tab}"));
    open_page(app, SETTINGS_LABEL, "LangSweet Settings", page, 780.0, 560.0);
}

/// Brings window `label` forward; false when it is not open.
fn focus(app: &AppHandle, label: &str) -> bool {
    let Some(window) = app.get_webview_window(label) else { return false };
    let _ = window.unminimize();
    let _ = window.show();
    let _ = window.set_focus();
    true
}

/// A normal window of the app; `width` × `height` is its visible panel.
/// Frameless: the page draws its own title bar, so it looks the same on every OS.
fn open_page(app: &AppHandle, label: &str, title: &str, page: String, width: f64, height: f64) {
    let result = WebviewWindowBuilder::new(app, label, WebviewUrl::App(page.into()))
        .title(title)
        .inner_size(width + 2.0 * FRAME_INSET, height + 2.0 * FRAME_INSET)
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .resizable(false)
        .maximizable(false)
        .minimizable(false)
        .center()
        // Hidden until the page has rendered its content and shows itself, so the window
        // does not flash empty while the settings load.
        .visible(false)
        .build();
    match result {
        Ok(window) => {
            // Fallback in case the page never shows itself (e.g. a script error).
            std::thread::spawn(move || {
                std::thread::sleep(SHOW_FALLBACK);
                if !window.is_visible().unwrap_or(true) {
                    log::warn!("{} did not show itself; showing it now", window.label());
                    let _ = window.show();
                    let _ = window.set_focus();
                }
            });
        }
        Err(error) => log::error!("could not open {label}: {error}"),
    }
}

pub struct OverlayOptions<'a> {
    pub label: &'a str,
    pub page: &'a str,
    /// Size of the visible panel; the window adds `FRAME_INSET` on each side.
    pub width: f64,
    pub height: f64,
}

/// A hidden, frameless, transparent, always-on-top window. The page paints the panel
/// (background, corners, shadow) itself, identically on every OS.
pub fn create_overlay(app: &AppHandle, options: OverlayOptions) -> tauri::Result<WebviewWindow> {
    WebviewWindowBuilder::new(app, options.label, WebviewUrl::App(options.page.into()))
        .title("LangSweet")
        .inner_size(options.width + 2.0 * FRAME_INSET, options.height + 2.0 * FRAME_INSET)
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .resizable(false)
        .maximizable(false)
        .minimizable(false)
        .visible_on_all_workspaces(true)
        .visible(false)
        .focused(false)
        .build()
}

/// Moves `top_left` so a window of `size` stays inside the work area of the monitor under
/// it, `margin` physical pixels from the edges. If it would run off the bottom it is
/// pushed up just enough to fit.
pub fn clamp_to_work_area(
    app: &AppHandle,
    top_left: PhysicalPosition<i32>,
    size: PhysicalSize<u32>,
    margin_logical: f64,
) -> PhysicalPosition<i32> {
    let monitor = app
        .monitor_from_point(top_left.x as f64, top_left.y as f64)
        .ok()
        .flatten()
        .or_else(|| app.primary_monitor().ok().flatten());
    let Some(monitor) = monitor else { return top_left };

    let area = monitor.work_area();
    let margin = (margin_logical * monitor.scale_factor()).round() as i32;
    let (w, h) = (size.width as i32, size.height as i32);
    let (min_x, min_y) = (area.position.x + margin, area.position.y + margin);
    let max_x = area.position.x + area.size.width as i32 - margin - w;
    let max_y = area.position.y + area.size.height as i32 - margin - h;

    PhysicalPosition::new(top_left.x.min(max_x).max(min_x), top_left.y.min(max_y).max(min_y))
}
