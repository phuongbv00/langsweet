import { getCurrentWindow } from "@tauri-apps/api/window"
import { KeyRound, Settings2, X } from "lucide-react"

import { Button } from "@/components/ui/button"
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs"
import { WindowFrame } from "@/components/WindowFrame"
import { featureSettingsSections, type SettingsSection } from "@/features/registry"
import { GeneralSettings } from "./GeneralSettings"
import { ProviderSettings } from "./ProviderSettings"

const sections: SettingsSection[] = [
  { id: "general", title: "General", icon: Settings2, Component: GeneralSettings },
  { id: "provider", title: "Provider", icon: KeyRound, Component: ProviderSettings },
  ...featureSettingsSections,
]

export function Settings() {
  return (
    <WindowFrame fill>
      <Tabs defaultValue="general" className="flex min-h-0 flex-1 flex-col gap-0">
        {/* Our own title bar, the same on every OS: drag anywhere on it, close on the right. */}
        <header data-tauri-drag-region className="flex shrink-0 flex-col gap-2.5 border-b px-4 pt-3 pb-3">
          <div data-tauri-drag-region className="flex h-7 items-center">
            <div className="size-7" />
            <h1 data-tauri-drag-region className="flex-1 text-center text-sm font-semibold">
              qTranslate Settings
            </h1>
            <Button
              variant="ghost"
              size="icon-sm"
              className="rounded-full text-muted-foreground"
              aria-label="Close"
              onClick={() => getCurrentWindow().close()}
            >
              <X />
            </Button>
          </div>
          <div data-tauri-drag-region className="flex justify-center">
            <TabsList>
              {sections.map(({ id, title, icon: Icon }) => (
                <TabsTrigger key={id} value={id} className="px-3">
                  <Icon /> {title}
                </TabsTrigger>
              ))}
            </TabsList>
          </div>
        </header>
        <div className="min-h-0 flex-1 overflow-y-auto bg-muted/40 px-6 py-5">
          {sections.map(({ id, Component }) => (
            <TabsContent key={id} value={id}>
              <Component />
            </TabsContent>
          ))}
        </div>
      </Tabs>
    </WindowFrame>
  )
}
