import { convertFileSrc } from "@tauri-apps/api/core"
import { getCurrentWindow } from "@tauri-apps/api/window"
import { writeText } from "@tauri-apps/plugin-clipboard-manager"
import { AudioLines, Check, Copy, Download, FileText, Mic, Pause, Play, RefreshCw, Trash2, TriangleAlert, X } from "lucide-react"
import { type ReactNode, type Ref, useCallback, useEffect, useImperativeHandle, useMemo, useRef, useState } from "react"

import { Alert, AlertDescription } from "@/components/ui/alert"
import { Button } from "@/components/ui/button"
import { Spinner } from "@/components/ui/spinner"
import { Logo } from "@/components/Logo"
import { WindowFrame } from "@/components/WindowFrame"
import { app, live, type LiveLine, type MinutesView, type Transcript, type TranscriptInfo, transcripts } from "@/lib/ipc"
import { hasBothSources } from "@/lib/lines"
import { renderMarkdown } from "@/lib/markdown"
import { cn } from "@/lib/utils"
import { NotesField } from "@/windows/live/NotesField"

type Tab = "minutes" | "transcript" | "notes"

const TABS: Record<Tab, string> = { minutes: "Recap", transcript: "Transcript", notes: "Notes" }

const dateTime = (id: number) =>
  new Date(id).toLocaleString(undefined, { dateStyle: "medium", timeStyle: "short" })

const pad = (n: number) => String(n).padStart(2, "0")

function clock(ms: number) {
  const seconds = Math.floor(ms / 1000)
  const hours = Math.floor(seconds / 3600)
  const minutes = Math.floor(seconds / 60) % 60
  return hours > 0 ? `${hours}:${pad(minutes)}:${pad(seconds % 60)}` : `${minutes}:${pad(seconds % 60)}`
}

/** The transcript as plain text, which is also fine Markdown. */
const plain = (lines: LiveLine[]) => {
  const both = hasBothSources(lines)
  return lines
    .map((l) => {
      const from = both && l.heardFrom === "microphone" ? "(mic) " : ""
      return [`[${clock(l.startMs)}] ${from}${l.source}`, l.translation].filter(Boolean).join("  \n")
    })
    .join("\n\n")
}

/** Every saved talk: what was said, and its minutes once someone asks for them. */
export function Transcripts() {
  const [list, setList] = useState<TranscriptInfo[] | null>(null)
  const [selected, setSelected] = useState<number | null>(() => Number(window.location.hash.slice(1)) || null)
  const [error, setError] = useState<string | null>(null)

  const reload = useCallback(
    () =>
      transcripts
        .list()
        .then(setList)
        .catch((e) => {
          setList((current) => current ?? [])
          setError(String(e))
        }),
    [],
  )

  useEffect(() => {
    const unlisten = [transcripts.onChanged(reload), transcripts.onSelect(setSelected)]
    // The window is created hidden; it is shown once it has its content (see Settings.tsx).
    const win = getCurrentWindow()
    reload().then(() => win.show().then(() => win.setFocus()).catch(() => {}))
    return () => unlisten.forEach((p) => p.then((f) => f()))
  }, [reload])

  useEffect(() => {
    const onKey = (event: KeyboardEvent) => event.key === "Escape" && getCurrentWindow().close()
    window.addEventListener("keydown", onKey)
    return () => window.removeEventListener("keydown", onKey)
  }, [])

  if (!list) return null
  const current = list.find((t) => t.id === selected) ?? list[0]

  return (
    <WindowFrame fill>
      <header data-tauri-drag-region className="flex h-12 shrink-0 items-center justify-between border-b pr-2.5 pl-5">
        <h1 data-tauri-drag-region className="flex items-center gap-2.5 text-[15px] font-semibold">
          <Logo className="pointer-events-none h-5.5" />
          Records
        </h1>
        <Button variant="ghost" size="icon-sm" aria-label="Close" onClick={() => getCurrentWindow().close()}>
          <X />
        </Button>
      </header>

      {error && <Problem text={error} className="m-3 mb-0" />}
      {!current ? (
        <Notice icon={<AudioLines />} title="No records yet">
          Your live translation sessions appear here, each with its transcript, recording, notes and recap.
        </Notice>
      ) : (
        <div className="flex min-h-0 flex-1">
          <nav className="flex w-64 shrink-0 flex-col gap-0.5 overflow-y-auto border-r p-2">
            {list.map((item) => (
              <button
                key={item.id}
                onClick={() => setSelected(item.id)}
                aria-current={item.id === current.id}
                className={cn(
                  "flex shrink-0 flex-col gap-0.5 rounded-lg px-3 py-2 text-left transition-colors",
                  item.id === current.id ? "bg-accent text-accent-foreground" : "hover:bg-accent/60",
                )}
              >
                <span className="line-clamp-2 text-sm wrap-anywhere">{item.title || "Untitled"}</span>
                <span className="flex items-center gap-1.5 text-xs text-muted-foreground">
                  {item.current && <span className="size-1.5 rounded-full bg-destructive" role="img" aria-label="In progress" />}
                  <span className="truncate">{dateTime(item.id)}</span>
                  <span className="tabular-nums">{clock(item.durationMs)}</span>
                  {item.hasMinutes && <FileText className="size-3 shrink-0" aria-label="Has a recap" />}
                </span>
              </button>
            ))}
          </nav>
          <Detail
            key={current.id}
            info={current}
            onDelete={() =>
              transcripts
                .remove(current.id)
                .then(() => {
                  setError(null)
                  return reload()
                })
                .catch((e) => setError(String(e)))
            }
          />
        </div>
      )}
    </WindowFrame>
  )
}

