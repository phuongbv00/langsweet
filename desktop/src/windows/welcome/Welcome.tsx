import { getCurrentWindow } from "@tauri-apps/api/window"
import { CircleCheck, X } from "lucide-react"
import { useCallback, useEffect, useRef, useState, type ComponentType, type ReactNode } from "react"

import { Button } from "@/components/ui/button"
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@/components/ui/select"
import { Logo } from "@/components/Logo"
import { WindowFrame } from "@/components/WindowFrame"
import { featureSettingsSections } from "@/features/registry"
import { displayAccelerator } from "@/features/selection/accelerator"
import { HotkeyRecorder } from "@/features/selection/HotkeyRecorder"
import { app, selection, shortcuts, type PlatformInfo, type ShortcutStatus } from "@/lib/ipc"
import { cn } from "@/lib/utils"
import { useSettings } from "@/windows/settings/context"
import { FREE_NOTE, providerOf } from "@/windows/settings/profiles"

/** First launch, one thing at a time. */
const STEPS: { id: string; Component: ComponentType; os?: PlatformInfo["os"] }[] = [
  { id: "features", Component: FeaturesStep },
  { id: "language", Component: LanguageStep },
  { id: "access", Component: AccessStep, os: "macos" },
  { id: "try", Component: TryStep },
]

export function Welcome() {
  const { platform } = useSettings()
  const [index, setIndex] = useState(0)
  const steps = STEPS.filter((step) => !step.os || step.os === platform.os)
  const { id, Component } = steps[index]
  const last = index === steps.length - 1
  // Without the permission the last step cannot work: going on is possible, but not the main action.
  const waiting = id === "access" && !platform.accessibilityTrusted

  // The window is created hidden (app/windows.rs); see Settings.tsx.
  useEffect(() => {
    const win = getCurrentWindow()
    win.show().then(() => win.setFocus()).catch(() => {})
  }, [])

  const close = () => getCurrentWindow().close()

  return (
    <WindowFrame fill>
      <header data-tauri-drag-region className="relative shrink-0 px-10 pt-9">
        <Logo className="pointer-events-none h-11" />
        <Button variant="ghost" size="icon-sm" aria-label="Close" className="absolute top-2.5 right-2.5" onClick={close}>
          <X />
        </Button>
      </header>

      <main key={id} className="flex min-h-0 flex-1 flex-col overflow-y-auto px-10 pt-6 pb-4">
        <Component />
      </main>

      <footer className="grid shrink-0 grid-cols-3 items-center border-t px-10 py-3.5">
        <div>
          {index > 0 && (
            <Button variant="ghost" className="-ml-2.5" onClick={() => setIndex(index - 1)}>
              Back
            </Button>
          )}
        </div>
        <div className="flex justify-center gap-1.5" role="img" aria-label={`Step ${index + 1} of ${steps.length}`}>
          {steps.map((step, i) => (
            <span key={step.id} className={cn("h-1.5 rounded-full", i === index ? "w-5 bg-primary" : "w-1.5 bg-input")} />
          ))}
        </div>
        <div className="flex justify-end">
          <Button variant={waiting ? "secondary" : "default"} onClick={last ? close : () => setIndex(index + 1)}>
            {last ? "Done" : waiting ? "Skip for now" : "Continue"}
          </Button>
        </div>
      </footer>
    </WindowFrame>
  )
}

/** The title and explanation of a step. */
function Heading({ title, children }: { title: string; children: ReactNode }) {
  return (
    <div className="mb-5">
      <h1 className="text-2xl font-bold">{title}</h1>
      <p className="mt-1.5 text-sm leading-relaxed text-muted-foreground">{children}</p>
    </div>
  )
}

function Key({ children }: { children: ReactNode }) {
  return (
    <kbd className="shrink-0 rounded-sm border border-input bg-card px-1.5 py-0.5 font-sans text-xs font-semibold text-foreground">
      {children}
    </kbd>
  )
}

function FeaturesStep() {
  const { settings, platform } = useSettings()
  return (
    <>
      <Heading title="Welcome to LangSweet">
        Translate from any app without leaving it. LangSweet stays in the{" "}
        {platform.os === "macos" ? "menu bar" : "system tray"}, ready when you press a shortcut.
      </Heading>
      <ul className="flex flex-col gap-4">
        {featureSettingsSections.map(({ id, icon: Icon, intro }) =>
          !intro || (intro.os && !intro.os.includes(platform.os)) ? null : (
            <li key={id} className="flex items-start gap-3.5">
              <span className="flex size-9 shrink-0 items-center justify-center rounded-lg bg-secondary text-secondary-foreground">
                <Icon className="size-4.5" />
              </span>
              <div className="min-w-0 flex-1">
                <h2 className="text-sm font-semibold">{intro.title}</h2>
                <p className="mt-0.5 text-[13px] leading-snug text-muted-foreground">{intro.description}</p>
              </div>
              {!platform.manualShortcuts && <Key>{displayAccelerator(intro.hotkey(settings))}</Key>}
            </li>
          ),
        )}
      </ul>
    </>
  )
}

