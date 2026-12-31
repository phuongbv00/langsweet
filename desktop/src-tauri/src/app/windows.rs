//! Window helpers shared by features: the Welcome and Settings windows, and frameless floating
//! "overlay" windows (the translation popup, live speech).

use tauri::{
    AppHandle, Emitter, LogicalPosition, LogicalSize, Manager, PhysicalPosition, WebviewUrl, WebviewWindow,
    WebviewWindowBuilder,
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
        open_page(app, WELCOME_LABEL, "Welcome to LangSweet", "welcome.html".into(), 540.0, 508.0);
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
pub fn focus(app: &AppHandle, label: &str) -> bool {
    let Some(window) = app.get_webview_window(label) else { return false };
    let _ = window.unminimize();
    let _ = window.show();
    let _ = window.set_focus();
    true
}

/// A normal window of the app; `width` × `height` is its visible panel.
/// Frameless: the page draws its own title bar, so it looks the same on every OS.
pub fn open_page(app: &AppHandle, label: &str, title: &str, page: String, width: f64, height: f64) {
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
        // It floats over the app in use: its buttons work with the first click (macOS).
        .accept_first_mouse(true)
        .visible(false)
        .focused(false)
        .build()
}

/// A point in desktop coordinates: the one system that holds across monitors of different
/// scale. That is points on macOS and physical pixels elsewhere. Tauri's "physical" positions
/// are not that on macOS: each is multiplied by the scale of whichever monitor it came from.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct DesktopPoint {
    pub x: f64,
    pub y: f64,
}

/// Desktop units in one logical pixel, on a monitor of `scale`.
fn unit(scale: f64) -> f64 {
    if cfg!(target_os = "macos") { 1.0 } else { scale }
}

impl DesktopPoint {
    /// From a physical position that Tauri computed with `scale`.
    pub fn from_physical(position: PhysicalPosition<f64>, scale: f64) -> Self {
        let factor = unit(scale) / scale;
        Self { x: position.x * factor, y: position.y * factor }
    }
}

/// Where the pointer is.
pub fn cursor(app: &AppHandle) -> Option<DesktopPoint> {
    let position = app.cursor_position().ok()?;
    // macOS: Tauri multiplies it by the scale of the primary monitor, wherever the pointer is.
    let scale = app.primary_monitor().ok().flatten().map_or(1.0, |m| m.scale_factor());
    Some(DesktopPoint::from_physical(position, scale))
}

/// The part of a monitor that windows may use, in desktop coordinates.
#[derive(Debug, Clone, Copy)]
pub struct Screen {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    /// Physical pixels in a logical one.
    pub scale: f64,
}

/// The monitor under `point`, else the primary one.
pub fn screen_at(app: &AppHandle, point: Option<DesktopPoint>) -> Option<Screen> {
    point.and_then(|p| monitor_at(app, p)).or_else(|| app.primary_monitor().ok().flatten().map(|m| screen(&m)))
}

/// The monitor under `point`, if there is one.
pub fn monitor_at(app: &AppHandle, point: DesktopPoint) -> Option<Screen> {
    app.monitor_from_point(point.x, point.y).ok().flatten().map(|m| screen(&m))
}

fn screen(monitor: &tauri::Monitor) -> Screen {
    let (area, scale) = (monitor.work_area(), monitor.scale_factor());
    let origin = DesktopPoint::from_physical(area.position.cast(), scale);
    let factor = unit(scale) / scale;
    let (width, height) = (area.size.width as f64 * factor, area.size.height as f64 * factor);
    Screen { x: origin.x, y: origin.y, width, height, scale }
}

impl Screen {
    /// Its size in logical pixels.
    pub fn size(&self) -> LogicalSize<f64> {
        LogicalSize::new(self.width / unit(self.scale), self.height / unit(self.scale))
    }

    /// `point` moved by logical pixels.
    pub fn offset(&self, point: DesktopPoint, x: f64, y: f64) -> DesktopPoint {
        DesktopPoint { x: point.x + x * unit(self.scale), y: point.y + y * unit(self.scale) }
    }

    /// The top-left of a window of `size`, with these fractions of the free space left and above.
    pub fn at_fraction(&self, size: LogicalSize<f64>, x: f64, y: f64) -> DesktopPoint {
        let free = self.size();
        self.offset(DesktopPoint { x: self.x, y: self.y }, (free.width - size.width) * x, (free.height - size.height) * y)
    }

    /// Moves `top_left` so a window of `size` stays inside, `margin` logical pixels from the
    /// edges. If it would run off the bottom it is pushed up just enough to fit.
    pub fn fit(&self, top_left: DesktopPoint, size: LogicalSize<f64>, margin: f64) -> DesktopPoint {
        let least = self.offset(DesktopPoint { x: self.x, y: self.y }, margin, margin);
        let end = DesktopPoint { x: self.x + self.width, y: self.y + self.height };
        let most = self.offset(end, -margin - size.width, -margin - size.height);
        DesktopPoint { x: top_left.x.min(most.x).max(least.x), y: top_left.y.min(most.y).max(least.y) }
    }
}

/// Size of the whole window in logical pixels.
pub fn logical_size(window: &WebviewWindow) -> Option<LogicalSize<f64>> {
    Some(window.outer_size().ok()?.to_logical(window.scale_factor().ok()?))
}

pub fn move_to(window: &WebviewWindow, top_left: DesktopPoint) {
    let DesktopPoint { x, y } = top_left;
    let _ = if cfg!(target_os = "macos") {
        window.set_position(LogicalPosition::new(x, y))
    } else {
        window.set_position(PhysicalPosition::new(x.round() as i32, y.round() as i32))
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 1x monitor above a 2x laptop screen, as macOS lays them out.
    fn above() -> Screen {
        Screen { x: -520.0, y: -1415.0, width: 2560.0, height: 1415.0, scale: 1.0 }
    }

    #[test]
    fn a_window_stays_on_the_monitor_it_was_asked_for() {
        let size = LogicalSize::new(584.0, 171.0);
        let wanted = DesktopPoint { x: 1100.0, y: -1250.0 };
        assert_eq!(above().fit(wanted, size, -4.0), wanted);
        assert_eq!(above().fit(DesktopPoint { x: -900.0, y: -2000.0 }, size, -4.0), DesktopPoint { x: -524.0, y: -1419.0 });
        assert_eq!(above().fit(DesktopPoint { x: 3000.0, y: 500.0 }, size, -4.0), DesktopPoint { x: 1460.0, y: -167.0 });
    }

    #[test]
    #[cfg(target_os = "macos")]
    fn positions_of_different_monitors_become_comparable() {
        // The pointer on the 1x monitor, multiplied by the 2x of the primary one.
        let pointer = DesktopPoint::from_physical(PhysicalPosition::new(16.0, -2422.0), 2.0);
        assert_eq!(pointer, DesktopPoint { x: 8.0, y: -1211.0 });
    }

    #[test]
    fn centered() {
        let top_left = above().at_fraction(LogicalSize::new(560.0, 415.0), 0.5, 1.0);
        assert_eq!(top_left, DesktopPoint { x: 480.0, y: -415.0 });
    }
}
