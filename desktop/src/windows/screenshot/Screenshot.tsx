import { writeText } from "@tauri-apps/plugin-clipboard-manager";
import {
  ArrowRight,
  Check,
  Copy,
  Crop,
  Eye,
  Image as ImageIcon,
  List,
  TriangleAlert,
  X,
} from "lucide-react";
import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";

import { Alert, AlertDescription } from "@/components/ui/alert";
import { Button } from "@/components/ui/button";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuRadioGroup,
  DropdownMenuRadioItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { Spinner } from "@/components/ui/spinner";
import {
  Tooltip,
  TooltipContent,
  TooltipTrigger,
} from "@/components/ui/tooltip";
import { WindowFrame } from "@/components/WindowFrame";
import {
  app,
  type Language,
  screenshot,
  type ScreenshotBlock,
  type ScreenshotView,
} from "@/lib/ipc";
import { isMac } from "@/lib/theme";
import { cn } from "@/lib/utils";

const AUTO = "auto";
/** Keep in sync with `TOOLBAR_HEIGHT` in src-tauri/src/features/screenshot/window.rs. */
const TOOLBAR_HEIGHT = 48;

type Mode = "image" | "text";

export function Screenshot() {
  const [view, setView] = useState<ScreenshotView | null>(null);
  const [languages, setLanguages] = useState<Language[]>([]);
  const [imageUrl, setImageUrl] = useState<string | null>(null);
  const [mode, setMode] = useState<Mode>("image");
  const [showOriginal, setShowOriginal] = useState(false);
  const [holdingSpace, setHoldingSpace] = useState(false);
  const [copied, setCopied] = useState(false);
  const rootRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    screenshot.state().then(setView);
    app.catalog().then((c) => setLanguages(c.languages));
    const unlisten = screenshot.onView((next) =>
      setView((v) => (!v || next.sessionId >= v.sessionId ? next : v)),
    );
    return () => {
      unlisten.then((f) => f());
    };
  }, []);

  // A new session: fetch its picture once (the view events carry no image).
  const sessionId = view?.sessionId;
  const hasImage = (view?.imageWidth ?? 0) > 0;
  useEffect(() => {
    setCopied(false);
    setShowOriginal(false);
    rootRef.current?.focus({ preventScroll: true });
    if (!hasImage) {
      setImageUrl(null);
      return;
    }
    let url: string | null = null;
    let cancelled = false;
    screenshot.image().then((bytes) => {
      if (cancelled) return;
      url = URL.createObjectURL(new Blob([bytes], { type: "image/png" }));
      setImageUrl(url);
    });
    return () => {
      cancelled = true;
      if (url) URL.revokeObjectURL(url);
    };
  }, [sessionId, hasImage]);

  const translatedText = useMemo(
    () =>
      (view?.blocks ?? [])
        .map((b) => b.translation ?? b.source)
        .join("\n")
        .trim(),
    [view],
  );

  const copy = async () => {
    if (!translatedText) return;
    await writeText(translatedText);
    setCopied(true);
  };

  // Esc closes; ⌘C / Ctrl+C copies every translation unless some text is selected;
  // holding Space shows the original picture.
  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (
        event.key === "Escape" &&
        !document.querySelector("[data-state=open][role=menu]")
      ) {
        screenshot.close();
      } else if (
        (isMac ? event.metaKey : event.ctrlKey) &&
        event.key.toLowerCase() === "c"
      ) {
        if (!window.getSelection()?.toString()) {
          event.preventDefault();
          copy();
        }
      } else if (
        event.key === " " &&
        !event.repeat &&
        (event.target as HTMLElement).tagName !== "BUTTON"
      ) {
        event.preventDefault();
        setHoldingSpace(true);
      }
    };
    const onKeyUp = (event: KeyboardEvent) => {
      if (event.key === " ") setHoldingSpace(false);
    };
    const onBlur = () => setHoldingSpace(false);
    window.addEventListener("keydown", onKeyDown);
    window.addEventListener("keyup", onKeyUp);
    window.addEventListener("blur", onBlur);
    return () => {
      window.removeEventListener("keydown", onKeyDown);
      window.removeEventListener("keyup", onKeyUp);
      window.removeEventListener("blur", onBlur);
    };
  });

  if (!view) return null;

  const busy =
    view.status === "recognizing" ||
    view.status === "loading" ||
    view.status === "streaming";
  const hasBlocks = view.blocks.length > 0;
  const original = showOriginal || holdingSpace;

  return (
    <WindowFrame ref={rootRef} tabIndex={-1} fill>
      {/* Toolbar. Dragging the empty area moves the window. */}
      <div
        data-tauri-drag-region
        style={{ height: TOOLBAR_HEIGHT }}
        className="flex shrink-0 items-center gap-2 border-b px-3"
      >
        {hasBlocks && (
          <DropdownMenu>
            <Tooltip>
              <TooltipTrigger asChild>
                <DropdownMenuTrigger asChild>
                  <Button variant="secondary" size="sm" className="font-medium">
                    <span className="text-muted-foreground">
                      {view.sourceLabel || "Auto-detect"}
                    </span>
                    <ArrowRight className="text-muted-foreground/70" />
                    <span>{view.targetLabel || "…"}</span>
                  </Button>
                </DropdownMenuTrigger>
              </TooltipTrigger>
              <TooltipContent>
                Choose the target language for this screenshot
              </TooltipContent>
            </Tooltip>
            <DropdownMenuContent
              align="start"
              className="max-h-80"
              onCloseAutoFocus={(e) => e.preventDefault()}
            >
              <DropdownMenuRadioGroup
                value={view.targetOverride ?? AUTO}
                onValueChange={(value) =>
                  screenshot.translate(value === AUTO ? null : value)
                }
              >
                <DropdownMenuRadioItem value={AUTO}>
                  Auto (from Settings)
                </DropdownMenuRadioItem>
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
            {view.status === "recognizing" ? "Reading text…" : "Translating…"}
          </span>
        )}

        <div data-tauri-drag-region className="h-full min-w-4 flex-1" />

        {hasBlocks && (
          <>
            <ToolbarButton
              label={mode === "image" ? "Show as text" : "Show on the picture"}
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
            <ToolbarButton
              label={copied ? "Copied" : "Copy the translation"}
              onClick={copy}
            >
              {copied ? <Check /> : <Copy />}
            </ToolbarButton>
          </>
        )}
        <ToolbarButton
          label="New screenshot"
          onClick={() => screenshot.trigger()}
        >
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
          <Picture
            view={view}
            imageUrl={imageUrl}
            original={original}
            busy={busy}
          />
        )}
        {mode === "text" && <TextList blocks={view.blocks} />}
      </div>
    </WindowFrame>
  );
}

