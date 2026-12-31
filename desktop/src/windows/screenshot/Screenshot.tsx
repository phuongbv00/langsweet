import { writeText } from "@tauri-apps/plugin-clipboard-manager"
import { ArrowRight, Check, Copy, Crop, Eye, Image as ImageIcon, List, TriangleAlert, X } from "lucide-react"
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
import { WindowFrame } from "@/components/WindowFrame"
import { app, type Language, type Rect, screenshot, type ScreenshotBlock, type ScreenshotStatus, type ScreenshotView } from "@/lib/ipc"
import { isMac } from "@/lib/theme"
import { cn } from "@/lib/utils"

import { erase, erasePadding, restore, textMask } from "./erase"

const AUTO = "auto"
/** Keep in sync with `TOOLBAR_HEIGHT` in src-tauri/src/features/screenshot/window.rs. */
const TOOLBAR_HEIGHT = 48

type Mode = "image" | "text"

const PROGRESS: Partial<Record<ScreenshotStatus, string>> = {
  preparing: "Preparing text recognition (this can take a minute)…",
  recognizing: "Reading text…",
  loading: "Translating…",
  streaming: "Translating…",
}

export function Screenshot() {
  const [view, setView] = useState<ScreenshotView | null>(null)
  const [languages, setLanguages] = useState<Language[]>([])
  const [imageUrl, setImageUrl] = useState<string | null>(null)
  const [mode, setMode] = useState<Mode>("image")
  const [showOriginal, setShowOriginal] = useState(false)
  const [holdingSpace, setHoldingSpace] = useState(false)
  const [copied, setCopied] = useState(false)
  const rootRef = useRef<HTMLDivElement>(null)

  useEffect(() => {
    screenshot.state().then(setView)
    app.catalog().then((c) => setLanguages(c.languages))
    const unlisten = screenshot.onView((next) => setView((v) => (!v || next.sessionId >= v.sessionId ? next : v)))
    return () => {
      unlisten.then((f) => f())
    }
  }, [])

  // A new session: fetch its picture once (the view events carry no image).
  const sessionId = view?.sessionId
  const hasImage = (view?.imageWidth ?? 0) > 0
  useEffect(() => {
    setCopied(false)
    setShowOriginal(false)
    rootRef.current?.focus({ preventScroll: true })
    if (!hasImage) {
      setImageUrl(null)
      return
    }
    let url: string | null = null
    let cancelled = false
    screenshot.image().then((bytes) => {
      if (cancelled) return
      url = URL.createObjectURL(new Blob([bytes], { type: "image/png" }))
      setImageUrl(url)
    })
    return () => {
      cancelled = true
      if (url) URL.revokeObjectURL(url)
    }
  }, [sessionId, hasImage])

  const translatedText = useMemo(
    () =>
      (view?.blocks ?? [])
        .map((b) => b.translation ?? b.source)
        .join("\n")
        .trim(),
    [view],
  )

  const copy = async () => {
    if (!translatedText) return
    await writeText(translatedText)
    setCopied(true)
  }

  // Esc closes; ⌘C / Ctrl+C copies every translation unless some text is selected;
  // holding Space shows the original picture.
  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape" && !document.querySelector("[data-state=open][role=menu]")) {
        screenshot.close()
      } else if ((isMac ? event.metaKey : event.ctrlKey) && event.key.toLowerCase() === "c") {
        if (!window.getSelection()?.toString()) {
          event.preventDefault()
          copy()
        }
      } else if (event.key === " " && !event.repeat && (event.target as HTMLElement).tagName !== "BUTTON") {
        event.preventDefault()
        setHoldingSpace(true)
      }
    }
    const onKeyUp = (event: KeyboardEvent) => {
      if (event.key === " ") setHoldingSpace(false)
    }
    const onBlur = () => setHoldingSpace(false)
    window.addEventListener("keydown", onKeyDown)
    window.addEventListener("keyup", onKeyUp)
    window.addEventListener("blur", onBlur)
    return () => {
      window.removeEventListener("keydown", onKeyDown)
      window.removeEventListener("keyup", onKeyUp)
      window.removeEventListener("blur", onBlur)
    }
  })

  if (!view) return null

  const progress = PROGRESS[view.status]
  const busy = progress !== undefined
  const hasBlocks = view.blocks.length > 0
  const original = showOriginal || holdingSpace

  return (
    <WindowFrame ref={rootRef} tabIndex={-1} fill>
      {/* Toolbar. Dragging the empty area moves the window. */}
      <div data-tauri-drag-region style={{ height: TOOLBAR_HEIGHT }} className="flex shrink-0 items-center gap-2 border-b px-3">
        {hasBlocks && (
          <DropdownMenu>
            <Tooltip>
              <TooltipTrigger asChild>
                <DropdownMenuTrigger asChild>
                  <Button variant="secondary" size="sm" className="font-medium">
                    <span className="text-muted-foreground">{view.sourceLabel || "Auto-detect"}</span>
                    <ArrowRight className="text-muted-foreground/70" />
                    <span>{view.targetLabel || "…"}</span>
                  </Button>
                </DropdownMenuTrigger>
              </TooltipTrigger>
              <TooltipContent>Choose the target language for this screenshot</TooltipContent>
            </Tooltip>
            <DropdownMenuContent
              align="start"
              className="max-h-[min(20rem,var(--radix-dropdown-menu-content-available-height))] min-w-52"
              onCloseAutoFocus={(e) => e.preventDefault()}>
              <DropdownMenuRadioGroup
                value={view.targetOverride ?? AUTO}
                onValueChange={(value) => screenshot.translate(value === AUTO ? null : value)}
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
        )}

        {busy && (
          <span className="flex items-center gap-1.5 text-xs whitespace-nowrap text-muted-foreground">
            <Spinner className="size-3" />
            {progress}
          </span>
        )}

        <div data-tauri-drag-region className="h-full min-w-4 flex-1" />

        {hasBlocks && (
          <>
            <ToolbarButton
              label={mode === "image" ? "Show as text" : "Show on the image"}
              onClick={() => setMode(mode === "image" ? "text" : "image")}
            >
              {mode === "image" ? <List /> : <ImageIcon />}
            </ToolbarButton>
            <ToolbarButton
              label="Show the original (or hold Space)"
              disabled={mode !== "image"}
              active={original}
              onClick={() => setShowOriginal(!showOriginal)}
            >
              <Eye />
            </ToolbarButton>
            <ToolbarButton label={copied ? "Copied" : "Copy the translation"} onClick={copy}>
              {copied ? <Check /> : <Copy />}
            </ToolbarButton>
          </>
        )}
        <ToolbarButton label="New screenshot" onClick={() => screenshot.trigger()}>
          <Crop />
        </ToolbarButton>
        <ToolbarButton label="Close (Esc)" onClick={() => screenshot.close()}>
          <X />
        </ToolbarButton>
      </div>

      {/* Body */}
      <div className="relative min-h-0 flex-1">
        {view.error && <ErrorBanner view={view} floating={hasImage} />}
        {hasImage && mode === "image" && imageUrl && (
          <Picture view={view} imageUrl={imageUrl} original={original} busy={busy} />
        )}
        {mode === "text" && <TextList blocks={view.blocks} />}
      </div>
    </WindowFrame>
  )
}

