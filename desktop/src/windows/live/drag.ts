import { getCurrentWindow } from "@tauri-apps/api/window"

import { live } from "@/lib/ipc"
import { isMac } from "@/lib/theme"

export type Edges = Parameters<ReturnType<typeof getCurrentWindow>["startResizeDragging"]>[0]

/**
 * The pointer went down on `element`: from now on it drags these edges of the window, or all of
 * the window without any. On macOS the backend looks where the pointer is (window.rs says why);
 * the page only says when it moved.
 */
export function startDrag(event: PointerEvent, element: Element, edges?: Edges) {
  if (!isMac) {
    const window = getCurrentWindow()
    const started = edges ? window.startResizeDragging(edges) : window.startDragging()
    started.catch(console.error)
    return
  }
  let frame = 0
  const onMove = () => {
    cancelAnimationFrame(frame)
    frame = requestAnimationFrame(() => live.drag(edges ?? "", false).catch(console.error))
  }
  element.setPointerCapture(event.pointerId)
  live.drag(edges ?? "", true).catch(console.error)
  element.addEventListener("pointermove", onMove)
  element.addEventListener("lostpointercapture", () => element.removeEventListener("pointermove", onMove), { once: true })
}