function Detail({ info, onDelete }: { info: TranscriptInfo; onDelete: () => void }) {
  const [transcript, setTranscript] = useState<Transcript | null>(null)
  const [writing, setWriting] = useState<MinutesView | null>(null)
  const [tab, setTab] = useState<Tab>(info.hasMinutes ? "minutes" : "transcript")
  const [error, setError] = useState<string | null>(null)
  const [done, setDone] = useState<"copied" | "exported" | null>(null)
  const [confirming, setConfirming] = useState(false)
  const player = useRef<PlayerHandle>(null)

  useEffect(() => {
    let gone = false
    const load = () =>
      transcripts.get(info.id).then(
        (next) => {
          if (gone) return
          setTranscript(next)
          setWriting(next.writing)
          if (next.writing) setTab("minutes")
        },
        (e) => !gone && setError(String(e)),
      )
    const unlisten = [
      // Not `load`: it would jump back to the minutes each time the running talk is saved.
      transcripts.onChanged(() => transcripts.get(info.id).then((next) => !gone && setTranscript(next), () => {})),
      transcripts.onMinutes((view) => view.transcriptId === info.id && setWriting(view)),
    ]
    Promise.all(unlisten).then(load)
    return () => {
      gone = true
      unlisten.forEach((p) => p.then((f) => f()))
    }
  }, [info.id])

  useEffect(() => {
    if (!done && !confirming) return
    const timer = window.setTimeout(() => {
      setDone(null)
      setConfirming(false)
    }, 2500)
    return () => window.clearTimeout(timer)
  }, [done, confirming])

  const run = (action: Promise<unknown>) => {
    setError(null)
    return action.catch((e) => setError(String(e)))
  }

  const write = () => {
    setTab("minutes")
    run(transcripts.writeMinutes(info.id))
  }
  const cancel = () => run(transcripts.cancelMinutes().then(() => setWriting(null)))

  const busy = writing?.status === "writing"
  // While new minutes are written they are shown; after a failure, the ones from before.
  const minutes = busy || writing?.status === "done" ? writing.text : (transcript?.minutes?.text ?? "")
  const outdated = !busy && transcript?.minutes && transcript.lines.length > transcript.minutes.lines
  const text = tab === "minutes" ? minutes : transcript ? plain(transcript.lines) : ""
  const usable = !!text && !(tab === "minutes" && busy)

  const copy = () => run(writeText(text).then(() => setDone("copied")))
  const exportFile = async () => {
    if (!transcript) return
    const notes = (await live.notes(info.id).catch(() => "")).trim()
    const d = new Date(info.id)
    const day = `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`
    const heading = `${dateTime(info.id)} · ${clock(info.durationMs)}`
    const parts = [
      `*${heading}*`,
      minutes && !busy ? minutes : `# ${info.title || "Transcript"}`,
      ...(notes ? [`## Notes\n\n${notes}`] : []),
      `## Transcript\n\n${plain(transcript.lines)}`,
    ]
    run(transcripts.export(`${day} ${info.title}`, parts.join("\n\n") + "\n").then(() => setDone("exported")))
  }

  return (
    <main className="flex min-w-0 flex-1 flex-col">
      <div className="flex shrink-0 items-center gap-1 px-5 pt-3 pb-2">
        <div role="tablist" className="flex rounded-lg bg-muted p-0.5">
          {(Object.keys(TABS) as Tab[]).map((id) => (
            <button
              key={id}
              role="tab"
              aria-selected={tab === id}
              onClick={() => setTab(id)}
              className={cn(
                "h-7 rounded-md px-3 text-sm transition-colors",
                tab === id ? "bg-background font-medium shadow-xs" : "text-muted-foreground hover:text-foreground",
              )}
            >
              {TABS[id]}
            </button>
          ))}
        </div>
        <div className="flex-1" />
        {tab !== "notes" && (
          <Button variant="ghost" size="sm" disabled={!usable} onClick={copy}>
            {done === "copied" ? <Check /> : <Copy />}
            {done === "copied" ? "Copied" : "Copy"}
          </Button>
        )}
        <Button
          variant="ghost"
          size="sm"
          disabled={!transcript || busy}
          title="Save the recap, notes and transcript to Downloads as a Markdown file"
          onClick={exportFile}
        >
          {done === "exported" ? <Check /> : <Download />}
          {done === "exported" ? "Saved" : "Save file"}
        </Button>
        <Button
          variant="ghost"
          size={confirming ? "sm" : "icon-sm"}
          className={cn(confirming && "text-destructive")}
          disabled={info.current}
          title={info.current ? "Close the live window before deleting this session" : "Delete"}
          aria-label="Delete"
          onClick={() => (confirming ? onDelete() : setConfirming(true))}
        >
          <Trash2 />
          {confirming && "Delete permanently?"}
        </Button>
      </div>

      {error && <Problem text={error} className="mx-5 mb-2" />}
      {tab === "transcript" ? (
        <TranscriptLines transcript={transcript} onTime={transcript?.audio ? (ms) => player.current?.play(ms) : undefined} />
      ) : tab === "notes" ? (
        <NotesField id={info.id} className="min-h-0 flex-1 px-5 pb-5 text-[15px] leading-relaxed" />
      ) : (
        <div className="flex min-h-0 flex-1 flex-col overflow-y-auto px-5 pb-5">
          {writing?.status === "error" && (
            <Problem text={writing.error ?? "The recap could not be written."} className="mb-3">
              {writing.needsSettings && (
                <Button size="xs" variant="secondary" onClick={() => app.openSettings("providers")}>
                  Open Settings
                </Button>
              )}
            </Problem>
          )}
          {minutes && <Markdown text={minutes} />}
          {busy ? (
            <div className="flex items-center gap-2 py-3 text-sm text-muted-foreground">
              <Spinner /> Writing the recap…
              <Button size="xs" variant="ghost" onClick={cancel}>
                Cancel
              </Button>
            </div>
          ) : minutes ? (
            <div className="mt-4 flex items-center gap-2 border-t pt-3 text-xs text-muted-foreground">
              <span className="flex-1">
                {outdated ? "The session continued after this recap was written." : "Written by AI. Verify important details."}
              </span>
              <Button size="xs" variant={outdated ? "secondary" : "ghost"} onClick={write}>
                <RefreshCw /> Write again
              </Button>
            </div>
          ) : (
            <Notice icon={<FileText />} title="No recap yet">
              <p>A summary with decisions, tasks and open questions. The transcript and your notes are sent to your AI service to write it.</p>
              <Button className="mt-3" disabled={!transcript} onClick={write}>
                Write recap
              </Button>
            </Notice>
          )}
        </div>
      )}
      {transcript?.audio && <Player key={transcript.audio} ref={player} path={transcript.audio} durationMs={info.durationMs} />}
    </main>
  )
}

