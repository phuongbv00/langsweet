//! Reads the text the user has selected in the frontmost app.
//!
//! - macOS: Accessibility (`AXSelectedText`), else ⌘C with the pasteboard restored.
//! - Windows: Ctrl+C with the clipboard restored.
//! - Linux: the PRIMARY selection (no clipboard involved), else Ctrl+C.
//!
//! Blocking (it may wait for the target app to copy): call it off the main thread.

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
pub(super) mod macos;
#[cfg(target_os = "windows")]
pub(super) mod windows;

#[derive(Debug, PartialEq, Eq)]
pub enum ReadError {
    /// macOS: qTranslate is not allowed to control the computer (Accessibility).
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    AccessibilityDenied,
}

/// The selected text, trimmed; `None` when nothing is selected.
pub fn read_selected_text() -> Result<Option<String>, ReadError> {
    #[cfg(target_os = "macos")]
    let text = macos::read()?;
    #[cfg(target_os = "windows")]
    let text = windows::read();
    #[cfg(target_os = "linux")]
    let text = linux::read();

    Ok(text.map(|t| t.trim().to_string()).filter(|t| !t.is_empty()))
}

/// Clipboard-based fallback for Windows and Linux: empty the clipboard, ask the
/// frontmost app to copy, wait up to ~400 ms for text, then put the old contents back.
#[cfg(not(target_os = "macos"))]
fn read_via_copy(send_copy: impl FnOnce()) -> Option<String> {
    use std::time::Duration;

    let mut clipboard = arboard::Clipboard::new().ok()?;
    let saved = SavedClipboard::take(&mut clipboard);
    let _ = clipboard.clear();

    send_copy();

    let mut text = None;
    for _ in 0..40 {
        std::thread::sleep(Duration::from_millis(10));
        if let Ok(copied) = clipboard.get_text()
            && !copied.is_empty()
        {
            text = Some(copied);
            break;
        }
    }

    saved.restore(&mut clipboard);
    text
}

/// What the clipboard held before we borrowed it (text, else an image).
#[cfg(not(target_os = "macos"))]
pub(super) struct SavedClipboard {
    text: Option<String>,
    image: Option<arboard::ImageData<'static>>,
}

#[cfg(not(target_os = "macos"))]
impl SavedClipboard {
    pub(super) fn take(clipboard: &mut arboard::Clipboard) -> Self {
        let text = clipboard.get_text().ok();
        let image = if text.is_none() { clipboard.get_image().ok() } else { None };
        Self { text, image }
    }

    pub(super) fn restore(self, clipboard: &mut arboard::Clipboard) {
        let _ = match (self.text, self.image) {
            (Some(previous), _) => clipboard.set_text(previous),
            (None, Some(image)) => clipboard.set_image(image),
            (None, None) => clipboard.clear(),
        };
    }
}

/// Presses Ctrl+C with enigo.
#[cfg(not(target_os = "macos"))]
fn press_ctrl_c() {
    press_ctrl('c');
}

/// Presses Ctrl + a letter key with enigo.
#[cfg(not(target_os = "macos"))]
pub(super) fn press_ctrl(letter: char) {
    use enigo::{Direction, Enigo, Key, Keyboard, Settings};

    #[cfg(target_os = "windows")]
    let key = if letter == 'v' { Key::V } else { Key::C };
    #[cfg(not(target_os = "windows"))]
    let key = Key::Unicode(letter);

    let Ok(mut enigo) = Enigo::new(&Settings::default()) else {
        log::warn!("could not create a keyboard simulator");
        return;
    };
    let _ = enigo.key(Key::Control, Direction::Press);
    let _ = enigo.key(key, Direction::Click);
    let _ = enigo.key(Key::Control, Direction::Release);
}
