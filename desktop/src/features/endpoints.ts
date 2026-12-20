// Every feature's LLM endpoint, for the shared parts of Settings ("copy from…", key usage).
// Mirrors `FeatureSettings::endpoints` in src-tauri/src/app/settings.rs. Each feature owns its
// endpoint: nothing here links two features, a copy is a one-off.

import type { LlmEndpoint, Settings } from "@/lib/ipc"

export type FeatureEndpoint = {
  id: string
  title: string
  /** The endpoint inside `settings` (or inside a draft, to change it in place). */
  get: (settings: Settings) => LlmEndpoint
}

export const featureEndpoints: FeatureEndpoint[] = [
  { id: "selection", title: "Selection", get: (s) => s.features.selection.endpoint },
  { id: "screenshot", title: "Screenshot", get: (s) => s.features.screenshot.endpoint },
]
