import { ChevronDown, Mic, Users, Video } from "lucide-react"
import { useCallback, useEffect, useState } from "react"

import { Button } from "@/components/ui/button"
import {
  DropdownMenu,
  DropdownMenuCheckboxItem,
  DropdownMenuContent,
  DropdownMenuLabel,
  DropdownMenuRadioGroup,
  DropdownMenuRadioItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu"
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip"
import { live, type LiveAudio, type LiveMicrophone, type LiveOptions } from "@/lib/ipc"

const DEFAULT = "default"

type Place = "online" | "room"

/** Where the talk is: that decides what has to be listened to. */
export const PLACES: { id: Place; name: string; about: string }[] = [
  { id: "online", name: "Online", about: "Teams, Google Meet, videos" },
  { id: "room", name: "In person", about: "People in the same room" },
]

export const placeOf = (audio: LiveAudio): Place => (audio === "microphone" ? "room" : "online")

/** Online, the user's own voice is heard too if the microphone was in use before. */
export const audioAt = (place: Place, before: LiveAudio): LiveAudio =>
  place === "room" ? "microphone" : before === "microphone" ? "both" : before

/** A new device may take this long to tell that it has a microphone, in ms. */
const SETTLING = 1500

/** The microphones that are connected, also when that changes. `refresh` asks again. */
export function useMicrophones() {
  const [microphones, setMicrophones] = useState<LiveMicrophone[]>([])
  const refresh = useCallback(() => {
    live.microphones().then(setMicrophones, (e) => console.warn(e))
  }, [])
  useEffect(() => {
    refresh()
    let timer = 0
    const unlisten = live.onMicrophones(() => {
      refresh()
      clearTimeout(timer)
      timer = window.setTimeout(refresh, SETTLING)
    })
    return () => {
      clearTimeout(timer)
      unlisten.then((stop) => stop())
    }
  }, [refresh])
  return { microphones, refresh }
}

/** The one in use; `undefined` when there is none. */
export const microphoneOf = (microphones: LiveMicrophone[], id: string | null) =>
  microphones.find((m) => m.id === id) ?? microphones.find((m) => m.isDefault)

/** Whether the talk is online or in the room, and the microphone. */
export function SoundPicker({
  options,
  systemAudio,
  margin,
  onChange,
}: {
  options: LiveOptions
  /** Whether this computer lets its sound be heard. */
  systemAudio: boolean
  margin: number
  onChange: (change: Pick<LiveOptions, "audio" | "microphone">) => void
}) {
  const { microphones, refresh } = useMicrophones()
  const { audio } = options
  const place = placeOf(audio)
  const microphone = audio !== "system"
  const used = microphoneOf(microphones, options.microphone)
  const byDefault = microphones.find((m) => m.isDefault)
  const microphoneName = used?.name ?? "microphone"
  const label = {
    system: "Online: computer audio",
    both: `Online: computer audio and ${microphoneName}`,
    microphone: `In person: ${microphoneName}`,
  }[audio]
  // The menu stays open where a choice brings up another one.
  const stay = (event: Event) => event.preventDefault()

  return (
    <DropdownMenu onOpenChange={(open) => open && refresh()}>
      <Tooltip>
        <TooltipTrigger asChild>
          <DropdownMenuTrigger asChild>
            <Button variant="ghost" size="sm" className="min-w-0 shrink gap-1 px-1.5 text-xs text-muted-foreground" aria-label={label}>
              {place === "online" ? <Video /> : <Users />}
              <span className="truncate">{PLACES.find((p) => p.id === place)?.name}</span>
              {audio === "both" && <Mic className="size-3!" />}
              <ChevronDown className="size-3! text-muted-foreground/70" />
            </Button>
          </DropdownMenuTrigger>
        </TooltipTrigger>
        <TooltipContent collisionPadding={margin}>{label}</TooltipContent>
      </Tooltip>
      <DropdownMenuContent
        collisionPadding={margin}
        className="max-h-[min(30rem,var(--radix-dropdown-menu-content-available-height))] w-68"
        onCloseAutoFocus={(e) => e.preventDefault()}
      >
        <DropdownMenuLabel>Session type</DropdownMenuLabel>
        <DropdownMenuRadioGroup
          value={place}
          onValueChange={(next) => onChange({ audio: audioAt(next as Place, audio), microphone: options.microphone })}
        >
          {PLACES.map(({ id, name, about }) => (
            <DropdownMenuRadioItem key={id} value={id} disabled={id === "online" && !systemAudio} onSelect={stay}>
              {id === "online" ? <Video /> : <Users />}
              <div className="min-w-0">
                {name}
                <p className="text-xs text-muted-foreground">{about}</p>
              </div>
            </DropdownMenuRadioItem>
          ))}
        </DropdownMenuRadioGroup>
        {place === "online" && (
          <>
            <DropdownMenuSeparator />
            <DropdownMenuCheckboxItem
              checked={audio === "both"}
              onSelect={stay}
              onCheckedChange={(on) => onChange({ audio: on ? "both" : "system", microphone: options.microphone })}
            >
              <Mic />
              <div className="min-w-0">
                Include my voice
                <p className="text-xs text-muted-foreground">Also listens to your microphone</p>
              </div>
            </DropdownMenuCheckboxItem>
          </>
        )}
        {microphone && (
          <>
            <DropdownMenuSeparator />
            <DropdownMenuLabel>{microphones.length > 0 ? "Microphone" : "No microphone connected"}</DropdownMenuLabel>
            {microphones.length > 0 && (
              <DropdownMenuRadioGroup
                value={options.microphone && used?.id === options.microphone ? options.microphone : DEFAULT}
                onValueChange={(next) => onChange({ audio: options.audio, microphone: next === DEFAULT ? null : next })}
              >
                <DropdownMenuRadioItem value={DEFAULT}>
                  <div className="min-w-0">
                    Automatic
                    <p className="truncate text-xs text-muted-foreground">Follows macOS{byDefault && `: ${byDefault.name}`}</p>
                  </div>
                </DropdownMenuRadioItem>
                {microphones.map((m) => (
                  <DropdownMenuRadioItem key={m.id} value={m.id}>
                    <span className="truncate">{m.name}</span>
                    {m.bluetooth && <span className="shrink-0 text-xs text-muted-foreground">Bluetooth</span>}
                  </DropdownMenuRadioItem>
                ))}
              </DropdownMenuRadioGroup>
            )}
          </>
        )}
      </DropdownMenuContent>
    </DropdownMenu>
  )
}
