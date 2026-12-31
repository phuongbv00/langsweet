import { useEffect, useRef, useState } from "react"

import { live } from "@/lib/ipc"
import { cn } from "@/lib/utils"

/** The user's notes about talk `id`, saved with each change. */
export function NotesField({ id, autoFocus, className }: { id: number; autoFocus?: boolean; className?: string }) {
  /** null until they are loaded. */
  const [text, setText] = useState<string | null>(null)
  const [error, setError] = useState<string | null>(null)
  const field = useRef<HTMLTextAreaElement>(null)

  useEffect(() => {
    let gone = false
    // Asked again when the window is used again: they can be written in the popup and in Records.
    const load = () =>
      live.notes(id).then(
        (notes) => !gone && setText(notes),
        (e) => !gone && setError(String(e)),
      )
    load()
    window.addEventListener("focus", load)
    return () => {
      gone = true
      window.removeEventListener("focus", load)
    }
  }, [id])

  const loaded = text !== null
  useEffect(() => {
    if (loaded && autoFocus) field.current?.focus()
  }, [loaded, autoFocus])

  return (
    <>
      <textarea
        ref={field}
        aria-label="Notes"
        value={text ?? ""}
        disabled={!loaded}
        onChange={(e) => {
          setText(e.target.value)
          live.saveNotes(id, e.target.value).then(
            () => setError(null),
            (e) => setError(String(e)),
          )
        }}
        placeholder="Write notes here. They are saved with this session and included in its recap."
        className={cn("w-full resize-none bg-transparent outline-none select-text placeholder:text-muted-foreground/70", className)}
      />
      {error && <p className="px-3 pb-2 text-xs text-destructive">{error}</p>}
    </>
  )
}
