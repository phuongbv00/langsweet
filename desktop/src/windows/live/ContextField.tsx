import { useEffect, useRef, useState } from "react"

import { cn } from "@/lib/utils"

/** The note about the talk. It is saved when the field loses focus or goes away, not on each key press. */
export function ContextField({
  id,
  value,
  onSave,
  className,
}: {
  id?: string
  value: string
  onSave: (value: string) => void
  className?: string
}) {
  /** null while there is nothing unsaved. */
  const [draft, setDraft] = useState<string | null>(null)

  const save = () => {
    if (draft !== null && draft !== value) onSave(draft)
    setDraft(null)
  }

  const latest = useRef(save)
  useEffect(() => {
    latest.current = save
  })
  useEffect(() => () => latest.current(), [])

  return (
    <textarea
      id={id}
      value={draft ?? value}
      onChange={(e) => setDraft(e.target.value)}
      onBlur={save}
      placeholder="Weekly meeting about the Sakura project. Speakers: Tanaka, Linh. “Honban” means production."
      className={cn(
        "w-full resize-none rounded-lg border border-input bg-transparent px-2.5 py-2 text-sm outline-none select-text",
        "placeholder:text-muted-foreground focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/50 dark:bg-input/30",
        className,
      )}
    />
  )
}
