import { AudioLines } from "lucide-react"
import { useEffect, useState } from "react"

import { Button } from "@/components/ui/button"
import { Label } from "@/components/ui/label"
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@/components/ui/select"
import { live, type LiveAudio, type LiveSupport, shortcuts, type ShortcutStatus, transcripts } from "@/lib/ipc"
import { ContextField } from "@/windows/live/ContextField"
import { useSettings } from "@/windows/settings/context"
import { Badge, Row, Section } from "@/windows/settings/layout"
import type { SettingsSection } from "../registry"
import { HotkeyRecorder } from "../selection/HotkeyRecorder"

const SHORTCUT_ID = "live.toggle"
const AUTO = "auto"

function LiveSettings() {
  const { settings, catalog, update } = useSettings()
  const [status, setStatus] = useState<ShortcutStatus[]>([])
  const [support, setSupport] = useState<LiveSupport | null>(null)

  useEffect(() => {
    shortcuts.status().then(setStatus)
    live.support().then(setSupport)
    const unlisten = shortcuts.onChanged(setStatus)
    return () => {
      unlisten.then((f) => f())
    }
  }, [])

  if (!support) return null
  if (!support.supported) {
    return (
      <Section title="Live">
        <Row
          label={
            <>
              Translate live speech <Badge>macOS only</Badge>
            </>
          }
          description="Live translation is only available on macOS for now."
        />
      </Section>
    )
  }

  const { hotkey, audio, sourceLanguage, targetLanguage, context } = settings.features.live
  const own = status.find((s) => s.id === SHORTCUT_ID)
  const failed = own && !own.registered

  return (
    <>
      <Section title="Shortcut">
        <Row
          label="Translate live speech"
          description={
            failed ? (
              <span className="text-destructive">
                This shortcut could not be registered — another app may be using it. Pick a different one.
              </span>
            ) : (
              "Press the shortcut during a video, call or talk to read it in your language as it is spoken."
            )
          }
        >
          <HotkeyRecorder
            value={hotkey}
            onChange={(next) => update((s) => void (s.features.live.hotkey = next))}
            onRecordingChange={(recording) => shortcuts.suspend(recording).then(setStatus)}
          />
        </Row>
      </Section>

      <Section title="Speech">
        <Row
          label="Audio source"
          description={
            support.systemAudio
              ? "System audio is what this computer plays; the microphone is what is said around you."
              : "System audio is not available on this version of macOS."
          }
        >
          <Select value={audio} onValueChange={(next) => update((s) => void (s.features.live.audio = next as LiveAudio))}>
            <SelectTrigger className="w-48" aria-label="Audio source">
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              <SelectItem value="system" disabled={!support.systemAudio}>
                System audio
              </SelectItem>
              <SelectItem value="microphone">Microphone</SelectItem>
            </SelectContent>
          </Select>
        </Row>
        <Row label="Spoken language" description="The language you want translated.">
          <Select
            value={sourceLanguage}
            onValueChange={(id) => update((s) => void (s.features.live.sourceLanguage = id))}
          >
            <SelectTrigger className="w-48" aria-label="Spoken language">
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              {catalog.languages
                .filter((language) => support.languages.includes(language.id))
                .map((language) => (
                  <SelectItem key={language.id} value={language.id}>
                    {language.displayName}
                  </SelectItem>
                ))}
            </SelectContent>
          </Select>
        </Row>
      </Section>

      <Section
        title="Translation"
        footer="Speech is recognized on this computer. Only the text is sent to the model, and the audio is not kept."
      >
        <Row label="Translate into" description="Auto is the primary language in General.">
          <Select
            value={targetLanguage ?? AUTO}
            onValueChange={(id) => update((s) => void (s.features.live.targetLanguage = id === AUTO ? null : id))}
          >
            <SelectTrigger className="w-48" aria-label="Translate into">
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              <SelectItem value={AUTO}>Auto</SelectItem>
              {catalog.languages.map((language) => (
                <SelectItem key={language.id} value={language.id}>
                  {language.displayName}
                </SelectItem>
              ))}
            </SelectContent>
          </Select>
        </Row>
        <div className="flex flex-col gap-1 py-3.5">
          <Label htmlFor="live-context" className="text-sm font-normal">
            About the talk
          </Label>
          <p className="text-[13px] leading-snug text-muted-foreground">
            The topic, names and terms, for a better translation. It is sent to the model with the text.
          </p>
          <ContextField
            id="live-context"
            value={context}
            onSave={(next) => update((s) => void (s.features.live.context = next))}
            className="mt-1.5 h-24"
          />
        </div>
      </Section>

      <Section title="Transcripts">
        <Row
          label="Saved talks"
          description="Every talk is kept as text on this computer until you delete it. Minutes are written only when you ask."
        >
          <Button variant="secondary" onClick={() => transcripts.open()}>
            Open Transcripts
          </Button>
        </Row>
      </Section>
    </>
  )
}

export const liveSettings: SettingsSection = {
  id: "live",
  title: "Live",
  icon: AudioLines,
  Component: LiveSettings,
  intro: {
    title: "Translate live speech",
    description: "For videos, calls and talks: read what is being said, translated as it is spoken.",
    hotkey: (s) => s.features.live.hotkey,
    os: ["macos"],
  },
}
