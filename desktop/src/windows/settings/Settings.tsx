import { KeyRound, Settings2 } from "lucide-react"

import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs"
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
    <Tabs defaultValue="general" className="flex h-screen flex-col gap-0">
      <div className="flex justify-center border-b px-6 py-3">
        <TabsList>
          {sections.map(({ id, title, icon: Icon }) => (
            <TabsTrigger key={id} value={id} className="px-3">
              <Icon /> {title}
            </TabsTrigger>
          ))}
        </TabsList>
      </div>
      <div className="flex-1 overflow-y-auto bg-muted/40 px-6 py-5">
        {sections.map(({ id, Component }) => (
          <TabsContent key={id} value={id}>
            <Component />
          </TabsContent>
        ))}
      </div>
    </Tabs>
  )
}
