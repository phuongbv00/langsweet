import { createContext, useCallback, useContext, useEffect, useRef, useState, type ReactNode } from "react"

import { app, type Catalog, type PlatformInfo, type Settings } from "@/lib/ipc"

type SettingsContextValue = {
  settings: Settings
  catalog: Catalog
  platform: PlatformInfo
  /** Applies a change immediately in the UI and persists it. */
  update: (change: (draft: Settings) => void) => void
  /** Same, but persisted after a short pause (for text fields). */
  updateDebounced: (change: (draft: Settings) => void) => void
}

const SettingsContext = createContext<SettingsContextValue | null>(null)

export function useSettings() {
  const value = useContext(SettingsContext)
  if (!value) throw new Error("useSettings outside SettingsProvider")
  return value
}

export function SettingsProvider({ children }: { children: ReactNode }) {
  const [settings, setSettings] = useState<Settings | null>(null)
  const [catalog, setCatalog] = useState<Catalog | null>(null)
  const [platform, setPlatform] = useState<PlatformInfo | null>(null)
  const latest = useRef<Settings | null>(null)
  const timer = useRef<number | undefined>(undefined)

  useEffect(() => {
    Promise.all([app.getSettings(), app.catalog(), app.platform()]).then(([s, c, p]) => {
      latest.current = s
      setSettings(s)
      setCatalog(c)
      setPlatform(p)
    })
    const unlisten = app.onSettingsChanged((s) => {
      latest.current = s
      setSettings(s)
    })
    // Accessibility can be granted while the window is open.
    const poll = window.setInterval(() => app.platform().then(setPlatform), 2000)
    return () => {
      unlisten.then((f) => f())
      window.clearInterval(poll)
    }
  }, [])

  const apply = useCallback((change: (draft: Settings) => void, persist: "now" | "later") => {
    if (!latest.current) return
    const next = structuredClone(latest.current)
    change(next)
    latest.current = next
    setSettings(next)
    window.clearTimeout(timer.current)
    const save = () => app.updateSettings(latest.current!).catch((e) => console.error(e))
    if (persist === "now") save()
    else timer.current = window.setTimeout(save, 400)
  }, [])

  if (!settings || !catalog || !platform) return null
  return (
    <SettingsContext.Provider
      value={{
        settings,
        catalog,
        platform,
        update: (change) => apply(change, "now"),
        updateDebounced: (change) => apply(change, "later"),
      }}
    >
      {children}
    </SettingsContext.Provider>
  )
}
