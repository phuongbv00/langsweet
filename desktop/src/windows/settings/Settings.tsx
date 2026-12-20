import { getCurrentWindow } from "@tauri-apps/api/window"
import { openUrl } from "@tauri-apps/plugin-opener"
import { ArrowUpRight, KeyRound, Settings2, X } from "lucide-react"
import { useEffect, useState } from "react"

import { Button } from "@/components/ui/button"
import { WindowFrame } from "@/components/WindowFrame"
import { featureSettingsSections, type SettingsSection } from "@/features/registry"
import { cn } from "@/lib/utils"
import { useSettings } from "./context"
import { GeneralSettings } from "./GeneralSettings"
import { SettingsNavContext, type ProvidersIntent } from "./nav"
import { ProvidersSettings } from "./ProvidersSettings"

const groups: SettingsSection[][] = [
  [
    { id: "general", title: "General", icon: Settings2, Component: GeneralSettings },
    { id: "providers", title: "Providers", icon: KeyRound, Component: ProvidersSettings },
  ],
  featureSettingsSections,
]

export function Settings() {
  const { platform, settings } = useSettings()
  // No provider yet (first run): start where its key is entered.
  const [active, setActive] = useState(settings.profiles.length === 0 ? "providers" : groups[0][0].id)
  const [intent, setIntent] = useState<ProvidersIntent>(null)
  const go = (id: string, next: ProvidersIntent = null) => {
    setIntent(next)
    setActive(id)
  }
  const Current = groups.flat().find((s) => s.id === active)!.Component

  // The window is created hidden (app/windows.rs); show it once the real content is in the
  // page, so opening Settings never flashes an empty window. Not requestAnimationFrame:
  // WebKit does not run it while the window is hidden.
  useEffect(() => {
    const win = getCurrentWindow()
    win.show().then(() => win.setFocus()).catch(() => {})
  }, [])

  return (
    <SettingsNavContext.Provider value={{ go, intent }}>
      <WindowFrame fill>
        {/* Our own title bar, the same on every OS. */}
        <header data-tauri-drag-region className="flex h-12 shrink-0 items-center justify-between border-b pr-2.5 pl-5">
          <h1 data-tauri-drag-region className="text-[15px] font-semibold">
            Settings
          </h1>
          <Button variant="ghost" size="icon-sm" aria-label="Close" onClick={() => getCurrentWindow().close()}>
            <X />
          </Button>
        </header>

        <div className="flex min-h-0 flex-1">
          <nav className="flex w-52 shrink-0 flex-col border-r p-3">
            {groups.map((group, i) => (
              <div key={i} className={cn("flex flex-col gap-0.5", i > 0 && "mt-3 border-t pt-3")}>
                {group.map(({ id, title, icon: Icon }) => (
                  <button
                    key={id}
                    onClick={() => go(id)}
                    className={cn(
                      "flex h-9 items-center gap-3 rounded-lg px-3 text-left text-sm transition-colors",
                      "[&_svg]:size-4 [&_svg]:shrink-0",
                      id === active ? "bg-accent font-medium text-accent-foreground" : "hover:bg-accent/60",
                    )}
                  >
                    <Icon /> {title}
                  </button>
                ))}
              </div>
            ))}
            <div className="flex-1" />
            <button
              onClick={() => openUrl("https://github.com/phuongbv00/langsweet")}
              title="Open the GitHub repository"
              className="flex h-9 items-center justify-between rounded-lg px-3 text-sm text-muted-foreground hover:bg-accent/60 hover:text-foreground"
            >
              <span>
                LangSweet <span className="tabular-nums">v{platform.version}</span>
              </span>
              <ArrowUpRight className="size-4" />
            </button>
          </nav>

          <main key={active} className="min-h-0 flex-1 overflow-y-auto px-7 py-5">
            <div className="flex flex-col gap-8">
              <Current />
            </div>
          </main>
        </div>
      </WindowFrame>
    </SettingsNavContext.Provider>
  )
}
