import { createContext, useContext } from "react"

import type { ProviderType } from "./profiles"

/** Why the Providers tab was opened from a feature tab: to enter the key of `provider`. */
export type ProvidersIntent = { provider: ProviderType; from: string } | null

export type SettingsNav = {
  /** Shows the tab `id` (e.g. "providers"), optionally with an intent for it. */
  go: (id: string, intent?: ProvidersIntent) => void
  intent: ProvidersIntent
}

export const SettingsNavContext = createContext<SettingsNav>({ go: () => {}, intent: null })

export function useSettingsNav() {
  return useContext(SettingsNavContext)
}
