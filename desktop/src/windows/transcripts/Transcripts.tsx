import { getCurrentWindow } from "@tauri-apps/api/window"
import { writeText } from "@tauri-apps/plugin-clipboard-manager"
import { AudioLines, Check, Copy, Download, FileText, RefreshCw, Trash2, TriangleAlert, X } from "lucide-react"
import { type ReactNode, useCallback, useEffect, useMemo, useState } from "react"

import { Alert, AlertDescription } from "@/components/ui/alert"
import { Button } from "@/components/ui/button"
import { Spinner } from "@/components/ui/spinner"
import { Logo } from "@/components/Logo"
import { WindowFrame } from "@/components/WindowFrame"
import { app, type LiveLine, type MinutesView, type Transcript, type TranscriptInfo, transcripts } from "@/lib/ipc"
import { renderMarkdown } from "@/lib/markdown"
import { cn } from "@/lib/utils"

type Tab = "minutes" | "transcript"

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
const plain = (lines: LiveLine[]) =>
  lines.map((l) => [`[${clock(l.startMs)}] ${l.source}`, l.translation].filter(Boolean).join("  \n")).join("\n\n")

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
          Transcripts
        </h1>
        <Button variant="ghost" size="icon-sm" aria-label="Close" onClick={() => getCurrentWindow().close()}>
          <X />
        </Button>
      </header>

      {error && <Problem text={error} className="m-3 mb-0" />}
      {!current ? (
        <Notice icon={<AudioLines />} title="No transcripts yet">
          Every talk you translate live is kept here.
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
                  {item.current && <span className="size-1.5 rounded-full bg-destructive" role="img" aria-label="Open in the popup" />}
                  <span className="truncate">{dateTime(item.id)}</span>
                  <span className="tabular-nums">{clock(item.durationMs)}</span>
                  {item.hasMinutes && <FileText className="size-3 shrink-0" aria-label="Has minutes" />}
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
  const exportFile = () => {
    if (!transcript) return
    const d = new Date(info.id)
    const day = `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`
    const heading = `${dateTime(info.id)} · ${clock(info.durationMs)}`
    const parts = [
      `*${heading}*`,
      minutes && !busy ? minutes : `# ${info.title || "Transcript"}`,
      `## Transcript\n\n${plain(transcript.lines)}`,
    ]
    run(transcripts.export(`${day} ${info.title}`, parts.join("\n\n") + "\n").then(() => setDone("exported")))
  }

  return (
    <main className="flex min-w-0 flex-1 flex-col">
      <div className="flex shrink-0 items-center gap-1 px-5 pt-3 pb-2">
        <div role="tablist" className="flex rounded-lg bg-muted p-0.5">
          {(["minutes", "transcript"] as const).map((id) => (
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
              {id === "minutes" ? "Minutes" : "Transcript"}
            </button>
          ))}
        </div>
        <div className="flex-1" />
        <Button variant="ghost" size="sm" disabled={!usable} onClick={copy}>
          {done === "copied" ? <Check /> : <Copy />}
          {done === "copied" ? "Copied" : "Copy"}
        </Button>
        <Button
          variant="ghost"
          size="sm"
          disabled={!transcript || busy}
          title="Save the minutes and the transcript as a Markdown file in Downloads"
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
          title={info.current ? "Close the live popup before you delete this talk" : "Delete"}
          aria-label="Delete"
          onClick={() => (confirming ? onDelete() : setConfirming(true))}
        >
          <Trash2 />
          {confirming && "Delete for good?"}
        </Button>
      </div>

      {error && <Problem text={error} className="mx-5 mb-2" />}
      {tab === "transcript" ? (
        <TranscriptLines transcript={transcript} />
      ) : (
        <div className="flex min-h-0 flex-1 flex-col overflow-y-auto px-5 pb-5">
          {writing?.status === "error" && (
            <Problem text={writing.error ?? "The minutes could not be written."} className="mb-3">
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
              <Spinner /> Writing the minutes…
              <Button size="xs" variant="ghost" onClick={cancel}>
                Cancel
              </Button>
            </div>
          ) : minutes ? (
            <div className="mt-4 flex items-center gap-2 border-t pt-3 text-xs text-muted-foreground">
              <span className="flex-1">
                {outdated ? "The talk went on after these minutes were written." : "Written by the model: check what matters."}
              </span>
              <Button size="xs" variant={outdated ? "secondary" : "ghost"} onClick={write}>
                <RefreshCw /> Write again
              </Button>
            </div>
          ) : (
            <Notice icon={<FileText />} title="No minutes yet">
              <p>Summary, decisions, tasks and open questions. The transcript is sent to your AI service to write them.</p>
              <Button className="mt-3" disabled={!transcript} onClick={write}>
                Write minutes
              </Button>
            </Notice>
          )}
        </div>
      )}
    </main>
  )
}

function TranscriptLines({ transcript }: { transcript: Transcript | null }) {
  return (
    <div className="selectable flex min-h-0 flex-1 flex-col gap-3 overflow-y-auto px-5 pb-5">
      {transcript?.lines.map((line) => (
        <div
          key={line.id}
          className="flex shrink-0 gap-3 [contain-intrinsic-size:auto_3rem] [content-visibility:auto]"
        >
          <span className="w-12 shrink-0 pt-0.5 text-right text-xs text-muted-foreground tabular-nums">
            {clock(line.startMs)}
          </span>
          <div className="min-w-0 flex-1 wrap-anywhere">
            <p
              lang={transcript.sourceLanguage}
              className={cn(line.translation ? "text-[13px] text-muted-foreground" : "text-[15px]")}
            >
              {line.source}
            </p>
            {line.translation && (
              <p lang={transcript.targetLanguage} className="text-[15px] leading-snug">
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