function ToolbarButton({
  label,
  children,
  onClick,
  disabled,
  active,
}: {
  label: string;
  children: React.ReactNode;
  onClick: () => void;
  disabled?: boolean;
  active?: boolean;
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
  );
}

/** Floats over the picture when there is one; otherwise fills the body and scrolls. */
function ErrorBanner({
  view,
  floating,
}: {
  view: ScreenshotView;
  floating: boolean;
}) {
  const action = view.needsPermission
    ? "Open System Settings"
    : view.needsSettings
      ? "Open Settings"
      : null;
  return (
    <div
      className={cn(
        "z-10 p-3",
        floating
          ? "absolute inset-x-0 top-0"
          : "absolute inset-0 overflow-y-auto",
      )}
    >
      <Alert className="border-amber-500/30 bg-background/95 text-foreground shadow-sm">
        <TriangleAlert className="text-amber-500" />
        <AlertDescription className="text-foreground">
          <p className="selectable whitespace-pre-wrap">{view.error}</p>
          {action && (
            <Button
              size="sm"
              variant="secondary"
              className="mt-2"
              onClick={() => {
                if (view.needsPermission) {
                  screenshot.openPermissionSettings();
                } else {
                  screenshot.close();
                  app.openSettings();
                }
              }}
            >
              {action}
            </Button>
          )}
        </AlertDescription>
      </Alert>
    </div>
  );
}

/** The screenshot, scaled to fit, with each translated paragraph painted over its original. */
function Picture({
  view,
  imageUrl,
  original,
  busy,
}: {
  view: ScreenshotView;
  imageUrl: string;
  original: boolean;
  busy: boolean;
}) {
  const boxRef = useRef<HTMLDivElement>(null);
  const [box, setBox] = useState({ width: 0, height: 0 });

  useLayoutEffect(() => {
    const element = boxRef.current;
    if (!element) return;
    const observer = new ResizeObserver(([entry]) =>
      setBox({
        width: entry.contentRect.width,
        height: entry.contentRect.height,
      }),
    );
    observer.observe(element);
    return () => observer.disconnect();
  }, []);

  // Image pixels → CSS pixels: natural size at the screen's scale, shrunk to fit.
  const dpr = window.devicePixelRatio || 1;
  const naturalWidth = view.imageWidth / dpr;
  const naturalHeight = view.imageHeight / dpr;
  const fit =
    box.width > 0
      ? Math.min(1, box.width / naturalWidth, box.height / naturalHeight)
      : 1;
  const k = fit / dpr;
  const limits = useMemo(
    () => rightLimits(view.blocks, view.imageWidth),
    [view.blocks, view.imageWidth],
  );

  return (
    <div ref={boxRef} className="absolute inset-0 overflow-hidden">
      <div
        className="relative"
        style={{ width: naturalWidth * fit, height: naturalHeight * fit }}
      >
        <img
          src={imageUrl}
          alt=""
          draggable={false}
          className="absolute inset-0 size-full select-none"
        />
        {!original &&
          view.blocks.map((block, i) => (
            <Overlay
              key={`${view.sessionId}-${i}`}
              block={block}
              k={k}
              busy={busy}
              rightLimit={limits[i]}
            />
          ))}
      </div>
    </div>
  );
}

