import { Check, ChevronDown } from "lucide-react"
import { useEffect, useRef, useState } from "react"

import { Button } from "@/components/ui/button"
import { Input } from "@/components/ui/input"
import { Popover, PopoverContent, PopoverTrigger } from "@/components/ui/popover"
import { Spinner } from "@/components/ui/spinner"
import { app, type ModelInfo } from "@/lib/ipc"
import { cn } from "@/lib/utils"

type Option = { id: string; title: string; detail?: string }

/**
 * Picks one of the models the provider lists (its `/models` endpoint), fetched each time the
 * list opens. A typed ID that is not listed can be used too, once the list has loaded or failed.
 */
export function ModelPicker({
  profileId,
  value,
  defaultModel,
  disabled,
  label = "Model",
  onChange,
}: {
  profileId: string
  /** Empty = the default. */
  value: string
  /** The model an empty value means, if there is one. */
  defaultModel?: string
  disabled?: boolean
  /** For screen readers. */
  label?: string
  onChange: (model: string) => void
}) {
  const [open, setOpen] = useState(false)
  const [models, setModels] = useState<ModelInfo[] | null>(null)
  const [error, setError] = useState("")
  const [query, setQuery] = useState("")
  const [active, setActive] = useState(0)
  const activeRef = useRef<HTMLDivElement>(null)

  useEffect(() => {
    if (!open) return
    let live = true
    setModels(null)
    setError("")
    setQuery("")
    setActive(0)
    app.profileModels(profileId).then(
      (list) => live && setModels(list),
      (e) => live && setError(String(e)),
    )
    return () => {
      live = false
    }
  }, [open, profileId])

  useEffect(() => {
    // Braces matter: newer engines return a promise here, which React would call as a cleanup.
    activeRef.current?.scrollIntoView({ block: "nearest" })
  }, [active])

  const typed = query.trim()
  const words = typed.toLowerCase().split(/\s+/)
  const options: Option[] = (models ?? [])
    .filter((m) => words.every((w) => `${m.id} ${m.name ?? ""}`.toLowerCase().includes(w)))
    .map((m) => ({ id: m.id, title: m.name ?? m.id, detail: m.name && m.name !== m.id ? m.id : undefined }))
  if (!typed && defaultModel) options.unshift({ id: "", title: "Default", detail: defaultModel })
  // Not while loading: Enter would then save half a name instead of picking the match.
  const settled = models !== null || error !== ""
  if (typed && settled && !models?.some((m) => m.id === typed)) options.push({ id: typed, title: `Use “${typed}”` })

  const pick = (id: string) => {
    setOpen(false)
    if (id !== value) onChange(id)
  }

  const onKeyDown = (e: React.KeyboardEvent) => {
    const step = { ArrowDown: 1, ArrowUp: -1 }[e.key]
    if (step) {
      e.preventDefault()
      setActive((i) => Math.max(0, Math.min(options.length - 1, i + step)))
    } else if (e.key === "Enter" && !e.nativeEvent.isComposing && options[active]) {
      e.preventDefault()
      pick(options[active].id)
    }
  }

  return (
    <Popover open={open} onOpenChange={setOpen}>
      <PopoverTrigger asChild>
        <Button variant="outline" className="w-56 justify-between font-normal" disabled={disabled} aria-label={label}>
          <span className={cn("truncate", !value && "text-muted-foreground")}>{value || defaultModel || "Choose a model"}</span>
          <ChevronDown className="text-muted-foreground" />
        </Button>
      </PopoverTrigger>
      <PopoverContent align="end" className="w-80 p-1">
        <Input
          autoFocus
          value={query}
          placeholder="Search or enter a model ID"
          aria-label="Search models"
          onChange={(e) => {
            setQuery(e.target.value)
            setActive(0)
          }}
          onKeyDown={onKeyDown}
        />
        <div role="listbox" aria-label="Models" className="mt-1 max-h-64 overflow-y-auto">
          {options.map((option, i) => (
            <div
              key={option.id}
              ref={i === active ? activeRef : undefined}
              role="option"
              aria-selected={option.id === value}
              className={cn("flex items-center gap-2 rounded-md px-2 py-1.5", i === active && "bg-accent text-accent-foreground")}
              onPointerMove={() => i !== active && setActive(i)}
              onClick={() => pick(option.id)}
            >
              <div className="min-w-0 flex-1">
                <div className="truncate">{option.title}</div>
                {option.detail && <div className="truncate text-xs text-muted-foreground">{option.detail}</div>}
              </div>
              {option.id === value && <Check className="size-4 shrink-0" />}
            </div>
          ))}
          {error ? (
            <div className="selectable px-2 py-1.5 text-xs whitespace-pre-wrap text-destructive">Could not load the models: {error}</div>
          ) : !models ? (
            <div className="flex items-center gap-2 px-2 py-1.5 text-xs text-muted-foreground">
              <Spinner /> Loading models…
            </div>
          ) : (
            options.length === 0 && <div className="px-2 py-1.5 text-xs text-muted-foreground">No models found.</div>
          )}
        </div>
      </PopoverContent>
    </Popover>
  )
}
