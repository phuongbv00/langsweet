import { ArrowRight, AudioLines, ChevronDown, History, NotebookPen, Play, Square, TriangleAlert, X } from "lucide-react"
import { type ReactNode, useEffect, useMemo, useRef, useState } from "react"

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
import { Spinner } from "@/components/ui/spinner"
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip"
import { FRAME_INSET, WindowFrame } from "@/components/WindowFrame"
import {
  app,
  type Language,
  live,
  type LiveLine,
  type LiveOptions,
  type LiveState,
  type LiveSupport,
  type LiveView,
  type Settings,
  transcripts,
} from "@/lib/ipc"
import { hasBothSources } from "@/lib/lines"
import { cn } from "@/lib/utils"
import { startDrag } from "./drag"
import { Lines } from "./Lines"
import { Meters } from "./Meters"
import { NotesField } from "./NotesField"
import { ResizeHandles } from "./ResizeHandles"
import { SoundPicker } from "./SoundPicker"

const AUTO = "auto"
/** Keeps menus inside the visible panel. */
const MENU_MARGIN = FRAME_INSET + 4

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
  const [notesOpen, setNotesOpen] = useState(false)
  const rootRef = useRef<HTMLDivElement>(null)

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

  // Focus on the popup itself, not a button: a focused button would show its tooltip, over the
  // first line, as soon as the window appears.
  const sessionId = state && settings ? state.view.sessionId : null
  useEffect(() => {
    rootRef.current?.focus({ preventScroll: true })
  }, [sessionId])

  const run = (action: Promise<unknown>) => {
    setActionError(null)
    action.catch((error) => setActionError(String(error)))
  }

  const active = state?.view.status === "listening" || state?.view.status === "preparing"
  const toggle = () => run(active ? live.stop() : live.start())

  // The window is dragged by anything that is not a control, the text too.
  const ready = settings !== null
  useEffect(() => {
    const root = rootRef.current
    if (!root) return
    const onPointerDown = (event: PointerEvent) => {
      const target = event.target as HTMLElement
      if (event.button !== 0 || target.closest("button, a, input, textarea, .selectable")) return
      const onScrollBar = target.scrollHeight > target.clientHeight && event.offsetX >= target.clientWidth
      if (onScrollBar) return
      event.preventDefault()
      root.focus({ preventScroll: true })
      startDrag(event, root)
    }
    root.addEventListener("pointerdown", onPointerDown)
    return () => root.removeEventListener("pointerdown", onPointerDown)
  }, [ready])

  // Esc closes the popup, or only an open menu or the notes being written; Space stops and resumes. Captured, to see
  // whether a menu is open before the menu itself handles Esc.
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (event.isComposing || document.querySelector("[data-state=open]:is([role=menu],[role=dialog])")) return
      if (event.key === "Escape") {
        if (event.target instanceof HTMLTextAreaElement) {
          setNotesOpen(false)
          rootRef.current?.focus({ preventScroll: true })
          return
        }
        live.close()
      } else if (event.key === " " && !(event.target as HTMLElement).closest?.("button, input, textarea")) {
        event.preventDefault()
        if (!event.repeat) toggle()
      }
    }
    window.addEventListener("keydown", onKey, true)
    return () => window.removeEventListener("keydown", onKey, true)
  })

  // A line without text was only noise.
  const lines = useMemo(() => state?.lines.filter((l) => l.source || l.tentative) ?? [], [state?.lines])

  if (!state || !settings) return null

  const { view } = state
  const options = settings.features.live
  const configure = (change: Partial<LiveOptions>) => {
    const { audio, microphone, sourceLanguage, targetLanguage } = options
    const next: LiveOptions = { audio, microphone, sourceLanguage, targetLanguage, ...change }
    setSettings({ ...settings, features: { ...settings.features, live: { ...options, ...next } } })
    run(live.configure(next))
  }

  const nameOf = (id: string) => languages.find((l) => l.id === id)?.displayName ?? id
  // With "Auto" only the backend knows the language it settled on.
  const target = options.targetLanguage ?? (view.targetLanguage || settings.general.primaryLanguage)
  const spoken = languages.filter((l) => support?.languages.includes(l.id))
  const problem = actionError ?? view.error ?? view.notice
  const needs = actionError ? null : view.needs
  const started = view.status !== "idle"
  const toggleLabel = active ? "Stop" : started ? "Resume" : "Start"

  return (
    <>
      <WindowFrame ref={rootRef} tabIndex={-1} fill>
        {/* What is translated. */}
        <header className="flex shrink-0 items-center gap-1 px-2.5 pt-2.5 pb-1">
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
          <div className="h-7 min-w-3 flex-1" />
          {started && (
            <div className="pointer-events-none flex shrink-0 items-center gap-1.5 text-xs text-muted-foreground">
              <StatusDot status={view.status} />
              {view.downloadPercent !== null ? `${view.downloadPercent}%` : <Elapsed view={view} />}
            </div>
          )}
          <Tooltip>
            <TooltipTrigger asChild>
              <Button variant="ghost" size="icon-sm" className="text-muted-foreground" aria-label="Close" onClick={() => live.close()}>
                <X />
              </Button>
            </TooltipTrigger>
            <TooltipContent collisionPadding={MENU_MARGIN}>End session and close (Esc)</TooltipContent>
          </Tooltip>
        </header>

        {lines.length > 0 ? (
          <Lines
            key={view.sessionId}
            lines={lines}
            both={hasBothSources(lines)}
            sourceLanguage={view.sourceLanguage}
            targetLanguage={view.targetLanguage}
          />
        ) : (
          !(problem && !active) && <Empty view={view} />
        )}

        {problem && (
          <div className={cn("overflow-y-auto px-3 pt-1", lines.length > 0 || active ? "max-h-1/3 shrink-0" : "min-h-0 flex-1")}>
            <Alert className="flex flex-wrap items-center gap-x-2 gap-y-1 border-highlight/40 bg-highlight/20 py-1.5 text-foreground">
              <TriangleAlert className="shrink-0 self-start text-warning!" />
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

        {notesOpen && view.transcriptId !== null && (
          <div className="mx-3 mt-1 flex h-2/5 shrink-0 flex-col rounded-lg border bg-muted/40">
            <NotesField key={view.transcriptId} id={view.transcriptId} autoFocus className="min-h-0 flex-1 px-3 py-2 text-sm" />
          </div>
        )}

        {view.status === "listening" && <Meters options={options} />}

        <footer className="flex shrink-0 items-center gap-1 px-2.5 pt-1.5 pb-2.5">
          <SoundPicker options={options} systemAudio={!!support?.systemAudio} margin={MENU_MARGIN} onChange={configure} />
          <div className="h-7 min-w-3 flex-1" />
          <BarButton
            label="Notes"
            pressed={notesOpen}
            disabled={view.transcriptId === null}
            onClick={() => setNotesOpen(!notesOpen)}
          >
            <NotebookPen />
          </BarButton>
          <BarButton
            label="Records"
            onClick={() => run(transcripts.open((lines.length > 0 && view.transcriptId) || undefined))}
          >
            <History />
          </BarButton>
          <Tooltip>
            <TooltipTrigger asChild>
              <Button size="icon-sm" className="ml-1" aria-label={toggleLabel} onClick={toggle}>
                {active ? <Square className="size-3 fill-current" /> : <Play className="size-3.5 fill-current" />}
              </Button>
            </TooltipTrigger>
            <TooltipContent collisionPadding={MENU_MARGIN}>{toggleLabel} (Space)</TooltipContent>
          </Tooltip>
        </footer>
      </WindowFrame>
      <ResizeHandles />
    </>
  )
}

function BarButton({
  label,
  pressed,
  disabled,
  onClick,
  children,
}: {
  label: string
  pressed?: boolean
  disabled?: boolean
  onClick: () => void
  children: ReactNode
}) {
  return (
    <Tooltip>
      <TooltipTrigger asChild>
        <Button
          variant={pressed ? "secondary" : "ghost"}
          size="icon-sm"
          className={cn(!pressed && "text-muted-foreground")}
          aria-label={label}
          aria-pressed={pressed}
          disabled={disabled}
          onClick={onClick}
        >
          {children}
        </Button>
      </TooltipTrigger>
      <TooltipContent collisionPadding={MENU_MARGIN}>{label}</TooltipContent>
    </Tooltip>
  )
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
            <Button variant="ghost" size="sm" className="min-w-0 shrink gap-1 px-1.5" aria-label={tooltip}>
              {label}
              <ChevronDown className="size-3! text-muted-foreground/70" />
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

function StatusDot({ status }: { status: LiveView["status"] }) {
  if (status === "preparing") return <Spinner className="pointer-events-none size-3" />
  const listening = status === "listening"
  return (
    <span
      role="img"
      aria-label={listening ? "Listening" : "Stopped"}
      className={cn(
        "pointer-events-none size-2 rounded-full",
        listening ? "bg-destructive motion-safe:animate-pulse" : "bg-muted-foreground/40",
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
  const percent = view.downloadPercent
  const [title, hint] =
    percent !== null
      ? [`Downloading the speech model… ${percent}%`, "This happens once and takes about 40 MB per language."]
      : view.status === "preparing"
      ? ["Preparing to listen…", "macOS may ask you to allow LangSweet to listen."]
      : view.status === "listening"
        ? ["Listening…", view.audio === "microphone" ? "Start speaking." : "Join a call or play a video."]
        : ["Paused", "Press Space to start listening."]
  return (
    <div className="flex min-h-0 flex-1 flex-col items-center justify-center gap-1 px-6 text-center *:pointer-events-none">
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
      {percent !== null && (
        <div className="mt-2 h-1 w-48 overflow-hidden rounded-full bg-muted">
          <div className="h-full rounded-full bg-primary transition-[width]" style={{ width: `${percent}%` }} />
        </div>
      )}
    </div>
  )
}
