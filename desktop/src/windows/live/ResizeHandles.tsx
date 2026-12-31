import { cn } from "@/lib/utils"

import { type Edges, startDrag } from "./drag"

// Along the visible panel, FRAME_INSET (12px) inside the window, on both sides of its edge. Only
// a little into it on the right, where the scroll bar is.
const HANDLES: [Edges, string][] = [
  ["North", "inset-x-6 top-1 h-3.5 cursor-ns-resize"],
  ["West", "inset-y-6 left-1 w-3.5 cursor-ew-resize"],
  ["East", "inset-y-6 right-0.5 w-3 cursor-ew-resize"],
  ["South", "inset-x-6 bottom-1 h-3.5 cursor-ns-resize"],
  ["NorthWest", "top-1 left-1 size-5 cursor-nwse-resize"],
  ["NorthEast", "top-1 right-1 size-5 cursor-nesw-resize"],
  ["SouthWest", "bottom-1 left-1 size-5 cursor-nesw-resize"],
  ["SouthEast", "right-1 bottom-1 size-5 cursor-nwse-resize"],
]

/** The edges and corners of a frameless window, to drag it to another size. */
export function ResizeHandles() {
  return HANDLES.map(([edges, className]) => (
    <div
      key={edges}
      className={cn("fixed z-40 touch-none", className)}
      onPointerDown={(event) => {
        if (event.button !== 0) return
        event.preventDefault()
        startDrag(event.nativeEvent, event.currentTarget, edges)
      }}
    />
  ))
}
