//! Feature "live": what the computer plays or the microphone hears → speech recognition →
//! a popup with what is said and its translation, while it is said.
//!
//! [`langsweet_core::live`] is the flow itself (lines, translation with the whole talk as
//! context); this module gives it sound, settings and a window, and keeps the transcripts.

mod capture;
pub mod commands;
mod level;
mod recording;
mod speech;
mod transcripts;
mod window;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use futures_util::StreamExt;
use langsweet_core::live::{self, Command, Line, Memory, Source, Translation, Update};
use langsweet_core::llm::LlmError;
use langsweet_core::stt::{PcmFrame, SttConfig, SttError, SttSession, SttStream, audio::read_wav};
use langsweet_core::translate::Language;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::mpsc::{self, UnboundedSender};

use self::capture::{Capture, CaptureError, Keep, Sound};
use self::level::Meter;
use self::recording::Recorder;
use self::transcripts::{Minutes, Store, Transcript, TranscriptId};
use super::{Feature, ShortcutSpec, TrayItem};
use crate::app::jobs::Jobs;
use crate::app::llm::{self, Profile};
use crate::app::settings::{LiveAudio, LiveSettings, Settings, SettingsState};
use crate::app::shortcuts::ShortcutStatus;
use crate::features::selection::display_accelerator;

pub const ID: &str = "live";
const TOGGLE_ID: &str = "live.toggle";
/// Jobs besides the talk itself (`ID`): getting ready to listen, and to translate.
const START_JOB: &str = "live.start";
const TRANSLATION_JOB: &str = "live.translation";
/// Keeping the transcript up to date, and writing minutes.
const SAVE_JOB: &str = "live.save";
const MINUTES_JOB: &str = "live.minutes";
/// How much of a talk a crash can cost.
const SAVE_EVERY: Duration = Duration::from_secs(3);
/// How much of the user's notes goes into the minutes, in characters.
const LONGEST_NOTES: usize = 4000;
const TRANSCRIPTS_ID: &str = "live.transcripts";

const VIEW_EVENT: &str = "live://view";
const LINE_EVENT: &str = "live://line";
/// How loud a source is now ([`LevelView`]).
const LEVEL_EVENT: &str = "live://level";
/// A microphone was connected or disconnected.
const MICROPHONES_EVENT: &str = "live://microphones";
const RESET_EVENT: &str = "live://reset";
/// The saved transcripts changed.
const TRANSCRIPTS_EVENT: &str = "live://transcripts";
const MINUTES_EVENT: &str = "live://minutes";

/// The rate recordings for `--live-recording` are kept at, which is what the recognizer takes.
const RECORDING_RATE: u32 = 16_000;

pub struct LiveFeature;

