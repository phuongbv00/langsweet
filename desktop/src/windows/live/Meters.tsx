import { Mic, Volume2 } from "lucide-react"
import { useEffect, useRef } from "react"

import { live, type LiveLevel, type LiveOptions } from "@/lib/ipc"
import { cn } from "@/lib/utils"

import { microphoneOf, useMicrophones } from "./SoundPicker"

const BARS = [0.08, 0.28, 0.48, 0.68, 0.88]

/** What is being heard right now, each with how loud it is. */
export function Meters({ options }: { options: LiveOptions }) {
  const { microphones } = useMicrophones()
  const { audio, microphone } = options
  const name = microphoneOf(microphones, microphone)?.name ?? "Microphone"
  return (
    <div className="pointer-events-none flex shrink-0 items-center gap-4 px-4 pt-1.5 text-xs text-muted-foreground">
      {audio !== "microphone" && <Meter source="system" name={audio === "both" ? "Computer audio" : "Computer audio"} />}
      {audio !== "system" && <Meter source="microphone" name={name} />}
    </div>
  )
}

function Meter({ source, name }: { source: LiveLevel["source"]; name: string }) {
  const bars = useRef<HTMLSpanElement>(null)
  // Straight to the page: ten times a second is too often to render for.
  useEffect(() => {
    const unlisten = live.onLevel((heard) => {
      if (heard.source !== source) return
      Array.from(bars.current?.children ?? []).forEach((bar, i) => bar.toggleAttribute("data-on", heard.level > BARS[i]))
    })
    return () => void unlisten.then((stop) => stop())
  }, [source])

  const Icon = source === "system" ? Volume2 : Mic
  return (
    <div className={cn("flex min-w-0 items-center gap-1.5", source === "system" && "shrink-0")}>
      <Icon className="size-3.5 shrink-0" />
      <span className="truncate">{name}</span>
      <span ref={bars} aria-hidden className="flex shrink-0 items-end gap-0.5">
        {BARS.map((least, i) => (
          <span
            key={least}
            style={{ height: 4 + i * 2 }}
            className="w-[3px] rounded-full bg-muted-foreground/25 transition-colors data-on:bg-primary"
          />
        ))}
      </span>
    </div>
  )
}