function ToolbarButton({
  label,
  children,
  onClick,
  disabled,
  active,
}: {
  label: string
  children: React.ReactNode
  onClick: () => void
  disabled?: boolean
  active?: boolean
}) {
  return (
    <Tooltip>
      <TooltipTrigger asChild>
        <Button
          variant={active ? "secondary" : "ghost"}
          size="icon-sm"
          className={cn(!active && "text-muted-foreground")}
          aria-label={label}
          aria-pressed={active}
          disabled={disabled}
          onClick={onClick}
        >
          {children}
        </Button>
      </TooltipTrigger>
      <TooltipContent>{label}</TooltipContent>
    </Tooltip>
  )
}

/** Floats over the picture when there is one; otherwise fills the body and scrolls. */
function ErrorBanner({ view, floating }: { view: ScreenshotView; floating: boolean }) {
  const action = view.needsPermission ? "Open System Settings" : view.needsSettings ? "Open Settings" : null
  return (
    <div className={cn("z-10 p-3", floating ? "absolute inset-x-0 top-0" : "absolute inset-0 overflow-y-auto")}>
      <Alert className="border-highlight/40 bg-background/95 text-foreground shadow-sm">
        <TriangleAlert className="text-warning!" />
        <AlertDescription className="text-foreground">
          <p className="selectable whitespace-pre-wrap">{view.error}</p>
          {action && (
            <Button
              size="sm"
              variant="secondary"
              className="mt-2"
              onClick={() => {
                if (view.needsPermission) {
                  screenshot.openPermissionSettings()
                } else {
                  screenshot.close()
                  app.openSettings("providers")
                }
              }}
            >
              {action}
            </Button>
          )}
        </AlertDescription>
      </Alert>
    </div>
  )
}

/** A translated block is drawn (and its original erased) once it differs from the original. */
const drawn = (block: ScreenshotBlock) =>
  block.translate &&
  block.translation !== null &&
  block.translation.replace(/\s+/g, " ").trim() !== block.source.replace(/\s+/g, " ").trim()

const grow = (rect: Rect, by: number): Rect => ({
  x: rect.x - by,
  y: rect.y - by,
  width: rect.width + 2 * by,
  height: rect.height + 2 * by,
})

