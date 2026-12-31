import { LogicalSize } from "@tauri-apps/api/dpi"
import { getCurrentWindow } from "@tauri-apps/api/window"
import type { PointerEvent } from "react"

import { isMac } from "@/lib/theme"
import { cn } from "@/lib/utils"

type Direction = Parameters<ReturnType<typeof getCurrentWindow>["startResizeDragging"]>[0]

/** Smallest window, in px. Keep in sync with the window's minimum size in src-tauri. */
const MIN_WIDTH = 380
const MIN_HEIGHT = 200

// Along the visible panel, FRAME_INSET (12px) inside the window, reaching 2px into it.
const HANDLES: [Direction, string][] = [
  ["North", "inset-x-6 top-1.5 h-2 cursor-ns-resize"],
  ["West", "inset-y-6 left-1.5 w-2 cursor-ew-resize"],
  ["East", "inset-y-6 right-1.5 w-2 cursor-ew-resize"],
  ["South", "inset-x-6 bottom-1.5 h-2 cursor-ns-resize"],
  ["NorthWest", "top-1.5 left-1.5 size-3.5 cursor-nwse-resize"],
  ["NorthEast", "top-1.5 right-1.5 size-3.5 cursor-nesw-resize"],
  ["SouthWest", "bottom-1.5 left-1.5 size-3.5 cursor-nesw-resize"],
  ["SouthEast", "right-1.5 bottom-1.5 size-3.5 cursor-nwse-resize"],
]

/** On macOS the page resizes the window itself, so only the edges that leave its position alone. */
const MAC_HANDLES: Direction[] = ["East", "South", "SouthEast"]

/** The edges and corners of a frameless window, to drag it to another size. */
export function ResizeHandles() {
  return HANDLES.filter(([direction]) => !isMac || MAC_HANDLES.includes(direction)).map(([direction, className]) => (
    <div
      key={direction}
      className={cn("fixed z-40 touch-none", className)}
      onPointerDown={(event) => {
        if (event.button !== 0) return
        event.preventDefault()
        if (isMac) resizeFromPage(event, direction)
        else getCurrentWindow().startResizeDragging(direction).catch(console.error)
      }}
    />
  ))
}

/** `startResizeDragging` does nothing on macOS (tao does not support it there). */
function resizeFromPage(event: PointerEvent<HTMLDivElement>, direction: Direction) {
  const handle = event.currentTarget
  const start = { x: event.screenX, y: event.screenY, width: window.innerWidth, height: window.innerHeight }
  let frame = 0
  const onMove = (move: globalThis.PointerEvent) => {
    const width = direction === "South" ? start.width : start.width + move.screenX - start.x
    const height = direction === "East" ? start.height : start.height + move.screenY - start.y
    cancelAnimationFrame(frame)
    frame = requestAnimationFrame(() => {
      const size = new LogicalSize(Math.max(MIN_WIDTH, width), Math.max(MIN_HEIGHT, height))
      getCurrentWindow().setSize(size).catch(console.error)
    })
  }
  handle.setPointerCapture(event.pointerId)
  handle.addEventListener("pointermove", onMove)
  handle.addEventListener("lostpointercapture", () => handle.removeEventListener("pointermove", onMove), { once: true })
}
