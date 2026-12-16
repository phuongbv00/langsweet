use std::time::Duration;

use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, VK_CONTROL, VK_LWIN, VK_MENU, VK_RWIN, VK_SHIFT,
};

pub fn read() -> Option<String> {
    // The hotkey's modifiers (e.g. Alt) may still be down: Ctrl+C would become Ctrl+Alt+C.
    wait_for_modifiers_released(Duration::from_millis(600));
    super::read_via_copy(super::press_ctrl_c)
}

pub(in crate::features::selection) fn wait_for_modifiers_released(timeout: Duration) {
    let step = Duration::from_millis(10);
    let mut waited = Duration::ZERO;
    while waited < timeout {
        let held = [VK_MENU, VK_CONTROL, VK_SHIFT, VK_LWIN, VK_RWIN]
            .iter()
            .any(|&vk| unsafe { GetAsyncKeyState(vk as i32) } as u16 & 0x8000 != 0);
        if !held {
            return;
        }
        std::thread::sleep(step);
        waited += step;
    }
}
