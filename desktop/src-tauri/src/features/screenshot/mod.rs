//! Feature "screenshot": pick a region of the screen → on-device OCR → one text-only request
//! with numbered segments → a window showing the screenshot with each paragraph painted over
//! by its translation, in the original layout.

pub mod commands;
mod capture;
mod ocr;
mod window;

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use futures_util::StreamExt;
use langsweet_core::screenshot::cache::TranslationCache;
use langsweet_core::screenshot::color::{BlockColors, FreeSpace, Pixels, block_colors, free_space, ink_bounds, separated};
use langsweet_core::screenshot::{Block, Rect, clean, font_size, layout, protocol, should_translate};
use langsweet_core::translate::{self, Language, PromptStyle, TranslateEvent, TranslateJob, TranslationTarget};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition};

use super::{Feature, ShortcutSpec, TrayItem};
use crate::app::jobs::Jobs;
use crate::app::settings::{Settings, SettingsState};
use crate::app::shortcuts::ShortcutStatus;
use crate::app::{self, effective_target, target_label};
use crate::features::selection::display_accelerator;

pub const ID: &str = "screenshot";
const TRANSLATE_ID: &str = "screenshot.translate";
const VIEW_EVENT: &str = "screenshot://view";

pub struct ScreenshotFeature;

impl Feature for ScreenshotFeature {
    fn id(&self) -> &'static str {
        ID
    }

    fn setup(&self, app: &AppHandle) -> tauri::Result<()> {
        app.manage(ScreenshotState::default());
        if capture::supported() {
            // The first run of a new build takes a minute on macOS, and Linux downloads the
            // models once: do it now, in the background, rather than on the first screenshot.
            let app = app.clone();
            std::thread::spawn(move || ocr::warm_up(&app));
        }
        window::create(app)
    }

    fn shortcuts(&self, settings: &Settings) -> Vec<ShortcutSpec> {
        if !capture::supported() {
            return Vec::new();
        }
        vec![ShortcutSpec {
            id: TRANSLATE_ID,
            label: "Translate screenshot",
            accelerator: settings.features.screenshot.hotkey.clone(),
            cli_flag: "--screenshot",
            action: Arc::new(trigger),
        }]
    }

    fn tray_items(&self, settings: &Settings, shortcuts: &[ShortcutStatus]) -> Vec<TrayItem> {
        if !capture::supported() {
            return Vec::new();
        }
        let mut items = vec![TrayItem {
            id: TRANSLATE_ID.into(),
            text: format!("Translate Screenshot ({})", display_accelerator(&settings.features.screenshot.hotkey)),
            enabled: true,
        }];
        if shortcuts.iter().any(|s| s.id == TRANSLATE_ID && !s.registered) {
            items.push(TrayItem {
                id: "screenshot.shortcut-warning".into(),
                text: "⚠︎ Shortcut is in use by another app".into(),
                enabled: false,
            });
        }
        items
    }

    fn on_tray(&self, app: &AppHandle, id: &str) {
        if id == TRANSLATE_ID {
            trigger(app);
        }
    }

    fn on_cli(&self, app: &AppHandle, args: &[String]) -> bool {
        if args.iter().any(|a| a == "--screenshot") {
            trigger(app);
            true
        } else if let Some(path) = args.iter().position(|a| a == "--translate-image").and_then(|i| args.get(i + 1)) {
            // Runs the whole flow on an existing PNG: handy to test OCR and layout.
            match std::fs::read(path) {
                Ok(png) => open_capture(app, png, None),
                Err(error) => log::error!("--translate-image {path}: {error}"),
            }
            true
        } else {
            false
        }
    }

    fn on_settings_changed(&self, app: &AppHandle, previous: &Settings, current: &Settings) {
        // Cached translations came from the previous model: only this feature's choice counts.
        let own = |s: &Settings| (s.features.screenshot.llm.clone(), s.profile_of(&s.features.screenshot.llm).cloned());
        if own(previous) != own(current) {
            app.state::<ScreenshotState>().cache.lock().unwrap().clear();
        }
    }
}

