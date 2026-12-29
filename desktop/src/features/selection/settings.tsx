import { CircleCheck, TextSelect } from "lucide-react"
import { useEffect, useState } from "react"

import { Button } from "@/components/ui/button"
import { app, shortcuts, type ShortcutStatus } from "@/lib/ipc"
import { Row, Section } from "@/windows/settings/layout"
import { useSettings } from "@/windows/settings/context"
import type { SettingsSection } from "../registry"
import { HotkeyRecorder } from "./HotkeyRecorder"

const SHORTCUT_ID = "selection.translate"

function SelectionSettings() {
  const { settings, update, platform } = useSettings()
  const [status, setStatus] = useState<ShortcutStatus[]>([])

  useEffect(() => {
    shortcuts.status().then(setStatus)
    const unlisten = shortcuts.onChanged(setStatus)
    return () => {
      unlisten.then((f) => f())
    }
  }, [])

  const own = status.find((s) => s.id === SHORTCUT_ID)
  const failed = own && !own.registered

  return (
    <>
      <Section title="Shortcut">
        <Row
          label="Translate selection"
          description={
            failed ? (
              <span className="text-destructive">
                This shortcut could not be registered — another app may be using it. Pick a different one.
              </span>
            ) : (
              "Select text in any app, then press the shortcut. Click to record a new one (with Ctrl, Alt or ⌘); Esc cancels."
            )
          }
        >
          <HotkeyRecorder
            value={settings.features.selection.hotkey}
            onChange={(hotkey) => update((s) => void (s.features.selection.hotkey = hotkey))}
            onRecordingChange={(recording) => shortcuts.suspend(recording).then(setStatus)}
          />
        </Row>
      </Section>

      {platform.os === "macos" && (
        <Section title="Permission">
          <Row
            label="Accessibility"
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
        </Section>
      )}

      {platform.manualShortcuts && (
        <Section title="Linux">
          <Row
            label="Set the shortcut in your desktop"
            description={
              <>
                This desktop does not let apps register shortcuts on Wayland. Bind a key to{" "}
                <code className="selectable rounded bg-muted px-1 py-0.5 text-foreground">langsweet --translate</code> in
                its keyboard settings, and another to{" "}
                <code className="selectable rounded bg-muted px-1 py-0.5 text-foreground">langsweet --screenshot</code>.
              </>
            }
          />
        </Section>
      )}
    </>
  )
}

export const selectionSettings: SettingsSection = {
  id: "selection",
  title: "Selection",
  icon: TextSelect,
  Component: SelectionSettings,
  intro: {
    title: "Translate selected text",
    description: "Select text in any app and press the shortcut. The translation opens next to the pointer.",
    hotkey: (s) => s.features.selection.hotkey,
  },
}
