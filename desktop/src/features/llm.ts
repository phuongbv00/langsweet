// Every feature's model choice, for the shared parts of Settings ("used by", the provider picker).
// Mirrors `FeatureSettings::llm_choices` in src-tauri/src/app/settings.rs.

import type { LlmChoice, Settings } from "@/lib/ipc"

export type FeatureLlm = {
  id: string
  title: string
  /** The choice inside `settings` (or inside a draft, to change it in place). */
  get: (settings: Settings) => LlmChoice
}

export const featureLlms: FeatureLlm[] = [
  { id: "selection", title: "Selection", get: (s) => s.features.selection.llm },
  { id: "screenshot", title: "Screenshot", get: (s) => s.features.screenshot.llm },
]
