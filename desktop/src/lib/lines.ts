import type { LiveLine } from "./ipc"

/** Whether to tell what the microphone heard from what the computer played: only if there is both. */
export const hasBothSources = (lines: LiveLine[]) =>
  lines.some((l) => l.heardFrom === "microphone") && lines.some((l) => l.heardFrom === "system")
