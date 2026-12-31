import { AudioLines } from "lucide-react"
import { useEffect, useState } from "react"

import { Button } from "@/components/ui/button"
import { Label } from "@/components/ui/label"
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@/components/ui/select"
import { Switch } from "@/components/ui/switch"
import { live, type LiveSupport, shortcuts, type ShortcutStatus, transcripts } from "@/lib/ipc"
import { audioAt, microphoneOf, PLACES, placeOf, useMicrophones } from "@/windows/live/SoundPicker"
import { ContextField } from "@/windows/live/ContextField"
import { useSettings } from "@/windows/settings/context"
import { Badge, Row, Section } from "@/windows/settings/layout"
import type { SettingsSection } from "../registry"
import { HotkeyRecorder } from "../selection/HotkeyRecorder"

const SHORTCUT_ID = "live.toggle"
const AUTO = "auto"
const DEFAULT = "default"

function LiveSettings() {
  const { settings, catalog, update } = useSettings()
  const [status, setStatus] = useState<ShortcutStatus[]>([])
  const [support, setSupport] = useState<LiveSupport | null>(null)

  const { microphones, refresh } = useMicrophones()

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

  const { hotkey, audio, microphone, sourceLanguage, targetLanguage, context, keepAudio } = settings.features.live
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
                This shortcut is unavailable. Another app may be using it. Choose a different one.
              </span>
            ) : (
              "Press the shortcut during a meeting, call or video to read a live translation."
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
          label="Session type"
          description={
            support.systemAudio
              ? "Online listens to computer audio: Teams, Google Meet, Zoom or a video. In person listens to the room through the microphone."
              : "Online sessions require macOS 14.4 or later. In person listens to the room through the microphone."
          }
        >
          <Select
            value={placeOf(audio)}
            onValueChange={(next) => update((s) => void (s.features.live.audio = audioAt(next as ReturnType<typeof placeOf>, audio)))}
          >
            <SelectTrigger className="w-48" aria-label="Session type">
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              {PLACES.map(({ id, name }) => (
                <SelectItem key={id} value={id} disabled={id === "online" && !support.systemAudio}>
                  {name}
                </SelectItem>
              ))}
            </SelectContent>
          </Select>
        </Row>
        {audio !== "microphone" && (
          <Row label="Include my voice" description="Also listens to your microphone.">
            <Switch
              aria-label="Include my voice"
              checked={audio === "both"}
              onCheckedChange={(on) => update((s) => void (s.features.live.audio = on ? "both" : "system"))}
            />
          </Row>
        )}
        {audio !== "system" && (
          <Row label="Microphone" description="Automatic follows macOS. It is also used when the chosen microphone is not connected.">
            <Select
              value={microphoneOf(microphones, microphone)?.id === microphone ? (microphone ?? DEFAULT) : DEFAULT}
              onOpenChange={(open) => open && refresh()}
              onValueChange={(id) => update((s) => void (s.features.live.microphone = id === DEFAULT ? null : id))}
            >
              <SelectTrigger className="w-48" aria-label="Microphone">
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <SelectItem value={DEFAULT}>Automatic</SelectItem>
                {microphones.map((m) => (
                  <SelectItem key={m.id} value={m.id}>
                    {m.name}
                    {m.bluetooth && " (Bluetooth)"}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
          </Row>
        )}
        <Row label="Spoken language" description="The language to translate. Speech already in your target language is transcribed but not translated.">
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
        footer="Speech is recognized on this computer. Only text is sent to your AI service, never audio."
      >
        <Row label="Translate into" description="Auto uses the language set in General.">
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
          <Label htmlFor="live-context" className="text-sm font-medium">
            Context
          </Label>
          <p className="text-[13px] leading-snug text-muted-foreground">
            Topics, names and terms that help the translation. Sent to your AI service with the text.
          </p>
          <ContextField
            id="live-context"
            value={context}
            onSave={(next) => update((s) => void (s.features.live.context = next))}
            className="mt-1.5 h-24"
          />
        </div>
      </Section>

      <Section title="Records">
        <Row
          label="Saved sessions"
          description="Sessions stay on this computer until you delete them. Recaps are written only on request."
        >
          <Button variant="secondary" onClick={() => transcripts.open()}>
            Open Records
          </Button>
        </Row>
        <Row
          label="Record audio"
          description="Saves a recording with each session (about 15 MB per hour). It never leaves this computer. Let participants know that you are recording."
        >
          <Switch
            aria-label="Record audio"
            checked={keepAudio}
            onCheckedChange={(on) => update((s) => void (s.features.live.keepAudio = on))}
          />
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
    description: "Read meetings, calls and videos in your language as people speak.",
    hotkey: (s) => s.features.live.hotkey,
    os: ["macos"],
  },
}