fn own_provider_name(app: &AppHandle) -> String {
    let settings = app.state::<SettingsState>().get();
    app::llm::provider_name(app, &settings, &settings.features.screenshot.llm)
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Status {
    #[default]
    Idle,
    /// Waiting for the OCR models (first run of a new build; on Linux, their download).
    Preparing,
    /// Running OCR.
    Recognizing,
    /// Waiting for the first segment.
    Loading,
    Streaming,
    Done,
    Error,
}

/// One paragraph as the window paints it. Coordinates are in image pixels.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BlockView {
    pub rect: Rect,
    /// Each original line's box, erased before the translation is drawn.
    pub lines: Vec<Rect>,
    pub line_height: f32,
    /// Font size (image pixels) that matches the original glyphs.
    pub font_size: f32,
    pub line_count: usize,
    /// Plain background around the block a longer translation may grow into.
    pub space: Rect,
    /// A one-line label centred in its space (a button, a tab): the translation is centred too.
    pub centered: bool,
    pub source: String,
    /// `None` while waiting; for skipped blocks, the source itself.
    pub translation: Option<String>,
    /// False for blocks kept as they are (numbers, URLs, already in the target language).
    pub translate: bool,
    /// "#rrggbb"
    pub background: String,
    pub foreground: String,
    /// The original looks bold (dense strokes).
    pub bold: bool,
}

/// Full state of the window; every update sends the whole thing (the image itself is
/// fetched once per session with `screenshot_image`).
#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScreenshotView {
    pub session_id: u64,
    pub status: Status,
    pub image_width: u32,
    pub image_height: u32,
    pub blocks: Vec<BlockView>,
    pub provider_name: String,
    pub source_label: String,
    pub target_label: String,
    /// Language picked in the window; `None` = automatic.
    pub target_override: Option<String>,
    pub error: Option<String>,
    pub needs_settings: bool,
    pub needs_permission: bool,
}

/// What OCR found in the current screenshot.
struct Capture {
    png: Arc<Vec<u8>>,
    source: Option<Language>,
}

#[derive(Default)]
pub struct ScreenshotState {
    next_id: AtomicU64,
    /// `screencapture` is running: a second press of the shortcut is ignored.
    capturing: AtomicBool,
    capture: Mutex<Option<Capture>>,
    view: Mutex<ScreenshotView>,
    cache: Mutex<TranslationCache>,
}

impl ScreenshotState {
    pub fn view(&self) -> ScreenshotView {
        self.view.lock().unwrap().clone()
    }

    pub fn image(&self) -> Option<Arc<Vec<u8>>> {
        self.capture.lock().unwrap().as_ref().map(|c| c.png.clone())
    }

    fn publish(&self, app: &AppHandle, view: ScreenshotView) {
        *self.view.lock().unwrap() = view.clone();
        let _ = app.emit_to(window::LABEL, VIEW_EVENT, view);
    }

    fn new_session(&self) -> u64 {
        self.next_id.fetch_add(1, Ordering::SeqCst) + 1
    }
}

/// Shortcut / tray / `--screenshot`: let the user pick a region, then translate it.
pub fn trigger(app: &AppHandle) {
    let state = app.state::<ScreenshotState>();
    if state.capturing.swap(true, Ordering::SeqCst) {
        return;
    }
    window::hide(app); // keep the previous result out of the new screenshot
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let result = tauri::async_runtime::spawn_blocking(capture::capture_region).await;
        app.state::<ScreenshotState>().capturing.store(false, Ordering::SeqCst);
        // The pointer ends where the drag ended: the region's bottom-right corner.
        let cursor = app.cursor_position().ok().map(|p| PhysicalPosition::new(p.x as i32, p.y as i32));
        match result {
            Ok(Ok(Some(png))) => open_capture(&app, png, cursor),
            Ok(Ok(None)) => {} // cancelled
            Ok(Err(error)) => show_error(&app, &error),
            Err(error) => show_error(&app, &capture::CaptureError::Failed(error.to_string())),
        }
    });
}

