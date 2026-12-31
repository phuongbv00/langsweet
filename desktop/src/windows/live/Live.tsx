import { writeText } from "@tauri-apps/plugin-clipboard-manager"
import {
  ArrowRight,
  AudioLines,
  Check,
  ChevronDown,
  Copy,
  FileText,
  Mic,
  NotebookPen,
  Play,
  Plus,
  Square,
  TriangleAlert,
  Volume2,
  X,
} from "lucide-react"
import { type ReactNode, useEffect, useMemo, useState } from "react"

import { Alert, AlertDescription } from "@/components/ui/alert"
import { Button } from "@/components/ui/button"
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuRadioGroup,
  DropdownMenuRadioItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu"
import { Popover, PopoverContent, PopoverTrigger } from "@/components/ui/popover"
import { Spinner } from "@/components/ui/spinner"
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip"
import { FRAME_INSET, WindowFrame } from "@/components/WindowFrame"
import {
  app,
  type Language,
  live,
  type LiveAudio,
  type LiveLine,
  type LiveOptions,
  type LiveState,
  type LiveSupport,
  type LiveView,
  type Settings,
  transcripts,
} from "@/lib/ipc"
import { cn } from "@/lib/utils"
import { providerOf } from "@/windows/settings/profiles"
import { ContextField } from "./ContextField"
import { Lines } from "./Lines"
import { ResizeHandles } from "./ResizeHandles"

const AUTO = "auto"
/** Keeps menus inside the visible panel. */
const MENU_MARGIN = FRAME_INSET + 4

const AUDIO: Record<LiveAudio, { label: string; Icon: typeof Mic }> = {
  system: { label: "System audio", Icon: Volume2 },
  microphone: { label: "Microphone", Icon: Mic },
}

/** Lines are ordered by id, and the changed one is nearly always among the last. */
function withLine(lines: LiveLine[], line: LiveLine): LiveLine[] {
  let i = lines.length
  while (i > 0 && lines[i - 1].id > line.id) i--
  const next = lines.slice()
  if (i > 0 && lines[i - 1].id === line.id) next[i - 1] = line
  else next.splice(i, 0, line)
  return next
}

