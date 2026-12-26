import { writeText } from "@tauri-apps/plugin-clipboard-manager"
import { openUrl } from "@tauri-apps/plugin-opener"
import { ArrowRight, Check, Copy, Replace, TriangleAlert, X } from "lucide-react"
import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react"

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
import { app, type Language, type PopupState, selection } from "@/lib/ipc"
import { renderMarkdown } from "@/lib/markdown"
import { isMac } from "@/lib/theme"
import { cn } from "@/lib/utils"

const AUTO = "auto"
/** Tallest the language menu gets (`max-h-80`), in px. */
const MENU_HEIGHT = 320
const MENU_OFFSET = 4

export function Popup() {
  const [state, setState] = useState<PopupState | null>(null)
  const [languages, setLanguages] = useState<Language[]>([])
  const [copied, setCopied] = useState(false)
  const [replaceError, setReplaceError] = useState<string | null>(null)
  const [menuOpen, setMenuOpen] = useState(false)
  const rootRef = useRef<HTMLDivElement>(null)
  const triggerRef = useRef<HTMLButtonElement>(null)
  const menuOpenRef = useRef(false)

  // The window follows the content height, and grows while the language menu is open so
  // the menu is not cut off at the window's bottom edge.
  const fit = () => {
    const root = rootRef.current
    if (!root) return Promise.resolve()
    let height = root.getBoundingClientRect().height
    const trigger = triggerRef.current
    if (menuOpenRef.current && trigger) {
      height = Math.max(height, trigger.getBoundingClientRect().bottom + MENU_OFFSET + MENU_HEIGHT + FRAME_INSET)
    }
    return selection.resize(Math.ceil(height))
  }

  // Make the window tall enough before the menu opens, so it lays out below the trigger.
  const onMenuOpenChange = async (open: boolean) => {
    menuOpenRef.current = open
    if (open) await fit().catch(() => {})
    setMenuOpen(open)
    if (!open) fit()
  }

  useEffect(() => {
    selection.state().then(setState)
    app.catalog().then((c) => setLanguages(c.languages))
    const unlisten = [
      selection.onSession((session) => {
        setCopied(false)
        setReplaceError(null)
        setState((s) => (s ? { ...s, session } : s))
      }),
      selection.onTranslation((translation) =>
        setState((s) => (s && translation.sessionId >= (s.session?.id ?? 0) ? { ...s, translation } : s)),
      ),
    ]
    return () => unlisten.forEach((p) => p.then((f) => f()))
  }, [])

  useLayoutEffect(() => {
    const root = rootRef.current
    if (!root) return
    const observer = new ResizeObserver(() => fit())
    observer.observe(root)
    return () => observer.disconnect()
  }, [state === null])

  const translation = state?.translation
  const session = state?.session

  // Each new session starts with focus on the popup itself, not a button: a focused
  // trigger would show its tooltip as soon as the window appears.
  useEffect(() => {
    rootRef.current?.focus({ preventScroll: true })
  }, [session?.id])
  const text = translation?.text.trim() ?? ""

  const copy = async () => {
    if (!text) return
    await writeText(text)
    setCopied(true)
  }

  const canReplace = !!text && translation?.status === "done" && !session?.error
  const replace = async () => {
    if (!canReplace) return
    setReplaceError(null)
    try {
      await selection.replace()
    } catch (error) {
      setReplaceError(String(error))
    }
  }

  // Esc closes; ⌘C / Ctrl+C copies the raw Markdown unless some text is selected;
  // ⌘↩ / Ctrl+Enter replaces the selection with the translation.
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape" && !document.querySelector("[data-state=open][role=menu]")) {
        selection.close()
      } else if ((isMac ? event.metaKey : event.ctrlKey) && event.key.toLowerCase() === "c") {
        if (!window.getSelection()?.toString()) {
          event.preventDefault()
          copy()
        }
      } else if ((isMac ? event.metaKey : event.ctrlKey) && event.key === "Enter") {
        event.preventDefault()
        replace()
      }
    }
    window.addEventListener("keydown", onKey)
    return () => window.removeEventListener("keydown", onKey)
  })

  if (!state || !translation) return null

  const error = session?.error ?? translation.error ?? replaceError
  const loading = translation.status === "loading" || translation.status === "streaming"
  const sourceLabel = translation.sourceLabel || session?.source?.displayName || "Auto-detect"

  return (
    <WindowFrame ref={rootRef} tabIndex={-1}>
      {/* Header: direction picker + close. Dragging the empty area moves the window. */}
      <div data-tauri-drag-region className="flex items-center gap-3 px-5 pt-3.5 pb-1">
        <DropdownMenu open={menuOpen} onOpenChange={onMenuOpenChange}>
          <Tooltip>
            <TooltipTrigger asChild>
              <DropdownMenuTrigger ref={triggerRef} asChild>
                <Button
                  variant="secondary"
                  size="sm"
                  className="font-medium"
                  disabled={!session || !!session.error}
                >
                  <span className="text-muted-foreground">{sourceLabel}</span>
                  <ArrowRight className="text-muted-foreground/70" />
                  <span>{translation.targetLabel || "…"}</span>
                </Button>
              </DropdownMenuTrigger>
            </TooltipTrigger>
            <TooltipContent>Choose the target language for this translation</TooltipContent>
          </Tooltip>
          <DropdownMenuContent
            align="start"
            sideOffset={MENU_OFFSET}
            className="max-h-[min(20rem,var(--radix-dropdown-menu-content-available-height))] min-w-52"
            onCloseAutoFocus={(e) => e.preventDefault()}>
            <DropdownMenuRadioGroup
              value={translation.targetOverride ?? AUTO}
              onValueChange={(value) => selection.translate(value === AUTO ? null : value)}
            >
              <DropdownMenuRadioItem value={AUTO}>Auto (from Settings)</DropdownMenuRadioItem>
              <DropdownMenuSeparator />
              {languages.map((language) => (
                <DropdownMenuRadioItem key={language.id} value={language.id}>
                  {language.displayName}
                </DropdownMenuRadioItem>
              ))}
            </DropdownMenuRadioGroup>
          </DropdownMenuContent>
        </DropdownMenu>

        <div data-tauri-drag-region className="h-7 flex-1" />

        <Tooltip>
          <TooltipTrigger asChild>
            <Button variant="ghost" size="icon-sm" className="text-muted-foreground" aria-label="Close" onClick={() => selection.close()}>
              <X />
            </Button>
          </TooltipTrigger>
          <TooltipContent>Close (Esc)</TooltipContent>
        </Tooltip>
      </div>

      {/* Translation / loading / error */}
      <div className="flex flex-col gap-3 px-5 py-3">
        {text && <TranslationText markdown={text} />}
        {!text && loading && (
          <div className="flex h-6 items-center gap-2 text-sm text-muted-foreground">
            <Spinner /> Translating…
          </div>
        )}
        {error && (
          <Alert className="border-amber-500/30 bg-amber-500/10 text-foreground">
            <TriangleAlert className="text-amber-500" />
            <AlertDescription className="text-foreground">
              <p className="selectable whitespace-pre-wrap">{error}</p>
              {(translation.needsSettings || session?.needsAccessibility) && (
                <Button
                  size="sm"
                  variant="secondary"
                  className="mt-2"
                  onClick={() => {
                    if (session?.needsAccessibility) {
                      app.openAccessibilitySettings()
                    } else {
                      selection.close()
                      app.openSettings("providers")
                    }
                  }}
                >
                  {session?.needsAccessibility ? "Open System Settings" : "Open Settings"}
                </Button>
              )}
            </AlertDescription>
          </Alert>
        )}
      </div>

      {/* Footer: provider + replace + copy */}
      <div data-tauri-drag-region className="flex items-center gap-2.5 px-5 pt-0.5 pb-4">
        {loading && text && <Spinner className="size-3 text-muted-foreground" />}
        <span className="truncate text-xs text-muted-foreground">{translation.providerName}</span>
        <div data-tauri-drag-region className="h-8 flex-1" />
        <Tooltip>
          <TooltipTrigger asChild>
            <Button variant="secondary" disabled={!canReplace} onClick={replace}>
              <Replace />
              Replace
            </Button>
          </TooltipTrigger>
          <TooltipContent>Replace the selected text with the translation ({isMac ? "⌘↩" : "Ctrl+Enter"})</TooltipContent>
        </Tooltip>
        <Button variant="secondary" disabled={!text} onClick={copy}>
          {copied ? <Check /> : <Copy />}
          {copied ? "Copied" : "Copy"}
        </Button>
      </div>
    </WindowFrame>
  )
}

function TranslationText({ markdown }: { markdown: string }) {
  const html = useMemo(() => renderMarkdown(markdown), [markdown])
  return (
    <div
      className={cn(
        "selectable prose prose-neutral max-h-[420px] max-w-none overflow-y-auto text-[15px] leading-relaxed dark:prose-invert",
        "prose-headings:mb-1.5 prose-headings:mt-0 prose-headings:font-semibold prose-h1:text-xl prose-h2:text-lg prose-h3:text-base",
        "prose-p:my-0 prose-p:mb-2.5 last:prose-p:mb-0 prose-ul:my-1 prose-ol:my-1 prose-li:my-0.5",
        "prose-code:rounded prose-code:bg-foreground/10 prose-code:px-1 prose-code:py-0.5 prose-code:font-normal prose-code:before:content-none prose-code:after:content-none",
        "prose-pre:my-2 prose-pre:bg-foreground/5 prose-pre:text-foreground prose-a:text-primary",
      )}
      onClick={(event) => {
        const link = (event.target as HTMLElement).closest("a")
        if (link?.href) {
          event.preventDefault()
          openUrl(link.href)
        }
      }}
      dangerouslySetInnerHTML={{ __html: html }}
    />
  )
}