fn show_error(app: &AppHandle, error: &capture::CaptureError) {
    let state = app.state::<ScreenshotState>();
    app.state::<Jobs>().cancel(ID);
    *state.capture.lock().unwrap() = None;
    let needs_permission = matches!(error, capture::CaptureError::PermissionDenied);
    let message = if needs_permission {
        "LangSweet needs Screen Recording access to read the screen. Enable LangSweet in System Settings → \
Privacy & Security → Screen & System Audio Recording, then quit and reopen LangSweet."
            .to_string()
    } else {
        error.to_string()
    };
    state.publish(
        app,
        ScreenshotView {
            session_id: state.new_session(),
            status: Status::Error,
            error: Some(message),
            needs_permission,
            ..Default::default()
        },
    );
    window::show(app, None, None);
}

/// Shows the screenshot right away, then runs OCR and starts the translation.
fn open_capture(app: &AppHandle, png: Vec<u8>, cursor: Option<PhysicalPosition<i32>>) {
    let state = app.state::<ScreenshotState>();
    app.state::<Jobs>().cancel(ID);
    let session_id = state.new_session();

    let image = match image::load_from_memory_with_format(&png, image::ImageFormat::Png) {
        Ok(image) => image.to_rgba8(),
        Err(error) => {
            show_error(app, &capture::CaptureError::Failed(format!("unreadable image: {error}")));
            return;
        }
    };
    let (width, height) = image.dimensions();
    let png = Arc::new(png);
    *state.capture.lock().unwrap() = Some(Capture { png: png.clone(), source: None });
    state.publish(
        app,
        ScreenshotView {
            session_id,
            status: if ocr::ready() { Status::Recognizing } else { Status::Preparing },
            image_width: width,
            image_height: height,
            provider_name: own_provider_name(app),
            ..Default::default()
        },
    );
    window::show(app, Some((width, height)), cursor);

    let task_app = app.clone();
    app.state::<Jobs>().spawn(ID, async move {
        let app = task_app;
        let mut prepared = Ok(());
        if !ocr::ready() {
            let task_app = app.clone();
            prepared = tauri::async_runtime::spawn_blocking(move || ocr::prepare(&task_app)).await.unwrap_or_else(|e| Err(e.to_string()));
        }
        let state = app.state::<ScreenshotState>();
        let mut view = state.view();
        if view.session_id != session_id {
            return;
        }
        if let Err(error) = prepared {
            view.status = Status::Error;
            view.error = Some(format!("Could not read the text: {error}"));
            state.publish(&app, view);
            return;
        }
        if view.status == Status::Preparing {
            view.status = Status::Recognizing;
            state.publish(&app, view);
        }

        let recognized = tauri::async_runtime::spawn_blocking(move || {
            let pixels = Pixels { width, height, rgba: image.as_raw() };
            let lines = clean::clean_lines(ocr::recognize(&png, width, height)?, &pixels);
            let blocks = layout::group_lines_with(lines, |upper, lower| separated(&pixels, upper, lower));
            Ok::<_, String>(
                blocks
                    .into_iter()
                    .map(|block| {
                        let colors = block_colors(&pixels, &block.rect, (block.line_height * 0.25).max(2.0));
                        // Measure on the glyphs themselves, not the loose OCR boxes.
                        let mut block = block;
                        let inked: Vec<Rect> =
                            block.lines.iter().map(|line| ink_bounds(&pixels, line).unwrap_or(*line)).collect();
                        let tallest = inked.iter().map(|r| r.height).fold(0.0, f32::max);
                        let size = font_size(&block.text, tallest).clamp(0.75 * block.line_height, 1.5 * block.line_height);
                        block.rect = inked.iter().skip(1).fold(inked[0], |all, r| all.union(r));
                        block.lines = inked;
                        let space = free_space(&pixels, &block.rect, colors.background, block.line_height);
                        paint(block, size, &colors, &space)
                    })
                    .collect::<Vec<_>>(),
            )
        })
        .await;

        let mut view = state.view();
        if view.session_id != session_id {
            return;
        }
        match recognized {
            Ok(Ok(blocks)) if !blocks.is_empty() => {
                let all_text: Vec<&str> = blocks.iter().map(|b| b.source.as_str()).collect();
                let source = translate::detect(&all_text.join("\n"));
                if let Some(capture) = state.capture.lock().unwrap().as_mut() {
                    capture.source = source;
                }
                view.blocks = blocks;
                *state.view.lock().unwrap() = view;
                start_translation(&app, None);
            }
            Ok(Ok(_)) => {
                view.status = Status::Error;
                view.error = Some("No text found in the screenshot.".into());
                state.publish(&app, view);
            }
            Ok(Err(error)) => {
                view.status = Status::Error;
                view.error = Some(format!("Could not read the text: {error}"));
                state.publish(&app, view);
            }
            Err(error) => {
                view.status = Status::Error;
                view.error = Some(format!("Could not read the text: {error}"));
                state.publish(&app, view);
            }
        }
    });
}