export function Live() {
  const [state, setState] = useState<LiveState | null>(null)
  const [settings, setSettings] = useState<Settings | null>(null)
  const [languages, setLanguages] = useState<Language[]>([])
  const [support, setSupport] = useState<LiveSupport | null>(null)
  const [actionError, setActionError] = useState<string | null>(null)
  const [copied, setCopied] = useState(false)

  useEffect(() => {
    let gone = false
    const unlisten = [
      live.onView((view) => setState((s) => (s && view.sessionId >= s.view.sessionId ? { ...s, view } : s))),
      live.onLine((line) => setState((s) => s && { ...s, lines: withLine(s.lines, line) })),
      live.onReset((next) => setState((s) => (s && next.view.sessionId < s.view.sessionId ? s : next))),
      app.onSettingsChanged(setSettings),
    ]
    // Subscribed first, so no change is missed between the two.
    Promise.all(unlisten).then(() => {
      if (gone) return
      live.state().then((next) => setState((s) => (s && next.view.sessionId < s.view.sessionId ? s : next)))
      app.getSettings().then(setSettings)
    })
    app.catalog().then((c) => setLanguages(c.languages))
    live.support().then(setSupport)
    return () => {
      gone = true
      unlisten.forEach((p) => p.then((f) => f()))
    }
  }, [])

  useEffect(() => {
    if (!copied) return
    const timer = window.setTimeout(() => setCopied(false), 1500)
    return () => window.clearTimeout(timer)
  }, [copied])

  const run = (action: Promise<unknown>) => {
    setActionError(null)
    action.catch((error) => setActionError(String(error)))
  }

  const active = state?.view.status === "listening" || state?.view.status === "preparing"
  const toggle = () => run(active ? live.stop() : live.start())

  // Esc closes the popup, or only an open menu; Space stops and resumes. Captured, to see
  // whether a menu is open before the menu itself handles Esc.
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (event.isComposing || document.querySelector("[data-state=open]:is([role=menu],[role=dialog])")) return
      if (event.key === "Escape") {
        live.close()
      } else if (event.key === " " && !(event.target as HTMLElement).closest?.("button, input, textarea")) {
        event.preventDefault()
        if (!event.repeat) toggle()
      }
    }
    window.addEventListener("keydown", onKey, true)
    return () => window.removeEventListener("keydown", onKey, true)
  })

  const profile = settings?.profiles.find((p) => p.id === settings.features.live.llm.profile)
  const freeLeft = useFreeLeft(!!profile && providerOf(profile) === "free", active)

  // A line without text was only noise.
  const lines = useMemo(() => state?.lines.filter((l) => l.source || l.tentative) ?? [], [state?.lines])

  if (!state || !settings) return null

  const { view } = state
  const options = settings.features.live
  const configure = (change: Partial<LiveOptions>) => {
    const { audio, sourceLanguage, targetLanguage, context } = options
    const next: LiveOptions = { audio, sourceLanguage, targetLanguage, context, ...change }
    setSettings({ ...settings, features: { ...settings.features, live: { ...options, ...next } } })
    run(live.configure(next))
  }

  const copyAll = () =>
    run(
      writeText(
        lines
          .map((l) => [(l.source + l.tentative).trim(), l.translation?.trim()].filter(Boolean).join("\n"))
          .join("\n\n"),
      ).then(() => setCopied(true)),
    )

  const nameOf = (id: string) => languages.find((l) => l.id === id)?.displayName ?? id
  // With "Auto" only the backend knows the language it settled on.
  const target = options.targetLanguage ?? (view.targetLanguage || settings.general.primaryLanguage)
  const spoken = languages.filter((l) => support?.languages.includes(l.id))
  const audio = AUDIO[options.audio]
  const problem = actionError ?? view.error ?? view.notice
  const needs = actionError ? null : view.needs
  const started = view.status !== "idle"
  const toggleLabel = active ? "Stop" : started ? "Resume" : "Start"

  return (
    <>
      <WindowFrame fill>
        {/* Header: what is translated, and the controls. Dragging the empty area moves the window. */}
        <header data-tauri-drag-region className="@container shrink-0 px-3 pt-2.5 pb-1.5">
          <div data-tauri-drag-region className="flex items-center gap-1">
            {started && (
              <div data-tauri-drag-region className="flex shrink-0 items-center gap-1.5 pr-1 pl-2 text-xs text-muted-foreground">
                <StatusDot status={view.status} />
                <span className="pointer-events-none hidden @md:inline">
                  <Elapsed view={view} />
                </span>
              </div>
            )}

            <Picker
              tooltip={`Listen to: ${audio.label}`}
              label={
                <>
                  <audio.Icon />
                  <span className="hidden @md:inline">{audio.label}</span>
                </>
              }
              value={options.audio}
              onChange={(value) => configure({ audio: value as LiveAudio })}
            >
              <DropdownMenuRadioItem value="system" disabled={!support?.systemAudio}>
                {AUDIO.system.label}
              </DropdownMenuRadioItem>
              <DropdownMenuRadioItem value="microphone">{AUDIO.microphone.label}</DropdownMenuRadioItem>
            </Picker>

            <div className="flex min-w-0 items-center">
              <Picker
                tooltip="Spoken language"
                label={<span className="truncate text-muted-foreground">{nameOf(options.sourceLanguage)}</span>}
                value={options.sourceLanguage}
                onChange={(sourceLanguage) => configure({ sourceLanguage })}
              >
                {spoken.map((language) => (
                  <DropdownMenuRadioItem key={language.id} value={language.id}>
                    {language.displayName}
                  </DropdownMenuRadioItem>
                ))}
              </Picker>
              <ArrowRight className="size-3.5 shrink-0 text-muted-foreground/70" />
              <Picker
                tooltip="Translate into"
                label={<span className="truncate">{nameOf(target)}</span>}
                value={options.targetLanguage ?? AUTO}
                onChange={(value) => configure({ targetLanguage: value === AUTO ? null : value })}
              >
                <DropdownMenuRadioItem value={AUTO}>Auto (from Settings)</DropdownMenuRadioItem>
                <DropdownMenuSeparator />
                {languages.map((language) => (
                  <DropdownMenuRadioItem key={language.id} value={language.id}>
                    {language.displayName}
                  </DropdownMenuRadioItem>
                ))}
              </Picker>
            </div>

            <div data-tauri-drag-region className="h-7 min-w-0 flex-1" />

            <ContextButton value={options.context} onSave={(context) => configure({ context })} />
            <Tooltip>
              <TooltipTrigger asChild>
                <Button variant="secondary" size="icon-sm" aria-label={toggleLabel} onClick={toggle}>
                  {active ? <Square className="size-3 fill-current" /> : <Play className="size-3.5 fill-current" />}
                </Button>
              </TooltipTrigger>
              <TooltipContent>{toggleLabel} (Space)</TooltipContent>
            </Tooltip>
            <Tooltip>
              <TooltipTrigger asChild>
                <Button
                  variant="ghost"
                  size="icon-sm"
                  className="text-muted-foreground"
                  aria-label="Close"
                  onClick={() => live.close()}
                >
                  <X />
                </Button>
              </TooltipTrigger>
              <TooltipContent>Close (Esc)</TooltipContent>
            </Tooltip>
          </div>
        </header>

        {lines.length > 0 ? (
          <Lines
            key={view.sessionId}
            lines={lines}
            sourceLanguage={view.sourceLanguage}
            targetLanguage={view.targetLanguage}
          />
        ) : (
          !(problem && !active) && <Empty view={view} />
        )}

        {problem && (
          <div className={cn("overflow-y-auto px-3 pt-1", lines.length > 0 || active ? "max-h-1/3 shrink-0" : "min-h-0 flex-1")}>
            <Alert className="flex flex-wrap items-center gap-x-2 gap-y-1 border-amber-500/30 bg-amber-500/10 py-1.5 text-foreground">
              <TriangleAlert className="shrink-0 self-start text-amber-500!" />
              <AlertDescription className="min-w-40 flex-1 text-[13px] text-wrap! text-foreground [@media(max-height:260px)]:text-xs">
                <p className="selectable whitespace-pre-wrap wrap-anywhere">{problem}</p>
              </AlertDescription>
              {needs && (
                <Button
                  size="xs"
                  variant="secondary"
                  onClick={() => run(needs === "settings" ? app.openSettings("providers") : live.openPermissionSettings(needs))}
                >
                  {needs === "settings" ? "Open Settings" : "Open System Settings"}
                </Button>
              )}
            </Alert>
          </div>
        )}

        <footer data-tauri-drag-region className="@container shrink-0 px-3 pt-1 pb-2">
          <div data-tauri-drag-region className="flex items-center gap-1 text-xs text-muted-foreground">
            {started && (
              <span className="pointer-events-none pl-2 @md:hidden">
                <Elapsed view={view} />
              </span>
            )}
            <span className="pointer-events-none truncate px-2">
              {view.providerName}
              {freeLeft !== null && ` · ${freeLeft}% left today`}
            </span>
            <div data-tauri-drag-region className="h-6 flex-1" />
            <Button variant="ghost" size="xs" disabled={lines.length === 0} onClick={copyAll}>
              {copied ? <Check /> : <Copy />}
              {copied ? "Copied" : "Copy all"}
            </Button>
            <Tooltip>
              <TooltipTrigger asChild>
                <Button
                  variant="ghost"
                  size="xs"
                  aria-label="Transcripts and minutes"
                  onClick={() => run(transcripts.open((lines.length > 0 && view.transcriptId) || undefined))}
                >
                  <FileText /> <span className="hidden @md:inline">Transcripts</span>
                </Button>
              </TooltipTrigger>
              <TooltipContent collisionPadding={MENU_MARGIN}>Saved talks, and minutes of this one</TooltipContent>
            </Tooltip>
            <Tooltip>
              <TooltipTrigger asChild>
                <Button variant="ghost" size="xs" disabled={lines.length === 0} onClick={() => run(live.startNew())}>
                  <Plus /> New
                </Button>
              </TooltipTrigger>
              <TooltipContent collisionPadding={MENU_MARGIN}>Save this talk and start a new one</TooltipContent>
            </Tooltip>
          </div>
        </footer>
      </WindowFrame>
      <ResizeHandles />
    </>
  )
}