function LanguageStep() {
  const { settings, catalog, update } = useSettings()
  return (
    <>
      <Heading title="Which language do you want to read?">
        Text in other languages is translated into this one. The language of the original text is detected for you.
      </Heading>
      <Select
        value={settings.general.primaryLanguage}
        onValueChange={(id) => update((s) => void (s.general.primaryLanguage = id))}
      >
        <SelectTrigger className="w-64" aria-label="Translate into">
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
    </>
  )
}

function AccessStep() {
  const { platform } = useSettings()
  return (
    <>
      <Heading title="Let LangSweet read the text you select">
        macOS asks for your permission first, called Accessibility. LangSweet reads the selected text only when you
        press the shortcut.
      </Heading>
      {platform.accessibilityTrusted ? (
        <p className="flex items-center gap-2 text-sm">
          <CircleCheck className="size-4.5 text-success" /> Access granted
        </p>
      ) : (
        <>
          <ol className="mb-6 flex list-decimal flex-col gap-2 pl-5 text-sm">
            <li>Open System Settings with the button below.</li>
            <li>Turn on LangSweet in the Accessibility list.</li>
            <li>Come back here.</li>
          </ol>
          <Button className="self-start" onClick={() => app.openAccessibilitySettings()}>
            Open System Settings
          </Button>
        </>
      )}
    </>
  )
}

const SELECTION_SHORTCUT = "selection.translate"

/** What the user translates here: in a language other than the one they translate into. */
const sampleFor = (language: string) =>
  language === "en"
    ? "Un petit pas chaque jour vaut mieux qu'un grand pas que l'on ne fait jamais."
    : "A small step every day is better than a big step you never take."

function TryStep() {
  const { settings, platform, update } = useSettings()
  const [status, setStatus] = useState<ShortcutStatus[]>([])
  const [translated, setTranslated] = useState(false)
  const sample = useRef<HTMLTextAreaElement>(null)

  const { hotkey, llm } = settings.features.selection
  const profile = settings.profiles.find((p) => p.id === llm.profile)
  const free = profile && providerOf(profile) === "free"
  const own = status.find((s) => s.id === SELECTION_SHORTCUT)
  const failed = own && !own.registered

  const selectSample = useCallback(() => {
    sample.current?.focus()
    sample.current?.select()
  }, [])

  useEffect(() => {
    shortcuts.status().then(setStatus)
    const unlisten = [
      shortcuts.onChanged(setStatus),
      selection.onTranslation((view) => view.status === "done" && setTranslated(true)),
    ]
    return () => unlisten.forEach((u) => u.then((f) => f()))
  }, [])

  // The sample is selected, ready for the shortcut; again on coming back from the popup.
  useEffect(() => {
    selectSample()
    window.addEventListener("focus", selectSample)
    return () => window.removeEventListener("focus", selectSample)
  }, [selectSample])

  return (
    <>
      <Heading title={translated ? "That's all there is to it" : "Try it"}>
        {translated ? (
          "Select text in any other app and press the same shortcut."
        ) : platform.manualShortcuts ? (
          <>
            Your desktop does not let apps register shortcuts. In its keyboard settings, bind a key to{" "}
            <code className="selectable rounded bg-muted px-1 py-0.5 text-foreground">langsweet --translate</code>, then
            press it with the text below selected.
          </>
        ) : !platform.accessibilityTrusted ? (
          "This needs Accessibility access: go back one step to allow it."
        ) : (
          <>
            The text below is already selected. Press <Key>{displayAccelerator(hotkey)}</Key> to translate it.
          </>
        )}
      </Heading>
      <textarea
        ref={sample}
        readOnly
        rows={2}
        aria-label="Sample text"
        value={sampleFor(settings.general.primaryLanguage)}
        onClick={selectSample}
        className="w-full shrink-0 resize-none rounded-lg border border-input bg-card px-3 py-2.5 text-sm outline-none focus-visible:border-ring"
      />
      {!platform.manualShortcuts && (
        <div className="mt-4 flex items-center justify-between gap-6">
          <p className={cn("text-[13px] leading-snug", failed ? "text-destructive" : "text-muted-foreground")}>
            {failed
              ? "This shortcut could not be registered: another app may be using it. Click it to pick a different one."
              : "Want another shortcut? Click it, then press the new one."}
          </p>
          <HotkeyRecorder
            value={hotkey}
            onChange={(next) => update((s) => void (s.features.selection.hotkey = next))}
            onRecordingChange={(recording) => {
              shortcuts.suspend(recording).then(setStatus)
              if (!recording) selectSample()
            }}
          />
        </div>
      )}
      <p className="mt-auto pt-5 text-xs leading-snug text-muted-foreground">
        {!profile ? (
          "No AI service is set up yet."
        ) : free ? (
          <>You are using LangSweet Free. {FREE_NOTE}</>
        ) : (
          <>Translating with {profile.label}.</>
        )}{" "}
        <button className="text-foreground underline underline-offset-2" onClick={() => app.openSettings("providers")}>
          {profile && !free ? "Change AI service" : "Use your own API key"}
        </button>
      </p>
    </>
  )
}