/**
 * The screenshot, scaled to fit: a canvas copy where the original text of every translated
 * block is erased (the background filled in from around it), with the translations on top.
 */
function Picture({
  view,
  imageUrl,
  original,
  busy,
}: {
  view: ScreenshotView
  imageUrl: string
  original: boolean
  busy: boolean
}) {
  const boxRef = useRef<HTMLDivElement>(null)
  const canvasRef = useRef<HTMLCanvasElement>(null)
  const [box, setBox] = useState({ width: 0, height: 0 })
  const pixels = useRef<{ source: ImageData; target: ImageData; erased: Set<number> } | null>(null)
  const [loaded, setLoaded] = useState(0)

  useLayoutEffect(() => {
    const element = boxRef.current
    if (!element) return
    const observer = new ResizeObserver(([entry]) =>
      setBox({ width: entry.contentRect.width, height: entry.contentRect.height }),
    )
    observer.observe(element)
    return () => observer.disconnect()
  }, [])

  // Draw the picture into the canvas and keep its untouched pixels to sample from.
  useEffect(() => {
    pixels.current = null
    const image = new Image()
    image.onload = () => {
      const canvas = canvasRef.current
      const context = canvas?.getContext("2d", { willReadFrequently: true })
      if (!canvas || !context) return
      canvas.width = image.naturalWidth
      canvas.height = image.naturalHeight
      context.drawImage(image, 0, 0)
      const source = context.getImageData(0, 0, canvas.width, canvas.height)
      const target = new ImageData(new Uint8ClampedArray(source.data), source.width, source.height)
      pixels.current = { source, target, erased: new Set() }
      setLoaded((n) => n + 1)
    }
    image.src = imageUrl
  }, [imageUrl])

  // Erase the lines of blocks whose translation has arrived; put back those reset by a retry.
  useEffect(() => {
    const state = pixels.current
    const context = canvasRef.current?.getContext("2d", { willReadFrequently: true })
    if (!state || !context) return
    const changed: Rect[] = []
    let mask: Uint8Array | null = null
    view.blocks.forEach((block, i) => {
      const want = drawn(block)
      if (want === state.erased.has(i)) return
      for (const line of block.lines) {
        const rect = grow(line, erasePadding(block.lineHeight))
        mask ??= textMask(
          state.source.width,
          state.source.height,
          view.blocks.flatMap((b) => b.lines.map((l) => grow(l, erasePadding(b.lineHeight)))),
        )
        if (want) erase(state.source, state.target, rect, mask)
        else restore(state.source, state.target, rect)
        changed.push(rect)
      }
      if (want) state.erased.add(i)
      else state.erased.delete(i)
    })
    for (const rect of changed) {
      context.putImageData(
        state.target,
        0,
        0,
        Math.floor(rect.x),
        Math.floor(rect.y),
        Math.ceil(rect.width) + 1,
        Math.ceil(rect.height) + 1,
      )
    }
  }, [view.blocks, loaded])

  // Image pixels → CSS pixels: natural size at the screen's scale, shrunk to fit.
  const dpr = window.devicePixelRatio || 1
  const naturalWidth = view.imageWidth / dpr
  const naturalHeight = view.imageHeight / dpr
  const fit = box.width > 0 ? Math.min(1, box.width / naturalWidth, box.height / naturalHeight) : 1
  const k = fit / dpr

  return (
    <div ref={boxRef} className="absolute inset-0 overflow-hidden">
      <div className="relative" style={{ width: naturalWidth * fit, height: naturalHeight * fit }}>
        <canvas ref={canvasRef} className="absolute inset-0 size-full select-none" />
        {original && (
          <img src={imageUrl} alt="" draggable={false} className="absolute inset-0 size-full select-none" />
        )}
        {!original &&
          view.blocks.map((block, i) =>
            drawn(block) ? (
              <Translation key={`${view.sessionId}-${i}`} block={block} k={k} />
            ) : block.translate && block.translation === null && busy ? (
              <Pending key={`${view.sessionId}-${i}`} block={block} k={k} />
            ) : null,
          )}
      </div>
    </div>
  )
}

/** Still waiting: the original stays visible under a soft highlight. */
function Pending({ block, k }: { block: ScreenshotBlock; k: number }) {
  const rect = grow(block.rect, Math.max(2, block.lineHeight * 0.2))
  return (
    <div
      style={{ left: rect.x * k, top: rect.y * k, width: rect.width * k, height: rect.height * k }}
      className="absolute animate-pulse rounded-[3px] bg-primary/15 ring-1 ring-primary/30"
    />
  )
}

/** Each fitting step shrinks the font by this factor. */
const STEP = 0.94

/**
 * A translation drawn where its original was, on the erased background: same colour, size,
 * weight and line spacing. When it is longer it first uses the free space beside it (or,
 * centred, on both sides), then shrinks a little, then wraps into the free space below, and
 * only then shrinks further.
 */
