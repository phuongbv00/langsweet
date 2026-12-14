import { app, type ThemePreference } from "@/lib/ipc"

const CACHE_KEY = "qtranslate.theme"
const systemDark = window.matchMedia("(prefers-color-scheme: dark)")
let preference: ThemePreference = readCache()

function readCache(): ThemePreference {
  const cached = localStorage.getItem(CACHE_KEY)
  return cached === "light" || cached === "dark" ? cached : "system"
}

function apply() {
  const dark = preference === "dark" || (preference === "system" && systemDark.matches)
  document.documentElement.classList.toggle("dark", dark)
}

function setPreference(next: ThemePreference) {
  preference = next
  localStorage.setItem(CACHE_KEY, next)
  apply()
}

/**
 * Applies the user's Light / Dark / System choice (shadcn's `.dark` class) and keeps it in
 * step with the setting and, for System, with the OS appearance. The last choice is cached
 * in localStorage so a window opens in the right theme before the settings have loaded.
 */
export function syncTheme() {
  apply()
  systemDark.addEventListener("change", apply)
  app.getSettings().then((s) => setPreference(s.general.theme)).catch(() => {})
  app.onSettingsChanged((s) => setPreference(s.general.theme))
}

export const isMac = navigator.userAgent.includes("Mac")
