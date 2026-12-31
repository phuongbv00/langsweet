//! Puts the translation in place of the selected text, in the app it was read from.
//!
//! The popup has focus by then, so `capture_target()` notes the source app when the
//! translation starts, and `replace()` gives focus back to it, pastes the text with the
//! system shortcut and then restores the clipboard.
//!
//! - macOS: the frontmost app's pid; it is reactivated, then ⌘V.
//! - Windows: the foreground window; it is brought back to the front, then Ctrl+V.
//! - Linux: nothing to note; the window manager refocuses the previous window, then Ctrl+V.
//!
//! Blocking (it waits for focus and for the paste): call it off the main thread.

use std::time::Duration;

/// How long the target app gets to read the clipboard before it is restored.
const PASTE_GRACE: Duration = Duration::from_millis(350);

/// The app (or window) that had focus when the selection was read.
#[derive(Debug, Clone, Copy, Default)]
pub struct Target {
    #[cfg(target_os = "macos")]
    pid: Option<i32>,
    #[cfg(target_os = "windows")]
    hwnd: usize,
}

/// Notes the focused app. Call it before the popup takes focus.
pub fn capture_target() -> Target {
    Target {
        #[cfg(target_os = "macos")]
        pid: macos::frontmost_pid(),
        #[cfg(target_os = "windows")]
        hwnd: windows::foreground_window(),
    }
}

/// Focuses `target` again and pastes `text` over its selection.
#[cfg(target_os = "macos")]
pub fn replace(target: Target, text: &str) -> Result<(), String> {
    macos::replace(target.pid, text)
}

/// Focuses `target` again and pastes `text` over its selection.
#[cfg(target_os = "windows")]
pub fn replace(target: Target, text: &str) -> Result<(), String> {
    windows::replace(target.hwnd, text)
}

/// Pastes `text` over the selection of the window that gets focus back.
#[cfg(target_os = "linux")]
pub fn replace(_target: Target, text: &str) -> Result<(), String> {
    // Give the window manager time to refocus the previous window.
    std::thread::sleep(Duration::from_millis(150));
    paste_with_arboard(text, || super::reader::press_ctrl('v'))
}

#[cfg(not(target_os = "macos"))]
fn paste_with_arboard(text: &str, send_paste: impl FnOnce()) -> Result<(), String> {
    use super::reader::SavedClipboard;

    let mut clipboard = arboard::Clipboard::new().map_err(|e| format!("Could not open the clipboard: {e}"))?;
    let saved = SavedClipboard::take(&mut clipboard);
    clipboard.set_text(text.to_string()).map_err(|e| format!("Could not write to the clipboard: {e}"))?;
    send_paste();
    std::thread::sleep(PASTE_GRACE);
    // Leave the clipboard alone if something else wrote to it meanwhile.
    if clipboard.get_text().ok().as_deref() == Some(text) {
        saved.restore(&mut clipboard);
    }
    Ok(())
}

#[cfg(target_os = "macos")]
mod macos {
    use std::time::{Duration, Instant};

    use objc2_app_kit::{NSApplicationActivationOptions, NSPasteboard, NSPasteboardTypeString, NSRunningApplication, NSWorkspace};
    use objc2_foundation::NSString;

    use super::PASTE_GRACE;
    use crate::features::selection::reader::macos::{KEY_V, post_command_key, restore, snapshot};

    pub fn frontmost_pid() -> Option<i32> {
        let app = NSWorkspace::sharedWorkspace().frontmostApplication()?;
        let pid = app.processIdentifier();
        (pid > 0 && pid != std::process::id() as i32).then_some(pid)
    }

    pub fn replace(pid: Option<i32>, text: &str) -> Result<(), String> {
        let pid = pid.ok_or("The app the text was selected in is not known.")?;
        let app = NSRunningApplication::runningApplicationWithProcessIdentifier(pid)
            .ok_or("The app the text was selected in has quit.")?;
        app.activateWithOptions(NSApplicationActivationOptions::empty());

        // Wait until it is really in front, or ⌘V would land in the wrong app.
        let deadline = Instant::now() + Duration::from_millis(800);
        while frontmost_pid() != Some(pid) {
            if Instant::now() > deadline {
                return Err("Could not switch back to the app the text was selected in.".into());
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        std::thread::sleep(Duration::from_millis(60));
        // The user may have gone to another app meanwhile.
        if frontmost_pid() != Some(pid) {
            return Err("Another app came to the front.".into());
        }

        let pasteboard = NSPasteboard::generalPasteboard();
        let saved = snapshot(&pasteboard);
        pasteboard.clearContents();
        if !pasteboard.setString_forType(&NSString::from_str(text), unsafe { NSPasteboardTypeString }) {
            restore(&pasteboard, saved);
            return Err("Could not write to the pasteboard.".into());
        }
        let ours = pasteboard.changeCount();

        post_command_key(KEY_V);
        std::thread::sleep(PASTE_GRACE);
        // Leave the pasteboard alone if something else wrote to it meanwhile.
        if pasteboard.changeCount() == ours {
            restore(&pasteboard, saved);
        }
        Ok(())
    }
}

#[cfg(target_os = "windows")]
mod windows {
    use std::time::Duration;

    use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, SetForegroundWindow};

    use crate::features::selection::reader::windows::wait_for_modifiers_released;

    pub fn foreground_window() -> usize {
        unsafe { GetForegroundWindow() as usize }
    }

    pub fn replace(hwnd: usize, text: &str) -> Result<(), String> {
        if hwnd == 0 {
            return Err("The window the text was selected in is not known.".into());
        }
        // We are in front (the popup has focus), so Windows lets us hand focus back.
        if unsafe { SetForegroundWindow(hwnd as _) } == 0 {
            return Err("Could not switch back to the window the text was selected in.".into());
        }
        std::thread::sleep(Duration::from_millis(100));
        // A held Ctrl/Alt from a keyboard shortcut would change Ctrl+V.
        wait_for_modifiers_released(Duration::from_millis(600));
        super::paste_with_arboard(text, || crate::features::selection::reader::press_ctrl('v'))
    }
}