impl Feature for LiveFeature {
    fn id(&self) -> &'static str {
        ID
    }

    fn setup(&self, app: &AppHandle) -> tauri::Result<()> {
        app.manage(LiveState::default());
        let watcher = app.clone();
        capture::watch_microphones(move || {
            let _ = watcher.emit(MICROPHONES_EVENT, ());
        });
        let app_ = app.clone();
        // The sound of talks that ended with the app, or with a crash.
        std::thread::spawn(move || {
            if let Ok(store) = store(&app_) {
                for id in store.uncompressed().into_iter().filter(|&id| !is_running(&app_, id)) {
                    if store.load(id).is_ok_and(|transcript| !transcript.lines.is_empty()) {
                        compress(&app_, &store, id);
                    } else {
                        let _ = std::fs::remove_file(store.recording_path(id));
                    }
                }
            }
        });
        window::create(app)
    }

    fn shortcuts(&self, settings: &Settings) -> Vec<ShortcutSpec> {
        if !capture::supported() {
            return Vec::new();
        }
        vec![ShortcutSpec {
            id: TOGGLE_ID,
            label: "Translate live speech",
            accelerator: settings.features.live.hotkey.clone(),
            cli_flag: "--live",
            action: Arc::new(toggle),
        }]
    }

    fn tray_items(&self, settings: &Settings, shortcuts: &[ShortcutStatus]) -> Vec<TrayItem> {
        if !capture::supported() {
            return Vec::new();
        }
        let mut items = vec![TrayItem {
            id: TOGGLE_ID.into(),
            text: format!("Translate Live Speech ({})", display_accelerator(&settings.features.live.hotkey)),
            enabled: true,
        }];
        if shortcuts.iter().any(|s| s.id == TOGGLE_ID && !s.registered) {
            items.push(TrayItem {
                id: "live.shortcut-warning".into(),
                text: "⚠︎ Shortcut is in use by another app".into(),
                enabled: false,
            });
        }
        items.push(TrayItem { id: TRANSCRIPTS_ID.into(), text: "Live Records…".into(), enabled: true });
        items
    }

    fn on_tray(&self, app: &AppHandle, id: &str) {
        match id {
            TOGGLE_ID => toggle(app),
            TRANSCRIPTS_ID => window::open_transcripts(app, None),
            _ => {}
        }
    }

    fn on_exit(&self, app: &AppHandle) {
        window::remember(app);
        save(app);
    }

    fn on_cli(&self, app: &AppHandle, args: &[String]) -> bool {
        if let Some(path) = args.iter().position(|a| a == "--live-recording").and_then(|i| args.get(i + 1)) {
            // Runs the whole flow on a WAV file instead of a device: handy to test everything after it.
            match std::fs::read(path).map_err(|e| e.to_string()).and_then(|file| Ok(read_wav(&file, RECORDING_RATE)?)) {
                Ok(samples) => {
                    *app.state::<LiveState>().recording.lock().unwrap() = Some(Arc::new(samples));
                    reset(app);
                    open(app);
                }
                Err(error) => log::error!("--live-recording {path}: {error}"),
            }
            true
        } else if capture::supported() && args.iter().any(|a| a == "--live") {
            toggle(app);
            true
        } else {
            false
        }
    }

    fn on_settings_changed(&self, app: &AppHandle, previous: &Settings, current: &Settings) {
        let state = app.state::<LiveState>();
        let sound = |s: &Settings| (sounds(&s.features.live), speech::spoken(&s.features.live.source_language, &target(s).id));
        let translation = |s: &Settings| {
            let live = &s.features.live;
            (live.llm.clone(), s.profile_of(&live.llm).cloned(), target(s), live.source_language.clone(), live.context.clone())
        };

        let mut inner = state.inner.lock().unwrap();
        inner.describe(app, current);
        let translate = inner.talk.is_some() && (translation(previous) != translation(current) || inner.notice_needs_settings);
        let listen = matches!(inner.view.status, Status::Preparing | Status::Listening) && sound(previous) != sound(current);
        if listen {
            inner.stop_listening();
            inner.view.status = Status::Preparing;
        }
        inner.publish(app);
        drop(inner);
        if translate {
            set_translation(app);
        }
        if listen {
            listen_soon(app);
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Status {
    #[default]
    Idle,
    /// Getting the speech model (downloaded the first time) and the sound.
    Preparing,
    Listening,
    Stopped,
    Error,
}

/// What the user must open to get rid of an error.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Needs {
    Settings,
    Microphone,
    SystemAudio,
}

/// Everything the popup shows besides the lines.
#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveView {
    pub session_id: u64,
    /// Where this talk is kept, once it has started.
    pub transcript_id: Option<TranscriptId>,
    pub status: Status,
    pub audio: LiveAudio,
    pub source_language: String,
    pub target_language: String,
    pub provider_name: String,
    /// Time listened before `running_since` (milliseconds since 1970).
    pub elapsed_ms: u64,
    pub running_since: Option<u64>,
    /// Why listening stopped.
    pub error: Option<String>,
    pub needs: Option<Needs>,
    /// A problem with the translation; listening goes on.
    pub notice: Option<String>,
    /// While the speech model is downloaded.
    pub download_percent: Option<u8>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct LiveSnapshot {
    view: LiveView,
    lines: Vec<Line>,
}

#[derive(Default)]
pub struct LiveState {
    inner: Mutex<Inner>,
    speech: speech::Loaded,
    /// The popup was shown before: it stays where it is.
    placed: AtomicBool,
    /// Heard instead of a device (`--live-recording`).
    recording: Mutex<Option<Arc<PcmFrame>>>,
    /// Held while a transcript is written, so that an older one never replaces a newer one.
    saving: Mutex<()>,
    /// The last minutes asked for.
    minutes: Mutex<Option<MinutesView>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum MinutesStatus {
    Writing,
    Done,
    Error,
}

/// Minutes that are being written, or just were.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MinutesView {
    pub transcript_id: TranscriptId,
    pub status: MinutesStatus,
    /// Markdown.
    pub text: String,
    pub error: Option<String>,
    pub needs_settings: bool,
}

#[derive(Default)]
struct Inner {
    view: LiveView,
    /// Line n is at n - 1.
    lines: Vec<Line>,
    /// The running talk; there is none before the first start.
    talk: Option<UnboundedSender<Command>>,
    listening: Option<Listening>,
    /// The sound of the talk, if it is kept.
    recorder: Option<Arc<Recorder>>,
    /// Of the next speech session.
    next_listen: u64,
    error_needs: Option<Needs>,
    notice_needs_settings: bool,
    /// Something was said since the transcript was saved.
    unsaved: bool,
}

struct Listening {
    /// The speech sessions, one for each thing it listens to.
    ids: Vec<u64>,
    _captures: Vec<Capture>,
}

impl LiveState {
    pub fn snapshot(&self) -> LiveSnapshot {
        let inner = self.inner.lock().unwrap();
        LiveSnapshot { view: inner.view.clone(), lines: inner.lines.clone() }
    }
}

impl Inner {
    /// Emits under the lock, so that what the window gets is in order and never from a talk
    /// that is over.
    fn publish(&mut self, app: &AppHandle) {
        if self.view.status != Status::Preparing {
            self.view.download_percent = None;
        }
        self.view.needs = match (&self.view.error, &self.view.notice) {
            (Some(_), _) => self.error_needs,
            (None, Some(_)) => self.notice_needs_settings.then_some(Needs::Settings),
            _ => None,
        };
        let _ = app.emit_to(window::LABEL, VIEW_EVENT, &self.view);
    }

    /// What the settings say about this session.
    fn describe(&mut self, app: &AppHandle, settings: &Settings) {
        let live = &settings.features.live;
        self.view.audio = live.audio;
        self.view.source_language = live.source_language.clone();
        self.view.target_language = target(settings).id;
        self.view.provider_name = llm::provider_name(app, settings, &live.llm);
    }

    /// Time listened so far.
    fn elapsed(&self) -> u64 {
        self.view.elapsed_ms + self.view.running_since.map_or(0, |since| now().saturating_sub(since))
    }

    /// The recognizer then finishes what it has heard; the talk goes on.
    fn stop_listening(&mut self) {
        self.view.elapsed_ms = self.elapsed();
        self.view.running_since = None;
        self.view.download_percent = None;
        self.listening = None;
    }

    fn fail(&mut self, message: String, needs: Option<Needs>) {
        self.stop_listening();
        self.view.status = Status::Error;
        self.view.error = Some(message);
        self.error_needs = needs;
    }
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or_default()
}

fn target(settings: &Settings) -> Language {
    settings.features.live.target_language.as_deref().and_then(Language::with_id).unwrap_or_else(|| settings.general.primary())
}

/// Shortcut / tray / `--live`: opens the popup and listens; pressed again, stops or resumes.
pub fn toggle(app: &AppHandle) {
    let status = app.state::<LiveState>().inner.lock().unwrap().view.status;
    if window::visible(app) && matches!(status, Status::Preparing | Status::Listening) {
        stop(app);
    } else {
        open(app);
    }
}

fn open(app: &AppHandle) {
    let first = !app.state::<LiveState>().placed.swap(true, Ordering::SeqCst);
    window::show(app, first);
    start(app);
}

/// Listens, or goes on after a stop with the lines so far.
fn start(app: &AppHandle) {
    let state = app.state::<LiveState>();
    let settings = app.state::<SettingsState>().get();
    let new_talk = {
        let mut inner = state.inner.lock().unwrap();
        if matches!(inner.view.status, Status::Preparing | Status::Listening) {
            return;
        }
        inner.describe(app, &settings);
        inner.view.status = Status::Preparing;
        inner.view.error = None;
        let new_talk = inner.talk.is_none();
        if new_talk {
            let (commands, receiver) = mpsc::unbounded_channel();
            inner.talk = Some(commands);
            inner.view.transcript_id = Some(now());
            let (updated, session_id) = (app.clone(), inner.view.session_id);
            app.state::<Jobs>().spawn(ID, live::run(receiver, move |update| on_update(&updated, session_id, update)));
        }
        inner.publish(app);
        new_talk
    };
    if new_talk {
        set_translation(app);
        let app = app.clone();
        app.clone().state::<Jobs>().spawn(SAVE_JOB, async move {
            loop {
                tokio::time::sleep(SAVE_EVERY).await;
                let app = app.clone();
                let _ = tauri::async_runtime::spawn_blocking(move || save(&app)).await;
            }
        });
    }
    listen_soon(app);
}

fn stop(app: &AppHandle) {
    app.state::<Jobs>().cancel(START_JOB);
    let state = app.state::<LiveState>();
    let mut inner = state.inner.lock().unwrap();
    if matches!(inner.view.status, Status::Preparing | Status::Listening) {
        inner.stop_listening();
        inner.view.status = Status::Stopped;
        inner.publish(app);
    }
}

/// Ends the talk and empties the popup. The transcript is kept.
fn reset(app: &AppHandle) {
    {
        // Even if nothing new was said: how long it was is known only now.
        let state = app.state::<LiveState>();
        let mut inner = state.inner.lock().unwrap();
        inner.unsaved = true;
    }
    save(app);
    let jobs = app.state::<Jobs>();
    for job in [START_JOB, TRANSLATION_JOB, SAVE_JOB, ID] {
        jobs.cancel(job);
    }
    let state = app.state::<LiveState>();
    let mut inner = state.inner.lock().unwrap();
    if let Some(id) = inner.view.transcript_id {
        let recorder = inner.recorder.take();
        let (app, empty) = (app.clone(), inner.lines.iter().all(|line| line.source.is_empty() && line.tentative.is_empty()));
        inner.listening = None;
        std::thread::spawn(move || finish_recording(&app, id, recorder, empty));
    }
    let session_id = inner.view.session_id + 1;
    *inner = Inner { view: LiveView { session_id, ..LiveView::default() }, ..Inner::default() };
    inner.describe(app, &app.state::<SettingsState>().get());
    let _ = app.emit_to(window::LABEL, RESET_EVENT, LiveSnapshot { view: inner.view.clone(), lines: Vec::new() });
    let _ = app.emit_to(window::TRANSCRIPTS_LABEL, TRANSCRIPTS_EVENT, ()); // none is current any more
}

fn close(app: &AppHandle) {
    window::hide(app);
    reset(app);
    let state = app.state::<LiveState>();
    state.speech.forget();
    *state.recording.lock().unwrap() = None;
}

fn store(app: &AppHandle) -> Result<Store, String> {
    Ok(Store(app.path().app_local_data_dir().map_err(|e| e.to_string())?.join("transcripts")))
}

/// Whether `id` is the talk in the popup.
fn is_running(app: &AppHandle, id: TranscriptId) -> bool {
    app.state::<LiveState>().inner.lock().unwrap().view.transcript_id == Some(id)
}

/// Keeps the user's notes about a talk.
fn save_notes(app: &AppHandle, id: TranscriptId, notes: &str) -> Result<(), String> {
    let store = store(app)?;
    let is_running = is_running(app, id);
    // Not of a talk that was deleted meanwhile.
    if !is_running && store.load(id).is_err() {
        return Ok(());
    }
    store.save_notes(id, notes)?;
    if is_running {
        // A talk in which nothing was said yet is kept for its notes.
        app.state::<LiveState>().inner.lock().unwrap().unsaved = true;
    }
    Ok(())
}

/// After a talk: its sound becomes small, or is deleted if nothing was said (`empty`).
fn finish_recording(app: &AppHandle, id: TranscriptId, recorder: Option<Arc<Recorder>>, empty: bool) {
    let Ok(store) = store(app) else { return };
    if empty {
        let _ = std::fs::remove_file(store.recording_path(id));
    } else if let Some(recorder) = recorder {
        // The devices bring their last sound while they are stopped.
        for _ in 0..50 {
            if Arc::strong_count(&recorder) == 1 {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        if let Err(error) = recorder.sync() {
            log::error!("could not finish the recording: {error}");
        }
        drop(recorder);
        compress(app, &store, id);
    }
}

fn compress(app: &AppHandle, store: &Store, id: TranscriptId) {
    match recording::compress(&store.recording_path(id), &store.compressed_path(id)) {
        Ok(()) => {
            let _ = app.emit_to(window::TRANSCRIPTS_LABEL, TRANSCRIPTS_EVENT, ());
        }
        Err(error) => log::warn!("the recording {id} stays uncompressed: {error}"),
    }
}

/// Writes the transcript of the running talk if something was said since the last time.
fn save(app: &AppHandle) {
    let state = app.state::<LiveState>();
    let _one = state.saving.lock().unwrap();
    let transcript = {
        let mut inner = state.inner.lock().unwrap();
        let Some(id) = inner.view.transcript_id.filter(|_| inner.unsaved) else { return };
        inner.unsaved = false;
        if let Some(Err(error)) = inner.recorder.as_ref().map(|recorder| recorder.sync()) {
            log::error!("could not save the recording: {error}");
        }
        let mut lines = inner.lines.clone();
        for line in &mut lines {
            // Still being said: as far as it is known.
            let tentative = std::mem::take(&mut line.tentative);
            line.source = (line.source.clone() + &tentative).trim().to_string();
        }
        lines.retain(|line| !line.source.is_empty());
        Transcript {
            id,
            source_language: inner.view.source_language.clone(),
            target_language: inner.view.target_language.clone(),
            context: app.state::<SettingsState>().get().features.live.context,
            duration_ms: inner.elapsed(),
            lines,
        }
    };
    // Without a word it is worth keeping only for the notes.
    if transcript.lines.is_empty() && store(app).is_ok_and(|store| store.notes(transcript.id).trim().is_empty()) {
        return;
    }
    match store(app).and_then(|store| store.save(&transcript)) {
        Ok(()) => {
            let _ = app.emit_to(window::TRANSCRIPTS_LABEL, TRANSCRIPTS_EVENT, ());
        }
        Err(error) => {
            log::error!("could not save the transcript: {error}");
            state.inner.lock().unwrap().unsaved = true; // tried again
        }
    }
}

/// Writes the minutes of a saved talk, or of the running one so far. Only one at a time.
fn write_minutes(app: &AppHandle, id: TranscriptId) {
    let task_app = app.clone();
    let publish = |app: &AppHandle, view: MinutesView| {
        *app.state::<LiveState>().minutes.lock().unwrap() = Some(view.clone());
        let _ = app.emit_to(window::TRANSCRIPTS_LABEL, MINUTES_EVENT, view);
    };
    let writing = MinutesView { transcript_id: id, status: MinutesStatus::Writing, text: String::new(), error: None, needs_settings: false };
    app.state::<Jobs>().cancel(MINUTES_JOB);
    publish(app, writing.clone());
    app.state::<Jobs>().spawn(MINUTES_JOB, async move {
        let app = task_app;
        let mut view = writing;
        let load = {
            let app = app.clone();
            move || {
                save(&app);
                let store = store(&app)?;
                store.load(id).map(|transcript| (store, transcript))
            }
        };
        let loaded = tauri::async_runtime::spawn_blocking(load).await.unwrap_or_else(|e| Err(e.to_string()));
        let result = match loaded {
            Ok((store, transcript)) => {
                let settings = app.state::<SettingsState>().get();
                let provider = llm::provider(&app, &settings, &settings.features.live.llm).await;
                let language = Language::with_id(&transcript.target_language).unwrap_or_else(|| settings.general.primary());
                let notes: String = store.notes(id).chars().take(LONGEST_NOTES).collect();
                let brief = [transcript.context.trim(), notes.trim()].join("\n");
                let mut answer = live::minutes(provider, &transcript.lines, &language, brief.trim());
                loop {
                    match answer.next().await {
                        Some(Ok(chunk)) => {
                            view.text.push_str(&chunk);
                            publish(&app, view.clone());
                        }
                        Some(Err(error)) => break Err((error.to_string(), error.needs_settings())),
                        None if view.text.trim().is_empty() => break Err((LlmError::InvalidResponse.to_string(), false)),
                        None => {
                            let minutes = Minutes { text: view.text.trim().into(), lines: transcript.lines.len() };
                            break store.save_minutes(id, &minutes).map_err(|e| (e, false));
                        }
                    }
                }
            }
            Err(error) => Err((error, false)),
        };
        view.status = if result.is_ok() { MinutesStatus::Done } else { MinutesStatus::Error };
        if let Err((error, needs_settings)) = result {
            (view.error, view.needs_settings) = (Some(error), needs_settings);
        }
        publish(&app, view);
        let _ = app.emit_to(window::TRANSCRIPTS_LABEL, TRANSCRIPTS_EVENT, ()); // its title is now the minutes'
    });
}

/// Stops writing; minutes from before stay.
fn cancel_minutes(app: &AppHandle) {
    app.state::<Jobs>().cancel(MINUTES_JOB);
    *app.state::<LiveState>().minutes.lock().unwrap() = None;
}

fn on_update(app: &AppHandle, session_id: u64, update: Update) {
    let state = app.state::<LiveState>();
    let mut inner = state.inner.lock().unwrap();
    if inner.view.session_id != session_id {
        return;
    }
    match update {
        Update::Line(line) => {
            let _ = app.emit_to(window::LABEL, LINE_EVENT, &line);
            inner.unsaved = true;
            match inner.lines.get_mut(line.id - 1) {
                Some(old) => *old = line,
                None => inner.lines.push(line),
            }
        }
        Update::Notice(error) => {
            inner.notice_needs_settings = error.as_ref().is_some_and(LlmError::needs_settings);
            inner.view.notice = error.map(|e| e.to_string());
            inner.publish(app);
        }
        // Sessions stopped on purpose end too: only the current one matters.
        Update::Ended { id, error } if inner.listening.as_ref().is_some_and(|l| l.ids.contains(&id)) => {
            match error {
                Some(error) => inner.fail(error.to_string(), error.needs_settings().then_some(Needs::Settings)),
                None => {
                    inner.stop_listening();
                    inner.view.status = Status::Stopped;
                }
            }
            inner.publish(app);
        }
        Update::Ended { .. } => {}
    }
}

/// Tells the talk how to translate with the settings as they are now.
fn set_translation(app: &AppHandle) {
    let task_app = app.clone();
    app.state::<Jobs>().spawn(TRANSLATION_JOB, async move {
        let app = task_app;
        let settings = app.state::<SettingsState>().get();
        let live = &settings.features.live;
        let target = target(&settings);
        let translation = if base(&target.id) == base(&live.source_language) {
            Translation::Keep
        } else {
            // Reading the key may wait for the user.
            let provider = llm::provider(&app, &settings, &live.llm).await;
            let free = settings.profile_of(&live.llm).is_some_and(Profile::is_free);
            let memory = if free { Memory::Short } else { Memory::Session };
            Translation::To { provider, target, brief: live.context.clone(), memory }
        };
        if let Some(talk) = &app.state::<LiveState>().inner.lock().unwrap().talk {
            let _ = talk.send(Command::Translate(translation));
        }
    });
}

/// "zh-Hans" → "zh".
fn base(language: &str) -> &str {
    language.split('-').next().unwrap_or(language)
}

/// Gets the recognizer and the sound ready, then listens.
fn listen_soon(app: &AppHandle) {
    let task_app = app.clone();
    app.state::<Jobs>().spawn(START_JOB, async move {
        let app = task_app;
        let settings = app.state::<SettingsState>().get();
        let result = listen(&app, &settings).await;
        let state = app.state::<LiveState>();
        let mut inner = state.inner.lock().unwrap();
        if inner.view.status != Status::Preparing {
            return; // stopped meanwhile
        }
        match result {
            Ok(heard) => {
                let offset_ms = inner.elapsed();
                let (mut ids, mut captures) = (Vec::new(), Vec::new());
                for Heard { capture, events, from } in heard {
                    let id = inner.next_listen;
                    inner.next_listen += 1;
                    if let Some(talk) = &inner.talk {
                        let _ = talk.send(Command::Listen { id, events, offset_ms, from });
                    }
                    ids.push(id);
                    captures.push(capture);
                }
                inner.listening = Some(Listening { ids, _captures: captures });
                inner.view.status = Status::Listening;
                inner.view.running_since = Some(now());
            }
            Err((message, needs)) => inner.fail(message, needs),
        }
        inner.publish(&app);
    });
}

/// Shows how much of the speech model is downloaded; at the end it is being loaded.
fn show_download(app: &AppHandle, percent: u8) {
    let percent = (percent < 100).then_some(percent);
    let state = app.state::<LiveState>();
    let mut inner = state.inner.lock().unwrap();
    if inner.view.status == Status::Preparing && inner.view.download_percent != percent {
        inner.view.download_percent = percent;
        inner.publish(app);
    }
}

/// For the meters in the popup. Keep in sync with `LiveLevel` in src/lib/ipc.ts.
#[derive(Clone, Copy, Serialize)]
struct LevelView {
    source: Source,
    /// From 0 to 1.
    level: f32,
}

/// The recorder of the running talk, and how far the talk is; none if its sound is not `kept`.
fn recorder(app: &AppHandle, kept: bool) -> Option<(Arc<Recorder>, u64)> {
    let state = app.state::<LiveState>();
    let mut inner = state.inner.lock().unwrap();
    let id = inner.view.transcript_id.filter(|_| kept)?;
    if inner.recorder.is_none() {
        match store(app).and_then(|store| Recorder::create(&store.recording_path(id)).map_err(|e| e.to_string())) {
            Ok(recorder) => inner.recorder = Some(recorder),
            Err(error) => log::error!("could not start the recording: {error}"),
        }
    }
    inner.recorder.clone().map(|recorder| (recorder, inner.elapsed()))
}

/// What to listen to with these settings.
fn sounds(live: &LiveSettings) -> Vec<Sound> {
    let microphone = Sound::Microphone(live.microphone.clone());
    match live.audio {
        LiveAudio::System => vec![Sound::System],
        LiveAudio::Microphone => vec![microphone],
        LiveAudio::Both => vec![Sound::System, microphone],
    }
}

/// Sound on its way to the recognizer, and what that hears.
struct Heard {
    capture: Capture,
    events: SttStream,
    from: Option<Source>,
}

async fn listen(app: &AppHandle, settings: &Settings) -> Result<Vec<Heard>, (String, Option<Needs>)> {
    let speech_error = |e: SttError| (e.to_string(), e.needs_settings().then_some(Needs::Settings));
    let sound_error = |e: CaptureError| {
        let needs = match e {
            CaptureError::Denied(Sound::Microphone(_)) => Some(Needs::Microphone),
            CaptureError::Denied(Sound::System) => Some(Needs::SystemAudio),
            CaptureError::Failed(_) => None,
        };
        (e.to_string(), needs)
    };
    let live = &settings.features.live;
    let state = app.state::<LiveState>();
    let recording = state.recording.lock().unwrap().clone();
    let sounds = sounds(live);
    if recording.is_none() {
        for sound in &sounds {
            capture::permission(sound).await.map_err(sound_error)?;
        }
    }
    let languages = speech::spoken(&live.source_language, &target(settings).id);
    let provider = speech::provider(app, &state.speech, &languages, |percent| show_download(app, percent)).await.map_err(speech_error)?;
    let config = SttConfig { languages, key_terms: key_terms(&live.context) };
    let rate = provider.capabilities().sample_rate;
    // All that is heard is recorded, and shown in the popup as it comes.
    let keep = |source: Source| -> Keep {
        let track = recorder(app, live.keep_audio && rate == recording::RATE).map(|(recorder, offset_ms)| recorder.track(offset_ms));
        let (app, meter) = (app.clone(), Mutex::new(Meter::new()));
        Box::new(move |samples| {
            if let Some(track) = &track {
                track.add(samples);
            }
            if let Some(level) = meter.lock().unwrap().add(samples) {
                let _ = app.emit_to(window::LABEL, LEVEL_EVENT, LevelView { source, level });
            }
        })
    };
    if let Some(recording) = recording {
        let SttSession { audio, events } = provider.open(config);
        return Ok(vec![Heard { capture: capture::play(recording, RECORDING_RATE, audio, keep(Source::System)), events, from: None }]);
    }
    let mut heard = Vec::new();
    for sound in sounds {
        let from = if sound == Sound::System { Source::System } else { Source::Microphone };
        let SttSession { audio, events } = provider.open(config.clone());
        let capture = capture::start(sound, rate, audio, keep(from)).await.map_err(sound_error)?;
        heard.push(Heard { capture, events, from: Some(from) });
    }
    Ok(heard)
}

/// The names and terms in the user's note, for the recognizer: its short pieces. Sentences are
/// only for the translation.
fn key_terms(context: &str) -> Vec<String> {
    let mut terms: Vec<String> = Vec::new();
    for piece in context.split(['\n', ',', ';', '、', '。', '，', '・', ':', '：']) {
        let term = piece.trim().trim_end_matches('.');
        let short = (2..=24).contains(&term.chars().count()) && term.split_whitespace().count() <= 3;
        if short && !terms.iter().any(|t| t == term) {
            terms.push(term.into());
        }
    }
    terms.truncate(50);
    terms
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_terms_are_the_short_pieces() {
        let context = "Họp tiến độ dự án với bên khách hàng Nhật: 田中さん、仕様書, API\nAPI, x";
        assert_eq!(key_terms(context), ["田中さん", "仕様書", "API"]);
        assert!(key_terms("").is_empty());
    }

    #[test]
    fn view_json() {
        let view = LiveView { needs: Some(Needs::SystemAudio), running_since: Some(5), ..Default::default() };
        let json = serde_json::to_value(view).unwrap();
        assert_eq!((&json["needs"], &json["status"], &json["audio"]), (&"systemAudio".into(), &"idle".into(), &"system".into()));
        assert_eq!(json["runningSince"], 5);
        let line = serde_json::to_value(Line::default()).unwrap();
        assert_eq!(line["startMs"], 0);
        assert_eq!(line["status"], "speaking");
    }
}