/** What is left of today's free live translation, in percent, asked again now and then while listening. */
function useFreeLeft(free: boolean, active: boolean) {
  const [left, setLeft] = useState<number | null>(null)
  useEffect(() => {
    if (!free) return setLeft(null)
    let gone = false
    const load = () =>
      app.freeQuota().then(
        // Never "0%" while something is left.
        (quota) => !gone && setLeft(quota?.live == null ? null : Math.ceil(quota.live * 100)),
        (e) => console.warn(e),
      )
    load()
    const timer = active ? window.setInterval(load, 20_000) : undefined
    return () => {
      gone = true
      window.clearInterval(timer)
    }
  }, [free, active])
  return left
}

/** A compact dropdown in the header. */
function Picker({
  tooltip,
  label,
  value,
  onChange,
  children,
}: {
  tooltip: string
  label: ReactNode
  value: string
  onChange: (value: string) => void
  children: ReactNode
}) {
  return (
    <DropdownMenu>
      <Tooltip>
        <TooltipTrigger asChild>
          <DropdownMenuTrigger asChild>
            <Button variant="ghost" size="sm" className="min-w-0 shrink gap-1 px-1 @md:px-1.5" aria-label={tooltip}>
              {label}
              <ChevronDown className="hidden size-3! text-muted-foreground/70 @md:block" />
            </Button>
          </DropdownMenuTrigger>
        </TooltipTrigger>
        <TooltipContent>{tooltip}</TooltipContent>
      </Tooltip>
      <DropdownMenuContent
        collisionPadding={MENU_MARGIN}
        className="max-h-[min(20rem,var(--radix-dropdown-menu-content-available-height))] min-w-52"
        onCloseAutoFocus={(e) => e.preventDefault()}
      >
        <DropdownMenuRadioGroup value={value} onValueChange={(next) => next !== value && onChange(next)}>
          {children}
        </DropdownMenuRadioGroup>
      </DropdownMenuContent>
    </DropdownMenu>
  )
}

