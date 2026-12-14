import { disable, enable, isEnabled } from "@tauri-apps/plugin-autostart"
import { openUrl } from "@tauri-apps/plugin-opener"
import { CircleCheck, CircleX } from "lucide-react"
import { useEffect, useState } from "react"

import { Button } from "@/components/ui/button"
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@/components/ui/select"
import { Switch } from "@/components/ui/switch"
import { app } from "@/lib/ipc"
import { useSettings } from "./context"
import { Row, Section } from "./layout"

export function GeneralSettings() {
  const { settings, catalog, platform, update } = useSettings()
  const [launchAtLogin, setLaunchAtLogin] = useState<boolean | null>(null)

  useEffect(() => {
    isEnabled().then(setLaunchAtLogin).catch(() => setLaunchAtLogin(null))
  }, [])

  const toggleLaunchAtLogin = async (on: boolean) => {
    try {
      await (on ? enable() : disable())
      setLaunchAtLogin(await isEnabled())
    } catch (error) {
      console.error(error)
    }
  }

  return (
    <div className="flex flex-col gap-6">
      <Section
        title="Languages"
        footer="The source language is detected automatically. Text already in this language is translated into English (or Vietnamese if English is selected)."
      >
        <Row label="Translate into">
          <Select
            value={settings.general.primaryLanguage}
            onValueChange={(id) => update((s) => void (s.general.primaryLanguage = id))}
          >
            <SelectTrigger className="w-52">
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              {catalog.languages.map((language) => (
                <SelectItem key={language.id} value={language.id}>
                  {language.displayName}
                </SelectItem>
              ))}
            </SelectContent>
          </Select>
        </Row>
      </Section>

      <Section title="System">
        <Row label="Launch qTranslate at login" htmlFor="launch-at-login">
          <Switch
            id="launch-at-login"
            checked={launchAtLogin ?? false}
            disabled={launchAtLogin === null}
            onCheckedChange={toggleLaunchAtLogin}
          />
        </Row>
        {platform.os === "macos" && (
          <Row label="Accessibility access">
            {platform.accessibilityTrusted ? (
              <span className="flex items-center gap-1.5 text-sm">
                <CircleCheck className="size-4 text-green-600" /> Granted
              </span>
            ) : (
              <>
                <span className="flex items-center gap-1.5 text-sm">
                  <CircleX className="size-4 text-destructive" /> Not granted
                </span>
                <Button size="sm" variant="outline" onClick={() => app.openAccessibilitySettings()}>
                  Open System Settings
                </Button>
              </>
            )}
          </Row>
        )}
      </Section>

      <Section>
        <Row label="Version">
          <span className="selectable text-sm text-muted-foreground">{platform.version}</span>
        </Row>
        <Row label="Source code">
          <Button variant="link" className="h-auto p-0" onClick={() => openUrl("https://github.com/phuongbv00/qtranslate")}>
            GitHub repository
          </Button>
        </Row>
      </Section>
    </div>
  )
}
