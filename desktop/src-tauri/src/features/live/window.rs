//! The popup, and the window with the saved transcripts.
//!
//! The popup is created hidden at startup; it stays where the user puts it, also the next time,
//! above other windows, and does not close when another app is clicked.

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, LogicalSize, Manager};

use super::transcripts::TranscriptId;
use crate::app::windows::{self, DesktopPoint, FRAME_INSET, OverlayOptions};

pub const LABEL: &str = "live";
pub const TRANSCRIPTS_LABEL: &str = "transcripts";
/// Tells the open transcripts window which one to show.
const SELECT_EVENT: &str = "live://select";
/// The whole window.
const MIN_SIZE: LogicalSize<f64> = LogicalSize::new(300.0, 240.0);

pub fn create(app: &AppHandle) -> tauri::Result<()> {
    let window = windows::create_overlay(app, OverlayOptions { label: LABEL, page: "live.html", width: 360.0, height: 560.0 })?;
    window.set_resizable(true)?;
    window.set_min_size(Some(MIN_SIZE))
}

pub fn visible(app: &AppHandle) -> bool {
    app.get_webview_window(LABEL).is_some_and(|w| w.is_visible().unwrap_or(false))
}

/// Where the popup was, for the next launch.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
struct Placement {
    /// Top-left of the window, in desktop coordinates.
    x: f64,
    y: f64,
    /// Of the window, in logical pixels.
    width: f64,
    height: f64,
}

fn placement_path(app: &AppHandle) -> Option<std::path::PathBuf> {
    Some(app.path().app_local_data_dir().ok()?.join("live-window.json"))
}

fn placement(app: &AppHandle) -> Option<Placement> {
    let window = app.get_webview_window(LABEL)?;
    let size = windows::logical_size(&window)?;
    let DesktopPoint { x, y } = DesktopPoint::from_physical(window.outer_position().ok()?.cast(), window.scale_factor().ok()?);
    Some(Placement { x, y, width: size.width, height: size.height })
}

/// Keeps where the popup is and how large.
pub fn remember(app: &AppHandle) {
    let Some(path) = placement_path(app) else { return };
    let Some(json) = placement(app).filter(|_| visible(app)).and_then(|p| serde_json::to_vec(&p).ok()) else { return };
    if let Err(error) = path.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::write(&path, json)) {
        log::warn!("could not remember the live popup's place: {error}");
    }
}

/// Shows it where it was. If it never was anywhere, or that monitor is gone, it goes to the
/// right side of the screen with the pointer, beside what is being watched.
pub fn show(app: &AppHandle, first: bool) {
    let Some(window) = app.get_webview_window(LABEL) else { return };
    let before = if first {
        placement_path(app).and_then(|path| serde_json::from_slice::<Placement>(&std::fs::read(path).ok()?).ok())
    } else {
        placement(app)
    };
    let center = |p: &Placement| DesktopPoint { x: p.x + p.width / 2.0, y: p.y + p.height / 2.0 };
    let screen = before.and_then(|p| windows::monitor_at(app, center(&p)));
    match (before, screen) {
        (Some(p), Some(screen)) => {
            let largest = screen.size();
            let size = LogicalSize::new(
                p.width.clamp(MIN_SIZE.width, largest.width.max(MIN_SIZE.width)),
                p.height.clamp(MIN_SIZE.height, largest.height.max(MIN_SIZE.height)),
            );
            if first {
                let _ = window.set_size(size);
            }
            windows::move_to(&window, screen.fit(DesktopPoint { x: p.x, y: p.y }, size, -FRAME_INSET));
        }
        _ => {
            if let Some(size) = windows::logical_size(&window)
                && let Some(screen) = windows::screen_at(app, windows::cursor(app))
            {
                let wanted = screen.at_fraction(size, 1.0, 0.5);
                windows::move_to(&window, screen.fit(wanted, size, 24.0 - FRAME_INSET));
            }
        }
    }
    let _ = window.show();
    let _ = window.set_focus();
}

