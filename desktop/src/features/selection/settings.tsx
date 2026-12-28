import { TextSelect } from "lucide-react"
import { useEffect, useState } from "react"

import { shortcuts, type ShortcutStatus } from "@/lib/ipc"
import { Badge, Row, Section } from "@/windows/settings/layout"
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

      {platform.os === "linux" && (
        <Section title="Linux">
          <Row
            label={
              <>
                Wayland <Badge>Linux</Badge>
              </>
            }
            description={
              <>
                Apps cannot register global shortcuts on Wayland. Bind a key to{" "}
                <code className="selectable rounded bg-muted px-1 py-0.5 text-foreground">langsweet --translate</code> in
                your desktop's keyboard settings. The PRIMARY selection is read, so there is no need to copy first.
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
