use arboard::{GetExtLinux, LinuxClipboardKind};

pub fn read() -> Option<String> {
    // X11 and most Wayland compositors keep the current selection in PRIMARY.
    if let Ok(mut clipboard) = arboard::Clipboard::new()
        && let Ok(text) = clipboard.get().clipboard(LinuxClipboardKind::Primary).text()
        && !text.trim().is_empty()
    {
        return Some(text);
    }
    super::read_via_copy(super::press_ctrl_c)
}
