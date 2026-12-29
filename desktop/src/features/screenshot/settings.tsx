import { CircleCheck, ScanText } from "lucide-react"
import { useEffect, useState } from "react"

import { Button } from "@/components/ui/button"
import { screenshot, type ScreenshotSupport, shortcuts, type ShortcutStatus } from "@/lib/ipc"
import { Badge, Row, Section } from "@/windows/settings/layout"
import { useSettings } from "@/windows/settings/context"
import type { SettingsSection } from "../registry"
import { HotkeyRecorder } from "../selection/HotkeyRecorder"

const SHORTCUT_ID = "screenshot.translate"

function ScreenshotSettings() {
  const { settings, update, platform } = useSettings()
  const [status, setStatus] = useState<ShortcutStatus[]>([])
  const [support, setSupport] = useState<ScreenshotSupport | null>(null)

  useEffect(() => {
    shortcuts.status().then(setStatus)
    screenshot.support().then(setSupport)
    const unlisten = shortcuts.onChanged(setStatus)
    // Coming back from System Settings: refresh the permission.
    const onFocus = () => screenshot.support().then(setSupport)
    window.addEventListener("focus", onFocus)
    return () => {
      unlisten.then((f) => f())
      window.removeEventListener("focus", onFocus)
    }
  }, [])

  if (support && !support.supported) {
    return (
      <Section title="Screenshot">
        <Row
          label={
            <>
              Translate a screenshot <Badge>macOS and Linux only</Badge>
            </>
          }
          description="Screenshot translation is only available on macOS and Linux for now."
        />
      </Section>
    )
  }

  const own = status.find((s) => s.id === SHORTCUT_ID)
  const failed = own && !own.registered

  return (
    <>
      <Section
        title="Shortcut"
        footer="Text is read on this computer. Only the text, not the picture, is sent to the model; repeated text is reused."
      >
        <Row
          label="Translate screenshot"
          description={
            failed ? (
              <span className="text-destructive">
                This shortcut could not be registered — another app may be using it. Pick a different one.
              </span>
            ) : (
              platform.os === "linux" ? (
                "Press the shortcut, drag over the part of the screen to translate, then press Enter (Esc cancels)."
              ) : (
                "Press the shortcut, then drag over the part of the screen to translate (Space picks a window, Esc cancels)."
              )
            )
          }
        >
          <HotkeyRecorder
            value={settings.features.screenshot.hotkey}
            onChange={(hotkey) => update((s) => void (s.features.screenshot.hotkey = hotkey))}
            onRecordingChange={(recording) => shortcuts.suspend(recording).then(setStatus)}
          />
        </Row>
      </Section>

      {support && platform.os === "macos" && (
        <Section title="Permission">
          <Row
            label="Screen Recording"
            description={
              support.permissionGranted
                ? "Lets LangSweet read the part of the screen you pick."
                : "Needed to read the screen. After enabling LangSweet in System Settings, quit and reopen it."
            }
          >
            {support.permissionGranted ? (
              <span className="flex items-center gap-1.5 text-sm text-muted-foreground">
                <CircleCheck className="size-4 text-green-600" /> Granted
              </span>
            ) : (
              <Button variant="secondary" onClick={() => screenshot.openPermissionSettings()}>
                Open System Settings
              </Button>
            )}
          </Row>
        </Section>
      )}
    </>
  )
}

export const screenshotSettings: SettingsSection = {
  id: "screenshot",
  title: "Screenshot",
  icon: ScanText,
  Component: ScreenshotSettings,
  intro: {
    title: "Translate a screenshot",
    description: "For text you cannot select: drag over part of the screen and read the translation in place.",
    hotkey: (s) => s.features.screenshot.hotkey,
    os: ["macos", "linux"],
  },
}
