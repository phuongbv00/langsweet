import { ArrowDown, Mic } from "lucide-react"
import { memo, useEffect, useLayoutEffect, useRef, useState } from "react"

import { Button } from "@/components/ui/button"
import type { LiveLine } from "@/lib/ipc"
import { cn } from "@/lib/utils"

/** Closer than this to the end (px) counts as reading the newest line. */
const END = 24

/** The transcript. It follows the newest line until the user scrolls up. */
export const Lines = memo(function Lines({
  lines,
  both,
  sourceLanguage,
  targetLanguage,
}: {
  lines: LiveLine[]
  /** Some were heard from the computer and some from the microphone. */
  both: boolean
  sourceLanguage: string
  targetLanguage: string
}) {
  const scroller = useRef<HTMLDivElement>(null)
  const content = useRef<HTMLDivElement>(null)
  const lastTop = useRef(0)
  const followingRef = useRef(true)
  const [following, setFollowing] = useState(true)

  const follow = (value: boolean) => {
    followingRef.current = value
    setFollowing(value)
  }

  const toEnd = () => {
    const el = scroller.current
    if (el) el.scrollTop = el.scrollHeight
  }

  // New text, a longer translation or another window size: stay at the end.
  useLayoutEffect(() => {
    const observer = new ResizeObserver(() => followingRef.current && toEnd())
    observer.observe(scroller.current!)
    observer.observe(content.current!)
    return () => observer.disconnect()
  }, [])

  // Only moving up is the user leaving the end; growing text also puts it out of reach.
  const onScroll = () => {
    const el = scroller.current!
    const up = el.scrollTop < lastTop.current
    lastTop.current = el.scrollTop
    if (el.scrollHeight - el.scrollTop - el.clientHeight < END) follow(true)
    else if (up) follow(false)
  }

  return (
    <div className="relative min-h-0 flex-1">
      <div ref={scroller} onScroll={onScroll} className="h-full overflow-y-auto">
        <div ref={content} className="px-4 pt-1 pb-3">
          {lines.map((line) => (
            <Line key={line.id} line={line} marked={both && line.heardFrom === "microphone"} sourceLanguage={sourceLanguage} targetLanguage={targetLanguage} />
          ))}
        </div>
      </div>
      {!following && (
        <Button
          variant="outline"
          size="xs"
          className="absolute bottom-2 left-1/2 -translate-x-1/2 rounded-full shadow-md active:not-aria-[haspopup]:translate-y-0 dark:bg-popover dark:hover:bg-muted"
          onClick={() => {
            follow(true)
            toEnd()
          }}
        >
          <ArrowDown /> Latest
        </Button>
      )}
    </div>
  )
})

const MAIN = "text-[15px] leading-relaxed font-medium"

const Line = memo(function Line({
  line,
  marked,
  sourceLanguage,
  targetLanguage,
}: {
  line: LiveLine
  /** Show that it comes from the microphone. */
  marked: boolean
  sourceLanguage: string
  targetLanguage: string
}) {
  const { source, tentative, translation, status, revised } = line
  const kept = status === "kept"

  return (
    // `lang` picks the right glyphs: Chinese and Japanese share code points.
    <div className="py-1.5 wrap-anywhere [contain-intrinsic-size:auto_4rem] [content-visibility:auto]">
      <p lang={line.language ?? sourceLanguage} dir="auto" className={kept ? MAIN : "text-[13px] leading-normal text-muted-foreground"}>
        {marked && <Mic role="img" aria-label="Microphone:" className="mr-1 inline size-3 align-baseline text-primary" />}
        {source}
        {tentative && <span className="italic opacity-60">{tentative}</span>}
      </p>
      {translation ? (
        <Translation text={translation} revised={revised} language={targetLanguage} />
      ) : status === "error" ? (
        <p className={MAIN}>
          <span className="text-xs text-muted-foreground/70">Not translated</span>
        </p>
      ) : kept ? null : (
        // Holds the place of the translation. It moves only while one is being made: a line
        // can wait for long.
        <p
          aria-hidden
          className={cn(
            MAIN,
            "text-muted-foreground/50 select-none",
            status === "translating" && "motion-safe:animate-pulse",
          )}
        >
          …
        </p>
      )}
    </div>
  )
})

function Translation({ text, revised, language }: { text: string; revised: boolean; language: string }) {
  const ref = useRef<HTMLSpanElement>(null)
  const shown = useRef(text)

  // A corrected translation lights up briefly, so the change is noticed.
  useEffect(() => {
    if (shown.current === text) return
    shown.current = text
    if (!revised || window.matchMedia("(prefers-reduced-motion: reduce)").matches) return
    const highlight = ref.current?.animate(
      [{ backgroundColor: "rgb(255 193 168 / 0.5)" }, { backgroundColor: "rgb(255 193 168 / 0)" }],
      { duration: 1600, easing: "ease-out" },
    )
    return () => highlight?.cancel()
  }, [text, revised])

  return (
    <p lang={language} dir="auto" className={MAIN}>
      <span ref={ref} className="rounded-sm box-decoration-clone">
        {text}
      </span>
    </p>
  )
}