type PlayerHandle = { play: (ms: number) => void }

/** Plays the sound of a talk. */
function Player({ path, durationMs, ref }: { path: string; durationMs: number; ref: Ref<PlayerHandle> }) {
  const audio = useRef<HTMLAudioElement>(null)
  const [playing, setPlaying] = useState(false)
  const [at, setAt] = useState(0)
  const [length, setLength] = useState(durationMs / 1000)
  const [failed, setFailed] = useState(false)

  const start = () => audio.current?.play().catch((e) => e.name !== "AbortError" && setFailed(true))
  const seek = (seconds: number) => {
    if (audio.current) audio.current.currentTime = seconds
    setAt(seconds)
  }
  useImperativeHandle(ref, () => ({
    play: (ms) => {
      seek(ms / 1000)
      start()
    },
  }))

  return (
    <div className="flex shrink-0 items-center gap-3 border-t px-5 py-2.5 text-xs text-muted-foreground tabular-nums">
      <audio
        ref={audio}
        src={convertFileSrc(path)}
        preload="metadata"
        onPlay={() => setPlaying(true)}
        onPause={() => setPlaying(false)}
        onTimeUpdate={(e) => setAt(e.currentTarget.currentTime)}
        onLoadedMetadata={(e) => Number.isFinite(e.currentTarget.duration) && setLength(e.currentTarget.duration)}
        onError={() => setFailed(true)}
      />
      {failed ? (
        "This recording cannot be played."
      ) : (
        <>
          <Button
            size="icon-sm"
            variant="secondary"
            aria-label={playing ? "Pause" : "Play the recording"}
            onClick={() => (playing ? audio.current?.pause() : start())}
          >
            {playing ? <Pause className="fill-current" /> : <Play className="fill-current" />}
          </Button>
          {clock(at * 1000)}
          <input
            type="range"
            aria-label="Position in the recording"
            min={0}
            max={length}
            step={0.1}
            value={Math.min(at, length)}
            onChange={(e) => seek(Number(e.target.value))}
            className="h-1 min-w-0 flex-1 accent-primary"
          />
          {clock(length * 1000)}
        </>
      )}
    </div>
  )
}

