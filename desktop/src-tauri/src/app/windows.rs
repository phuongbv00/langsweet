//! Window helpers shared by features: the Settings window, and frameless floating
//! "overlay" windows (the translation popup; later, live subtitles).

use tauri::{
    AppHandle, Manager, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindow, WebviewWindowBuilder,
};

pub const SETTINGS_LABEL: &str = "settings";

pub fn open_settings(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(SETTINGS_LABEL) {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
        return;
    }
    let result = WebviewWindowBuilder::new(app, SETTINGS_LABEL, WebviewUrl::App("settings.html".into()))
        .title("qTranslate Settings")
        .inner_size(620.0, 580.0)
        .resizable(false)
        .maximizable(false)
        .minimizable(false)
        .center()
        .focused(true)
        .build();
    match result {
        Ok(window) => {
            let _ = window.set_focus();
        }
        Err(error) => log::error!("could not open Settings: {error}"),
    }
}

/// Whether the OS draws the overlay background (glass / vibrancy / Mica); otherwise the
/// page has to paint an opaque-ish one itself.
#[derive(Debug, Clone, Copy, Default)]
pub struct NativeBackdrop(pub bool);

pub struct OverlayOptions<'a> {
    pub label: &'a str,
    pub page: &'a str,
    pub width: f64,
    pub height: f64,
    pub corner_radius: f64,
}

/// A hidden, frameless, transparent, always-on-top window with a native backdrop.
/// Must be called on the main thread (the macOS effects require it).
pub fn create_overlay(app: &AppHandle, options: OverlayOptions) -> tauri::Result<(WebviewWindow, NativeBackdrop)> {
    let window = WebviewWindowBuilder::new(app, options.label, WebviewUrl::App(options.page.into()))
        .title("qTranslate")
        .inner_size(options.width, options.height)
        .decorations(false)
        .transparent(true)
        .always_on_top(true)
        .skip_taskbar(true)
        .resizable(false)
        .maximizable(false)
        .minimizable(false)
        .visible_on_all_workspaces(true)
        .shadow(true)
        .visible(false)
        .focused(false)
        .build()?;
    let backdrop = apply_backdrop(&window, options.corner_radius);
    Ok((window, NativeBackdrop(backdrop)))
}

#[allow(unused_variables)]
fn apply_backdrop(window: &WebviewWindow, radius: f64) -> bool {
    #[cfg(target_os = "macos")]
    {
        use window_vibrancy::{
            LiquidGlassOptions, NSVisualEffectMaterial, NSVisualEffectState, apply_liquid_glass, apply_vibrancy,
        };
        // Liquid Glass on macOS 26+, the popover material before that.
        if apply_liquid_glass(window, LiquidGlassOptions::default().radius(radius)).is_ok() {
            return true;
        }
        apply_vibrancy(window, NSVisualEffectMaterial::Popover, Some(NSVisualEffectState::Active), Some(radius)).is_ok()
    }
    #[cfg(target_os = "windows")]
    {
        use window_vibrancy::{apply_acrylic, apply_mica};
        apply_mica(window, None).is_ok() || apply_acrylic(window, Some((32, 32, 32, 96))).is_ok()
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        false
    }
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
