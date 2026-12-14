// Shortcuts are stored in tauri-plugin-global-shortcut syntax: modifiers + KeyboardEvent.code,
// e.g. "Alt+KeyT". Mirrors `display_accelerator` in src-tauri/src/features/selection/mod.rs.

import { isMac } from "@/lib/theme"

const MODIFIER_CODES = new Set([
  "AltLeft", "AltRight", "ControlLeft", "ControlRight", "ShiftLeft", "ShiftRight",
  "MetaLeft", "MetaRight", "OSLeft", "OSRight", "CapsLock", "Fn",
])

/** Builds an accelerator from a key press; null when it is only modifiers or has no Ctrl/Alt/Cmd. */
export function acceleratorFromEvent(event: KeyboardEvent): string | null {
  if (MODIFIER_CODES.has(event.code) || !event.code) return null
  if (!(event.ctrlKey || event.altKey || event.metaKey)) return null
  const parts: string[] = []
  if (event.ctrlKey) parts.push("Control")
  if (event.altKey) parts.push("Alt")
  if (event.shiftKey) parts.push("Shift")
  if (event.metaKey) parts.push("Super")
  parts.push(event.code)
  return parts.join("+")
}

export function displayAccelerator(accelerator: string): string {
  const parts = accelerator.split("+").map((part) => {
    switch (part.toLowerCase()) {
      case "alt":
      case "option":
        return isMac ? "⌥" : "Alt"
      case "ctrl":
      case "control":
        return isMac ? "⌃" : "Ctrl"
      case "shift":
        return isMac ? "⇧" : "Shift"
      case "super":
      case "cmd":
      case "command":
      case "meta":
        return isMac ? "⌘" : "Win"
      case "commandorcontrol":
      case "cmdorctrl":
        return isMac ? "⌘" : "Ctrl"
    }
    const key = part.replace(/^(Key|Digit)/, "")
    if (key === "Enter") return isMac ? "↩" : "Enter"
    if (key === "Tab") return isMac ? "⇥" : "Tab"
    if (key === "Space") return "Space"
    return key.length === 1 ? key.toUpperCase() : key
  })
  return parts.join(isMac ? "" : "+")
}
