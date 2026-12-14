import { useEffect, useState } from "react"

import { Button } from "@/components/ui/button"
import { acceleratorFromEvent, displayAccelerator } from "./accelerator"

/** Click, then press the new shortcut (must include Ctrl, Alt or ⌘). Esc cancels. */
export function HotkeyRecorder({
  value,
  onChange,
  onRecordingChange,
}: {
  value: string
  onChange: (accelerator: string) => void
  onRecordingChange: (recording: boolean) => void
}) {
  const [recording, setRecording] = useState(false)

  const setRecordingState = (next: boolean) => {
    setRecording(next)
    onRecordingChange(next)
  }

  useEffect(() => {
    if (!recording) return
    const onKey = (event: KeyboardEvent) => {
      event.preventDefault()
      event.stopPropagation()
      if (event.key === "Escape") {
        setRecordingState(false)
        return
      }
      const accelerator = acceleratorFromEvent(event)
      if (accelerator) {
        onChange(accelerator)
        setRecordingState(false)
      }
    }
    const onBlur = () => setRecordingState(false)
    window.addEventListener("keydown", onKey, true)
    window.addEventListener("blur", onBlur)
    return () => {
      window.removeEventListener("keydown", onKey, true)
      window.removeEventListener("blur", onBlur)
    }
  })

  return (
    <Button
      variant={recording ? "default" : "secondary"}
      className="min-w-32 font-mono"
      onClick={() => setRecordingState(!recording)}
    >
      {recording ? "Press shortcut…" : displayAccelerator(value)}
    </Button>
  )
}
