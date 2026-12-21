import { disable, enable, isEnabled } from "@tauri-apps/plugin-autostart"
import { CircleCheck } from "lucide-react"
import { useEffect, useState } from "react"

import { Button } from "@/components/ui/button"
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@/components/ui/select"
import { Switch } from "@/components/ui/switch"
import { app, type ThemePreference } from "@/lib/ipc"
import { useSettings } from "./context"
import { Badge, Row, Section } from "./layout"
import { UpdatesSection } from "./UpdatesSection"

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
    <>
      <Section title="Languages">
        <Row
          label="Translate into"
          description="The source language is detected automatically. Text already in this language is translated into English (or Vietnamese if English is selected)."
        >
          <Select
            value={settings.general.primaryLanguage}
            onValueChange={(id) => update((s) => void (s.general.primaryLanguage = id))}
          >
            <SelectTrigger className="w-48">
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

      <Section title="Appearance">
        <Row label="Theme" description="System follows your OS light or dark setting.">
          <Select
            value={settings.general.theme}
            onValueChange={(theme) => update((s) => void (s.general.theme = theme as ThemePreference))}
          >
            <SelectTrigger className="w-48">
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              <SelectItem value="system">System</SelectItem>
              <SelectItem value="light">Light</SelectItem>
              <SelectItem value="dark">Dark</SelectItem>
            </SelectContent>
          </Select>
        </Row>
      </Section>

      <Section title="System">
        <Row
          label="Launch at login"
          description="Start LangSweet in the background when you sign in."
          htmlFor="launch-at-login"
        >
          <Switch
            id="launch-at-login"
            checked={launchAtLogin ?? false}
            disabled={launchAtLogin === null}
            onCheckedChange={toggleLaunchAtLogin}
          />
        </Row>
        {platform.os === "macos" && (
          <Row
            label={
              <>
                Accessibility access <Badge>macOS</Badge>
              </>
            }
            description={
              platform.accessibilityTrusted
                ? "Lets LangSweet read the text you select in other apps."
                : "Needed to read the text you select in other apps. Enable LangSweet in Privacy & Security → Accessibility."
            }
          >
            {platform.accessibilityTrusted ? (
              <span className="flex items-center gap-1.5 text-sm text-muted-foreground">
                <CircleCheck className="size-4 text-green-600" /> Granted
              </span>
            ) : (
              <Button variant="secondary" onClick={() => app.openAccessibilitySettings()}>
                Open System Settings
              </Button>
            )}
          </Row>
        )}
      </Section>

      <UpdatesSection />
    </>
  )
}