function Translation({ block, k }: { block: ScreenshotBlock; k: number }) {
  const ref = useRef<HTMLDivElement>(null)
  const text = block.translation ?? ""
  const single = block.lineCount === 1

  // Size measured from the original glyphs; line spacing from the original lines' centres
  // (a usual 1.25 for a single line). Each line box is centred on the original line.
  const fontSize = block.fontSize * k
  const centre = (r: Rect) => r.y + r.height / 2
  const first = block.lines[0] ?? block.rect
  const last = block.lines[block.lines.length - 1] ?? block.rect
  const pitch = block.lines.length > 1 ? (centre(last) - centre(first)) / (block.lines.length - 1) : block.fontSize * 1.25
  const lineHeight = fontSize * Math.max(1.1, pitch / block.fontSize)
  const top = centre(first) * k - lineHeight / 2
  const left = block.rect.x * k
  const width = block.rect.width * k
  const center = (block.rect.x + block.rect.width / 2) * k
  const spaceLeft = block.space.x * k
  const spaceRight = (block.space.x + block.space.width) * k
  const spaceBottom = (block.space.y + block.space.height) * k

  useLayoutEffect(() => {
    const element = ref.current
    if (!element) return
    const set = (scale: number, wrap: boolean, boxWidth: number | null) => {
      element.style.background = ""
      element.style.padding = ""
      element.style.borderRadius = ""
      element.style.fontSize = `${fontSize * scale}px`
      element.style.lineHeight = `${lineHeight * scale}px`
      element.style.whiteSpace = wrap ? "normal" : "nowrap"
      element.style.width = boxWidth === null ? "max-content" : `${boxWidth}px`
    }
    const tallest = Math.max(spaceBottom - top, centre(last) * k + lineHeight / 2 - top)
    const tryScales = (from: number, to: number, wrap: boolean, boxWidth: number | null, maxWidth: number) => {
      for (let scale = from; scale >= to; scale *= STEP) {
        set(scale, wrap, boxWidth)
        if (element.scrollWidth <= maxWidth + 1 && element.scrollHeight <= tallest + 1) return true
      }
      return false
    }

    if (single) {
      const maxWidth = block.centered
        ? 2 * Math.min(center - spaceLeft, spaceRight - center)
        : Math.max(width, spaceRight - left)
      const fitsBeside = tryScales(1, 0.8, false, null, maxWidth)
      let pill = false
      if (!fitsBeside && block.centered) {
        // A pill or a button too small for the translation: widen it to the right from its
        // left edge, in its own colour and with its own inner margin.
        set(0.9, false, null)
        pill = true
        const inner = Math.max(0, left - spaceLeft)
        element.style.background = block.background
        element.style.padding = `0.15em ${inner}px`
        element.style.borderRadius = "0.4em"
      } else if (!fitsBeside) {
        const done = tryScales(1, 0.75, true, maxWidth, maxWidth) || tryScales(0.75, 0.35, true, maxWidth, maxWidth)
        if (!done) set(0.35, true, maxWidth)
      }
      // A centred label stays centred on the original's centre.
      const drawnWidth = element.offsetWidth
      element.style.left = `${pill ? spaceLeft : block.centered ? center - drawnWidth / 2 : left}px`
      // The pill's top padding would push the text down: lift the box by as much.
      element.style.top = `${pill ? top - 0.15 * 0.9 * fontSize : top}px`
    } else {
      const done = tryScales(1, 0.75, true, width, width) || tryScales(0.75, 0.35, true, width, width)
      if (!done) set(0.35, true, width)
      element.style.left = `${left}px`
    }
  }, [text, fontSize, lineHeight, top, left, width, center, spaceLeft, spaceRight, spaceBottom, single, block.centered, last, k])

  return (
    <div
      ref={ref}
      title={block.source}
      style={{
        top,
        left,
        color: block.foreground,
        fontWeight: block.bold ? 600 : 400,
        textAlign: block.centered ? "center" : "left",
      }}
      className="selectable absolute font-sans break-words"
    >
      {text}
    </div>
  )
}

/** The same translations as a list, original above each one. */
function TextList({ blocks }: { blocks: ScreenshotBlock[] }) {
  return (
    <div className="absolute inset-0 overflow-y-auto px-5 py-4">
      <ol className="flex flex-col gap-3.5">
        {blocks
          .filter((b) => b.translate)
          .map((block, i) => (
            <li key={i} className="flex flex-col gap-0.5">
              <span className="selectable text-xs text-muted-foreground">{block.source}</span>
              <span className="selectable text-[15px] leading-snug">
                {block.translation ?? <span className="text-muted-foreground">…</span>}
              </span>
            </li>
          ))}
      </ol>
    </div>
  )
}
