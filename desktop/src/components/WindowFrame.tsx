import type { ReactNode, Ref } from "react"

import { cn } from "@/lib/utils"

/** Transparent margin around the panel, in px. Keep in sync with `FRAME_INSET` in
 * src-tauri/src/app/windows.rs. */
export const FRAME_INSET = 12

/**
 * The visible panel of a frameless window: background, border, rounded corners and shadow
 * are drawn here rather than by the OS, so every platform looks the same.
 */
export function WindowFrame({
  children,
  className,
  radius = 14,
  ref,
  fill = false,
  tabIndex,
}: {
  children: ReactNode
  className?: string
  radius?: number
  ref?: Ref<HTMLDivElement>
  /** Stretch to the window height (Settings) instead of following the content (popup). */
  fill?: boolean
  tabIndex?: number
}) {
  return (
    <div ref={ref} tabIndex={tabIndex} style={{ padding: FRAME_INSET }} className={cn("outline-none", fill && "h-screen")}>
      <div
        style={{ borderRadius: radius }}
        className={cn(
          "relative flex flex-col overflow-hidden border border-black/10 bg-background text-foreground",
          "shadow-[0_1px_2px_rgb(0_0_0/0.08),0_6px_20px_-4px_rgb(0_0_0/0.25)]",
          "dark:border-white/12 dark:shadow-[0_1px_2px_rgb(0_0_0/0.4),0_8px_24px_-4px_rgb(0_0_0/0.6)]",
          fill && "h-full",
          className,
        )}
      >
        {children}
      </div>
    </div>
  )
}