pub fn hide(app: &AppHandle) {
    remember(app);
    if let Some(window) = app.get_webview_window(LABEL) {
        let _ = window.hide();
    }
}

/// Moving and resizing the popup with the pointer. macOS cannot resize a window without a frame,
/// and moves it from a wrong place when the page asks for it (`startDragging`): the event it looks
/// at is then no longer the click. The page cannot do it either: the pointer's place that it is
/// told moves along with the window.
#[cfg(target_os = "macos")]
pub mod drag {
    use std::sync::Mutex;

    use objc2::rc::Retained;
    use objc2_app_kit::{NSEvent, NSWindow};
    use objc2_foundation::{NSPoint, NSRect, NSSize};
    use tauri::{AppHandle, Manager};

    /// The window and the pointer when it was grabbed. y goes up.
    static START: Mutex<Option<(NSRect, NSPoint)>> = Mutex::new(None);

    fn window(app: &AppHandle) -> Option<Retained<NSWindow>> {
        let window = app.get_webview_window(super::LABEL)?.ns_window().ok()?;
        // SAFETY: a pointer to the NSWindow of a window that exists, used on the main thread.
        unsafe { Retained::retain(window.cast()) }
    }

    /// Call it on the main thread.
    pub fn start(app: &AppHandle) {
        *START.lock().unwrap() = window(app).map(|window| (window.frame(), NSEvent::mouseLocation()));
    }

    /// The pointer moved. `edges` is e.g. "North" or "SouthWest", or empty to move the window.
    /// Call it on the main thread.
    pub fn to(app: &AppHandle, edges: &str) {
        if let (Some(window), Some((frame, grabbed))) = (window(app), *START.lock().unwrap()) {
            window.setFrame_display(dragged(frame, grabbed, NSEvent::mouseLocation(), edges), true);
        }
    }

    /// The edges that are not dragged stay where they are.
    fn dragged(frame: NSRect, grabbed: NSPoint, pointer: NSPoint, edges: &str) -> NSRect {
        let (dx, dy) = (pointer.x - grabbed.x, pointer.y - grabbed.y);
        if edges.is_empty() {
            return NSRect::new(NSPoint::new(frame.origin.x + dx, frame.origin.y + dy), frame.size);
        }
        let side = |low: &str, high: &str, by: f64| match () {
            () if edges.contains(high) => by,
            () if edges.contains(low) => -by,
            () => 0.0,
        };
        let width = (frame.size.width + side("West", "East", dx)).max(super::MIN_SIZE.width);
        let height = (frame.size.height + side("South", "North", dy)).max(super::MIN_SIZE.height);
        let x = if edges.contains("West") { frame.origin.x + frame.size.width - width } else { frame.origin.x };
        let y = if edges.contains("South") { frame.origin.y + frame.size.height - height } else { frame.origin.y };
        NSRect::new(NSPoint::new(x, y), NSSize::new(width, height))
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn only_the_dragged_edges_move() {
            let rect = |x, y, width, height| NSRect::new(NSPoint::new(x, y), NSSize::new(width, height));
            let frame = rect(100.0, 100.0, 400.0, 500.0);
            let drag = |x, y, edges| dragged(frame, NSPoint::new(0.0, 0.0), NSPoint::new(x, y), edges);
            assert_eq!(drag(30.0, 9.0, ""), rect(130.0, 109.0, 400.0, 500.0));
            assert_eq!(drag(30.0, 9.0, "West"), rect(130.0, 100.0, 370.0, 500.0));
            assert_eq!(drag(-30.0, 20.0, "NorthWest"), rect(70.0, 100.0, 430.0, 520.0));
            assert_eq!(drag(30.0, 20.0, "SouthEast"), rect(100.0, 120.0, 430.0, 480.0));
            // Not smaller than the smallest: the other edges still stay.
            assert_eq!(drag(900.0, 900.0, "SouthWest"), rect(200.0, 360.0, 300.0, 240.0));
        }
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
    windows::open_page(app, TRANSCRIPTS_LABEL, "LangSweet Records", page, 880.0, 620.0);
}
