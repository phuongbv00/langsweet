use std::ptr;
use std::time::Duration;

use accessibility_sys::{
    AXUIElementCopyAttributeValue, AXUIElementCreateSystemWide, AXUIElementGetTypeID, AXUIElementIsAttributeSettable,
    AXUIElementRef, AXUIElementSetMessagingTimeout, kAXErrorSuccess, kAXFocusedUIElementAttribute, kAXSelectedTextAttribute,
    kAXValueAttribute,
};
use core_foundation::base::{CFRelease, CFType, CFTypeRef, TCFType};
use core_foundation::string::CFString;
use core_graphics::event::{CGEvent, CGEventFlags, CGEventTapLocation};
use core_graphics::event_source::{CGEventSource, CGEventSourceStateID};
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_app_kit::{NSPasteboard, NSPasteboardItem, NSPasteboardTypeString, NSPasteboardWriting};
use objc2_foundation::{NSArray, NSData, NSString};

use super::ReadError;

/// The selected text, and whether it surely can be edited.
pub fn read() -> Result<(Option<String>, bool), ReadError> {
    if !crate::app::accessibility_trusted() {
        return Err(ReadError::AccessibilityDenied);
    }
    if let Some((text, editable)) = read_via_accessibility()
        && !text.trim().is_empty()
    {
        return Ok((Some(text), editable));
    }
    Ok((read_via_copy(), false))
}

/// Fast path: ask the focused UI element for its selected text.
fn read_via_accessibility() -> Option<(String, bool)> {
    unsafe {
        let system = AXUIElementCreateSystemWide();
        if system.is_null() {
            return None;
        }
        // Don't hang on an unresponsive app.
        AXUIElementSetMessagingTimeout(system, 0.5);

        let mut focused: CFTypeRef = ptr::null();
        let attribute = CFString::from_static_string(kAXFocusedUIElementAttribute);
        let status = AXUIElementCopyAttributeValue(system, attribute.as_concrete_TypeRef(), &mut focused);
        CFRelease(system as CFTypeRef);
        if status != kAXErrorSuccess || focused.is_null() {
            return None;
        }
        let focused = CFType::wrap_under_create_rule(focused);
        if focused.type_of() != AXUIElementGetTypeID() {
            return None;
        }

        let mut selected: CFTypeRef = ptr::null();
        let attribute = CFString::from_static_string(kAXSelectedTextAttribute);
        let status = AXUIElementCopyAttributeValue(
            focused.as_CFTypeRef() as AXUIElementRef,
            attribute.as_concrete_TypeRef(),
            &mut selected,
        );
        if status != kAXErrorSuccess || selected.is_null() {
            return None;
        }
        let text = CFType::wrap_under_create_rule(selected).downcast::<CFString>()?.to_string();
        // Both: a terminal's text can be selected, but its content not set.
        let editable = [kAXSelectedTextAttribute, kAXValueAttribute].into_iter().all(|name| {
            let mut settable = 0;
            let attribute = CFString::from_static_string(name);
            let element = focused.as_CFTypeRef() as AXUIElementRef;
            let status = AXUIElementIsAttributeSettable(element, attribute.as_concrete_TypeRef(), &mut settable);
            status == kAXErrorSuccess && settable != 0
        });
        Some((text, editable))
    }
}

/// Fallback for apps without AX text support (Chrome, Electron…): send ⌘C, read the
/// pasteboard, then restore every item and type that was there before.
fn read_via_copy() -> Option<String> {
    let pasteboard = NSPasteboard::generalPasteboard();
    let saved = snapshot(&pasteboard);
    let before = pasteboard.changeCount();

    post_command_key(KEY_C);

    for _ in 0..40 {
        if pasteboard.changeCount() != before {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    if pasteboard.changeCount() == before {
        return None;
    }

    let text = unsafe { pasteboard.stringForType(NSPasteboardTypeString) }.map(|s| s.to_string());
    restore(&pasteboard, saved);
    text
}

pub(in crate::features::selection) const KEY_C: u16 = 8; // kVK_ANSI_C
pub(in crate::features::selection) const KEY_V: u16 = 9; // kVK_ANSI_V

/// Presses ⌘ + `key` (a virtual key code) in the frontmost app.
pub(in crate::features::selection) fn post_command_key(key: u16) {
    let Ok(source) = CGEventSource::new(CGEventSourceStateID::CombinedSessionState) else { return };
    for key_down in [true, false] {
        if let Ok(event) = CGEvent::new_keyboard_event(source.clone(), key, key_down) {
            // Set the flags explicitly so a still-held hotkey modifier (e.g. ⌥) doesn't leak in.
            event.set_flags(CGEventFlags::CGEventFlagCommand);
            event.post(CGEventTapLocation::HID);
        }
    }
}

pub(in crate::features::selection) type Snapshot = Vec<Vec<(Retained<NSString>, Retained<NSData>)>>;

pub(in crate::features::selection) fn snapshot(pasteboard: &NSPasteboard) -> Snapshot {
    let Some(items) = pasteboard.pasteboardItems() else { return Vec::new() };
    items
        .iter()
        .map(|item| {
            item.types()
                .iter()
                .filter_map(|kind| item.dataForType(&kind).map(|data| (kind.clone(), data)))
                .collect()
        })
        .collect()
}

pub(in crate::features::selection) fn restore(pasteboard: &NSPasteboard, snapshot: Snapshot) {
    pasteboard.clearContents();
    if snapshot.is_empty() {
        return;
    }
    let items: Vec<Retained<ProtocolObject<dyn NSPasteboardWriting>>> = snapshot
        .into_iter()
        .map(|entries| {
            let item = NSPasteboardItem::new();
            for (kind, data) in entries {
                item.setData_forType(&data, &kind);
            }
            ProtocolObject::from_retained(item)
        })
        .collect();
    pasteboard.writeObjects(&NSArray::from_retained_slice(&items));
}