/** Padding (image px) painted around a block, so the original glyphs are fully covered. */
const padding = (block: ScreenshotBlock) => Math.max(2, block.lineHeight * 0.2);

/**
 * For each block, how far right (image px) its box may grow: up to the next block on the
 * same rows, or the image edge. A one-line translation longer than the original then uses
 * the free space beside it instead of shrinking.
 */
function rightLimits(blocks: ScreenshotBlock[], imageWidth: number): number[] {
  return blocks.map((block) => {
    let limit = imageWidth;
    for (const other of blocks) {
      if (other === block || other.rect.x < block.rect.x + block.rect.width)
        continue;
      const overlap =
        Math.min(
          block.rect.y + block.rect.height,
          other.rect.y + other.rect.height,
        ) - Math.max(block.rect.y, other.rect.y);
      if (overlap > 0)
        limit = Math.min(
          limit,
          other.rect.x - padding(other) - block.lineHeight * 0.5,
        );
    }
    return limit;
  });
}

function Overlay({
  block,
  k,
  busy,
  rightLimit,
}: {
  block: ScreenshotBlock;
  k: number;
  busy: boolean;
  rightLimit: number;
}) {
  if (!block.translate) return null;
  const pad = padding(block);
  const style = {
    left: (block.rect.x - pad) * k,
    top: (block.rect.y - pad) * k,
    width: (block.rect.width + 2 * pad) * k,
    height: (block.rect.height + 2 * pad) * k,
  };
  if (block.translation === null) {
    // Still waiting: the original stays visible under a soft highlight.
    return busy ? (
      <div
        style={style}
        className="absolute animate-pulse rounded-[3px] bg-primary/15 ring-1 ring-primary/30"
      />
    ) : null;
  }
  return (
    <FitText
      text={block.translation}
      title={block.source}
      singleLine={block.lineCount === 1}
      maxWidth={
        Math.max(block.rect.width + 2 * pad, rightLimit - block.rect.x + pad) *
        k
      }
      // OCR boxes hug the glyphs, so their height is about the font size.
      fontSize={block.lineHeight * k}
      padding={pad * k}
      style={{
        ...style,
        background: block.background,
        color: block.foreground,
        fontWeight: block.bold ? 600 : 400,
      }}
    />
  );
}

/**
 * Text that fits its box (translations are often longer than the original): a single line
 * first widens into the free space up to `maxWidth`, then the font shrinks until it fits.
 */
function FitText({
  text,
  title,
  singleLine,
  maxWidth,
  fontSize,
  padding,
  style,
}: {
  text: string;
  title: string;
  singleLine: boolean;
  maxWidth: number;
  fontSize: number;
  padding: number;
  style: React.CSSProperties & { width: number; height: number };
}) {
  const ref = useRef<HTMLDivElement>(null);
  const textRef = useRef<HTMLSpanElement>(null);

  useLayoutEffect(() => {
    const element = ref.current;
    if (!element || !textRef.current) return;
    let size = fontSize;
    element.style.fontSize = `${size}px`;
    element.style.width = `${style.width}px`;
    if (singleLine) {
      const needed =
        textRef.current.getBoundingClientRect().width + 2 * padding + 1;
      element.style.width = `${Math.min(maxWidth, Math.max(style.width, needed))}px`;
    }
    while (
      size > 6 &&
      (element.scrollHeight > element.clientHeight + 1 ||
        element.scrollWidth > element.clientWidth + 1)
    ) {
      size *= 0.92;
      element.style.fontSize = `${size}px`;
    }
  }, [
    text,
    fontSize,
    padding,
    singleLine,
    maxWidth,
    style.width,
    style.height,
  ]);

  return (
    <div
      ref={ref}
      title={title}
      style={{ ...style, paddingInline: padding, lineHeight: 1.2 }}
      className={cn(
        "selectable absolute flex items-center overflow-hidden rounded-[2px] font-sans",
        singleLine ? "whitespace-nowrap" : "break-words",
      )}
    >
      <span ref={textRef} className={singleLine ? undefined : "w-full"}>
        {text}
      </span>
    </div>
  );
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
              <span className="selectable text-xs text-muted-foreground">
                {block.source}
              </span>
              <span className="selectable text-[15px] leading-snug">
                {block.translation ?? (
                  <span className="text-muted-foreground">…</span>
                )}
              </span>
            </li>
          ))}
      </ol>
    </div>
  );
}
