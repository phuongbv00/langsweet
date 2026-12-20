import { createContext, useContext } from "react"

/** Why the Profiles tab was opened from a feature tab: to add a profile for that feature. */
export type ProfilesIntent = { newProfileFor: string } | null

export type SettingsNav = {
  /** Shows the tab `id` (e.g. "profiles"), optionally with an intent for it. */
  go: (id: string, intent?: ProfilesIntent) => void
  intent: ProfilesIntent
}

export const SettingsNavContext = createContext<SettingsNav>({ go: () => {}, intent: null })

export function useSettingsNav() {
  return useContext(SettingsNavContext)
}
