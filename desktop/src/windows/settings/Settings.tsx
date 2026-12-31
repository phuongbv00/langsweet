import { getCurrentWindow } from "@tauri-apps/api/window"
import { Download, KeyRound, Settings2, X } from "lucide-react"
import { useEffect, useState } from "react"

import { Button } from "@/components/ui/button"
import { Spinner } from "@/components/ui/spinner"
import { Logo } from "@/components/Logo"
import { WindowFrame } from "@/components/WindowFrame"
import { featureSettingsSections, type SettingsSection } from "@/features/registry"
import { cn } from "@/lib/utils"
import { app, updater } from "@/lib/ipc"
import { useSettings } from "./context"
import { GeneralSettings } from "./GeneralSettings"
import { ProvidersSettings } from "./ProvidersSettings"
import { useUpdateView } from "./UpdatesSection"

const groups: SettingsSection[][] = [
  [
    { id: "general", title: "General", icon: Settings2, Component: GeneralSettings },
    { id: "providers", title: "AI Service", icon: KeyRound, Component: ProvidersSettings },
  ],
  featureSettingsSections,
]

const tabId = (id: string) => groups.flat().find((s) => s.id === id)?.id

export function Settings() {
  const { settings } = useSettings()
  // The tab the window was opened on (#id); with no provider yet, the one where it is added.
  const [active, setActive] = useState(
    () => tabId(window.location.hash.slice(1)) ?? (settings.profiles.length === 0 ? "providers" : groups[0][0].id),
  )
  const Current = groups.flat().find((s) => s.id === active)!.Component

  useEffect(() => {
    const unlisten = app.onSettingsTab((tab) => setActive((current) => tabId(tab) ?? current))
    return () => {
      unlisten.then((f) => f())
    }
  }, [])

  // The window is created hidden (app/windows.rs); show it once the real content is in the
  // page, so opening Settings never flashes an empty window. Not requestAnimationFrame:
  // WebKit does not run it while the window is hidden.
  useEffect(() => {
    const win = getCurrentWindow()
    win.show().then(() => win.setFocus()).catch(() => {})
  }, [])

  return (
    <WindowFrame fill>
      {/* Our own title bar, the same on every OS. */}
      <header data-tauri-drag-region className="flex h-12 shrink-0 items-center justify-between border-b pr-2.5 pl-5">
        <h1 data-tauri-drag-region className="flex items-center gap-2.5 text-[15px] font-semibold">
          <Logo className="pointer-events-none h-5.5" />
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
                  onClick={() => setActive(id)}
                  className={cn(
                    "flex h-9 items-center gap-3 rounded-lg px-3 text-left text-sm transition-colors",
                    "[&_svg]:size-4 [&_svg]:shrink-0",
                    id === active ? "bg-accent font-semibold text-accent-foreground" : "hover:bg-accent/60",
                  )}
                >
                  <Icon /> {title}
                </button>
              ))}
            </div>
          ))}
          <div className="flex-1" />
          <VersionLabel onShowError={() => setActive("general")} />
        </nav>

        <main key={active} className="min-h-0 flex-1 overflow-y-auto px-7 py-5">
          <div className="flex flex-col gap-8">
            <Current />
          </div>
        </main>
      </div>
    </WindowFrame>
  )
}

/** The product name and version, with a button to install a new version once one is found. */
function VersionLabel({ onShowError }: { onShowError: () => void }) {
  const { platform } = useSettings()
  const view = useUpdateView()
  const busy = view?.status === "downloading" || view?.status === "checking"
  // After a failed install, General → Updates has the reason and the button to try again.
  const failed = view?.status === "error"
  const label =
    view?.status === "downloading"
      ? `Downloading LangSweet ${view.version}…`
      : failed
        ? "The update failed. Show details"
        : `Update to LangSweet ${view?.version} and restart`

  return (
    <div className="flex h-9 items-center justify-between pr-1 pl-3 text-sm text-muted-foreground">
      <span>
        LangSweet <span className="tabular-nums">v{platform.version}</span>
      </span>
      {view?.version && (
        <Button
          size="icon-sm"
          className="rounded-full bg-highlight text-highlight-foreground hover:bg-highlight/80"
          title={label}
          aria-label={label}
          disabled={busy}
          onClick={() => (failed ? onShowError() : updater.install())}
        >
          {busy ? <Spinner /> : <Download />}
        </Button>
      )}
    </div>
  )
}
