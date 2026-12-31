// Every feature's model choice, for the model list in the Providers tab.
// Mirrors `FeatureSettings::llm_choices` in src-tauri/src/app/settings.rs.

import type { LlmChoice, PlatformInfo, Settings } from "@/lib/ipc"

export type FeatureLlm = {
  id: string
  title: string
  /** The only systems it runs on, if not all. */
  os?: PlatformInfo["os"][]
  /** The choice inside `settings` (or inside a draft, to change it in place). */
  get: (settings: Settings) => LlmChoice
}

export const featureLlms: FeatureLlm[] = [
  { id: "selection", title: "Selection", get: (s) => s.features.selection.llm },
  { id: "screenshot", title: "Screenshot", os: ["macos"], get: (s) => s.features.screenshot.llm },
  { id: "live", title: "Live", os: ["macos"], get: (s) => s.features.live.llm },
]
