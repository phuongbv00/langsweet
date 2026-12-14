import { TextSelect } from "lucide-react"
import { useEffect, useState } from "react"

import { shortcuts, type ShortcutStatus } from "@/lib/ipc"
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
    <div className="flex flex-col gap-6">
      <Section
        title="Shortcut"
        footer={
          failed ? (
            <span className="text-destructive">
              This shortcut could not be registered — another app may be using it. Pick a different one.
            </span>
          ) : (
            "Select text in any app, then press the shortcut. Click the button and press a new combination (it must include Ctrl, Alt or ⌘); Esc cancels."
          )
        }
      >
        <Row label="Translate selection">
          <HotkeyRecorder
            value={settings.features.selection.hotkey}
            onChange={(hotkey) => update((s) => void (s.features.selection.hotkey = hotkey))}
            onRecordingChange={(recording) => shortcuts.suspend(recording).then(setStatus)}
          />
        </Row>
      </Section>

      {platform.os === "linux" && (
        <Section title="Linux">
          <div className="px-4 py-3 text-sm text-muted-foreground">
            On Wayland, apps cannot register global shortcuts. Bind a key to{" "}
            <code className="selectable rounded bg-muted px-1 py-0.5 text-foreground">qtranslate --translate</code> in your
            desktop's keyboard settings instead. qTranslate reads the PRIMARY selection, so there is no need to copy first.
          </div>
        </Section>
      )}
    </div>
  )
}

export const selectionSettings: SettingsSection = {
  id: "selection",
  title: "Selection",
  icon: TextSelect,
  Component: SelectionSettings,
}