function ContextButton({ value, onSave }: { value: string; onSave: (value: string) => void }) {
  return (
    <Popover>
      <Tooltip>
        <TooltipTrigger asChild>
          <PopoverTrigger asChild>
            <Button
              variant="ghost"
              size="icon-sm"
              className={cn("relative", !value && "text-muted-foreground")}
              aria-label="About this talk"
            >
              <NotebookPen />
              {value && <span className="absolute top-1 right-1 size-1.5 rounded-full bg-foreground" />}
            </Button>
          </PopoverTrigger>
        </TooltipTrigger>
        <TooltipContent>About this talk: topic, names, terms</TooltipContent>
      </Tooltip>
      <PopoverContent
        align="end"
        collisionPadding={MENU_MARGIN}
        className="flex max-h-(--radix-popover-content-available-height) flex-col gap-1.5 p-2.5"
        onCloseAutoFocus={(e) => e.preventDefault()}
      >
        <label htmlFor="live-context" className="shrink-0 text-xs text-muted-foreground">
          Topic, names and terms, for a better translation
        </label>
        <ContextField id="live-context" value={value} onSave={onSave} className="h-28 min-h-0 shrink" />
      </PopoverContent>
    </Popover>
  )
}

function StatusDot({ status }: { status: LiveView["status"] }) {
  if (status === "preparing") return <Spinner className="pointer-events-none size-3" />
  const listening = status === "listening"
  return (
    <span
      role="img"
      aria-label={listening ? "Listening" : "Stopped"}
      className={cn(
        "pointer-events-none size-2 rounded-full",
        listening ? "bg-red-500 motion-safe:animate-pulse" : "bg-muted-foreground/40",
      )}
    />
  )
}

/** Time listened, m:ss. */
function Elapsed({ view }: { view: LiveView }) {
  const [now, setNow] = useState(Date.now)
  const running = view.runningSince !== null

  useEffect(() => {
    if (!running) return
    setNow(Date.now())
    const timer = window.setInterval(() => setNow(Date.now()), 250)
    return () => window.clearInterval(timer)
  }, [running])

  const ms = view.elapsedMs + (view.runningSince === null ? 0 : Math.max(0, now - view.runningSince))
  const seconds = Math.floor(ms / 1000)
  const pad = (n: number) => String(n).padStart(2, "0")
  const minutes = Math.floor(seconds / 60)
  const text =
    minutes < 60
      ? `${minutes}:${pad(seconds % 60)}`
      : `${Math.floor(minutes / 60)}:${pad(minutes % 60)}:${pad(seconds % 60)}`
  return <span className="tabular-nums">{text}</span>
}

function Empty({ view }: { view: LiveView }) {
  const [title, hint] =
    view.status === "preparing"
      ? [
          "Getting ready to listen…",
          "The first time, the speech model is downloaded (about 40 MB) and your system may ask whether LangSweet may listen.",
        ]
      : view.status === "listening"
        ? ["Listening…", view.audio === "system" ? "Play a video or join a call." : "Start speaking."]
        : ["Not listening", "Press Space to start."]
  return (
    <div
      data-tauri-drag-region
      className="flex min-h-0 flex-1 flex-col items-center justify-center gap-1 px-6 text-center *:pointer-events-none"
    >
      {view.status === "preparing" ? (
        <Spinner className="mb-1 size-5 text-muted-foreground" />
      ) : (
        <AudioLines
          className={cn(
            "mb-1 size-5 text-muted-foreground",
            view.status === "listening" && "motion-safe:animate-pulse",
          )}
        />
      )}
      <p className="text-sm">{title}</p>
      <p className="text-xs text-muted-foreground">{hint}</p>
    </div>
  )
}