/// Characters per parallel request, and the most requests one screenshot sends. Each extra
/// request repeats the system prompt (a few hundred tokens) but cuts the wait about evenly.
const CHUNK_CHARS: usize = 400;
const MAX_CHUNKS: usize = 4;

/// A one-line block is centred (a button) when the free space on its two sides differs by
/// at most this many line heights and adds up to at most this many.
const CENTERED_SLACK: f32 = 0.6;
const CENTERED_MAX: f32 = 6.0;

/// Glyph pixels cover about 12–23% of a regular text box and 26–40% of a bold one.
const BOLD_INK: f32 = 0.25;

fn paint(block: Block, font_size: f32, colors: &BlockColors, space: &FreeSpace) -> BlockView {
    let (left, right) = (block.rect.x - space.left, space.right - block.rect.right());
    let centered = block.lines.len() == 1
        && left > 0.0
        && left + right < CENTERED_MAX * block.line_height
        && (left - right).abs() < CENTERED_SLACK * block.line_height;
    BlockView {
        rect: block.rect,
        line_height: block.line_height,
        font_size,
        line_count: block.lines.len(),
        lines: block.lines,
        space: Rect::new(space.left, block.rect.y, space.right - space.left, space.bottom - block.rect.y),
        centered,
        source: block.text,
        translation: None,
        translate: true,
        background: hex(colors.background),
        foreground: hex(colors.foreground),
        bold: colors.ink > BOLD_INK,
    }
}

fn hex([r, g, b]: [u8; 3]) -> String {
    format!("#{r:02x}{g:02x}{b:02x}")
}

/// Cache key: the same text translates differently per target.
fn target_key(target: &TranslationTarget) -> String {
    match target {
        TranslationTarget::Fixed { language } => language.id.clone(),
        TranslationTarget::Auto { primary, secondary } => format!("auto:{}/{}", primary.id, secondary.id),
    }
}