function TranscriptLines({
  transcript,
  onTime,
}: {
  transcript: Transcript | null
  /** Plays the recording from there. */
  onTime?: (ms: number) => void
}) {
  const both = !!transcript && hasBothSources(transcript.lines)
  return (
    <div className="selectable flex min-h-0 flex-1 flex-col gap-3 overflow-y-auto px-5 pb-5">
      {transcript?.lines.map((line) => (
        <div
          key={line.id}
          className="flex shrink-0 gap-3 [contain-intrinsic-size:auto_3rem] [content-visibility:auto]"
        >
          <button
            disabled={!onTime}
            title={onTime && "Play from here"}
            onClick={() => onTime?.(line.startMs)}
            className="w-12 shrink-0 self-start pt-0.5 text-right text-xs text-muted-foreground tabular-nums enabled:hover:text-primary enabled:hover:underline"
          >
            {clock(line.startMs)}
          </button>
          <div className="min-w-0 flex-1 wrap-anywhere">
            <p
              lang={line.language ?? transcript.sourceLanguage}
              className={cn(line.translation ? "text-[13px] text-muted-foreground" : "text-[15px]")}
            >
              {both && line.heardFrom === "microphone" && (
                <Mic role="img" aria-label="Microphone:" className="mr-1 inline size-3 align-baseline text-primary" />
              )}
              {line.source}
            </p>
            {line.translation && (
              <p lang={transcript.targetLanguage} className="text-[15px] leading-snug font-medium">
                {line.translation}
              </p>
            )}
          </div>
        </div>
      ))}
    </div>
  )
}

function Markdown({ text }: { text: string }) {
  const html = useMemo(() => renderMarkdown(text), [text])
  return (
    <div
      // Links would replace this window's page; minutes have none of their own.
      onClick={(event) => (event.target as HTMLElement).closest("a") && event.preventDefault()}
      className={cn(
        "selectable prose prose-theme max-w-none text-[15px] leading-relaxed",
        "prose-headings:mb-1.5 prose-headings:font-semibold prose-h1:mt-1 prose-h1:text-xl prose-h2:mt-5 prose-h2:text-base",
        "prose-p:my-2 prose-ul:my-1 prose-ol:my-1 prose-li:my-0.5",
      )}
      dangerouslySetInnerHTML={{ __html: html }}
    />
  )
}

function Problem({ text, className, children }: { text: string; className?: string; children?: ReactNode }) {
  return (
    <Alert className={cn("flex w-auto shrink-0 items-center gap-2 border-highlight/40 bg-highlight/20 py-2 text-foreground", className)}>
      <TriangleAlert className="shrink-0 text-warning!" />
      <AlertDescription className="selectable min-w-0 flex-1 text-foreground">{text}</AlertDescription>
      {children}
    </Alert>
  )
}

function Notice({ icon, title, children }: { icon: ReactNode; title: string; children: ReactNode }) {
  return (
    <div className="flex min-h-0 flex-1 flex-col items-center justify-center gap-1 px-10 text-center text-sm text-muted-foreground [&>svg]:mb-1 [&>svg]:size-5">
      {icon}
      <p className="text-foreground">{title}</p>
      <div className="flex max-w-sm flex-col items-center">{children}</div>
    </div>
  )
}