/// (Re)translates the blocks of the current screenshot, into `target_override` if given.
/// Only distinct texts that are worth translating and not cached are sent.
pub fn start_translation(app: &AppHandle, target_override: Option<String>) {
    let state = app.state::<ScreenshotState>();
    let source = match state.capture.lock().unwrap().as_ref() {
        Some(capture) => capture.source.clone(),
        None => return,
    };
    let mut view = state.view();
    if view.blocks.is_empty() {
        return;
    }

    let settings = app.state::<SettingsState>().get();
    let target = effective_target(source.as_ref(), &settings, target_override.as_deref());
    let fixed = match &target {
        TranslationTarget::Fixed { language } => Some(language.clone()),
        TranslationTarget::Auto { .. } => None,
    };
    let key = target_key(&target);

    // Fill what needs no request; collect the rest, each distinct text once.
    let mut pending: Vec<String> = Vec::new();
    {
        let cache = state.cache.lock().unwrap();
        for block in &mut view.blocks {
            block.translate = should_translate(&block.source, fixed.as_ref());
            block.translation = if !block.translate {
                Some(block.source.clone())
            } else {
                cache.get(&key, &block.source).cloned()
            };
            if block.translation.is_none() && !pending.contains(&block.source) {
                pending.push(block.source.clone());
            }
        }
    }

    view.status = if pending.is_empty() { Status::Done } else { Status::Loading };
    view.provider_name = app::llm::provider_name(app, &settings, &settings.features.screenshot.llm);
    view.source_label = source.as_ref().map(|l| l.display_name.clone()).unwrap_or_else(|| "Auto-detect".into());
    view.target_label = target_label(&target);
    view.target_override = target_override;
    view.error = None;
    view.needs_settings = false;
    state.publish(app, view.clone());
    if pending.is_empty() {
        app.state::<Jobs>().cancel(ID);
        return;
    }

    // Segment index → the blocks showing that text.
    let mut targets: HashMap<usize, Vec<usize>> = HashMap::new();
    for (i, block) in view.blocks.iter().enumerate() {
        if let Some(segment) = pending.iter().position(|text| *text == block.source)
            && block.translation.is_none()
        {
            targets.entry(segment).or_default().push(i);
        }
    }

    // Several smaller requests in parallel: the wait is set by the longest answer.
    let texts: Vec<&str> = pending.iter().map(String::as_str).collect();
    let ranges = protocol::chunks(&texts, CHUNK_CHARS, MAX_CHUNKS);
    let jobs: Vec<_> = ranges
        .iter()
        .map(|range| {
            let mut job = TranslateJob::new(protocol::numbered(&texts[range.clone()]), target.clone(), source.clone());
            job.style = PromptStyle::Screenshot;
            job
        })
        .collect();
    drop(texts);

    let task_app = app.clone();
    app.state::<Jobs>().spawn(ID, async move {
        let app = task_app;
        let state = app.state::<ScreenshotState>();
        let provider = app::llm::provider(&app, &settings, &settings.features.screenshot.llm).await;
        let streams: Vec<_> = jobs
            .into_iter()
            .enumerate()
            .map(|(chunk, job)| translate::translate(provider.clone(), job).map(move |event| (chunk, event)))
            .collect();
        // Chunk answers → segment index (into `pending`) → text.
        let segments = |answers: &[String]| {
            answers
                .iter()
                .zip(&ranges)
                .flat_map(|(answer, range)| {
                    protocol::parse(answer)
                        .into_iter()
                        .map(|(i, text)| (range.start + i, text))
                        .filter(|(segment, _)| range.contains(segment))
                })
                .collect::<Vec<_>>()
        };
        let apply = |view: &mut ScreenshotView, answers: &[String]| {
            for (segment, text) in segments(answers) {
                for &i in targets.get(&segment).into_iter().flatten() {
                    view.blocks[i].translation = Some(text.clone());
                }
            }
        };

        let mut answers = vec![String::new(); ranges.len()];
        let mut failure = None;
        let mut events = futures_util::stream::select_all(streams);
        let mut last_flush = Instant::now() - Duration::from_secs(1);
        while let Some((chunk, event)) = events.next().await {
            match event {
                Ok(TranslateEvent::Delta(delta)) => {
                    answers[chunk].push_str(&delta);
                    view.status = Status::Streaming;
                    if last_flush.elapsed() > Duration::from_millis(60) {
                        apply(&mut view, &answers);
                        state.publish(&app, view.clone());
                        last_flush = Instant::now();
                    }
                }
                Ok(TranslateEvent::Restart) => {
                    answers[chunk].clear();
                    for segment in ranges[chunk].clone() {
                        for &i in targets.get(&segment).into_iter().flatten() {
                            view.blocks[i].translation = None;
                        }
                    }
                }
                // The other chunks keep going: show what they bring, then the error.
                Err(error) => {
                    failure.get_or_insert(error);
                }
            }
        }

        apply(&mut view, &answers);
        {
            let mut cache = state.cache.lock().unwrap();
            for (segment, text) in segments(&answers) {
                if let Some(source) = pending.get(segment)
                    && !text.is_empty()
                {
                    cache.insert(&key, source, &text);
                }
            }
        }
        if let Some(error) = failure {
            view.status = Status::Error;
            view.needs_settings = error.needs_settings() || app::llm::missing_claude_key(&app, &settings, &settings.features.screenshot.llm);
            view.error = Some(error.to_string());
            state.publish(&app, view);
            return;
        }
        // A segment the model left out keeps its original text rather than a spinner.
        for block in &mut view.blocks {
            if block.translation.is_none() {
                block.translation = Some(block.source.clone());
            }
        }
        view.status = Status::Done;
        state.publish(&app, view);
    });
}

pub fn close(app: &AppHandle) {
    app.state::<Jobs>().cancel(ID);
    window::hide(app);
}
