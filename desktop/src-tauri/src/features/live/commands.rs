//! Commands of the live feature (prefix `live_`).

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, State};
use tauri_plugin_opener::OpenerExt;

use super::transcripts::{Minutes, Transcript, TranscriptId, TranscriptInfo};
use super::{LiveSnapshot, LiveState, MinutesView, capture, speech, store, window};
use crate::app::settings::{LiveAudio, SettingsState};

/// Current state, for a window page that (re)loads.
#[tauri::command]
pub fn live_state(state: State<LiveState>) -> LiveSnapshot {
    state.snapshot()
}

#[tauri::command]
pub fn live_start(app: AppHandle) {
    super::start(&app);
}

#[tauri::command]
pub fn live_stop(app: AppHandle) {
    super::stop(&app);
}

/// Stops listening and hides the popup; what was said is kept as a transcript.
#[tauri::command]
pub fn live_close(app: AppHandle) {
    super::close(&app);
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveOptions {
    audio: LiveAudio,
    microphone: Option<String>,
    source_language: String,
    target_language: Option<String>,
}

/// Saves the choices made in the popup. A running session goes on with them (`on_settings_changed`).
#[tauri::command]
pub fn live_configure(app: AppHandle, options: LiveOptions) -> Result<(), String> {
    let mut settings = app.state::<SettingsState>().get();
    let live = &mut settings.features.live;
    live.audio = options.audio;
    live.microphone = options.microphone;
    live.source_language = options.source_language;
    live.target_language = options.target_language;
    crate::app::commands::save(&app, settings).map(|_| ())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveSupport {
    supported: bool,
    system_audio: bool,
    languages: Vec<&'static str>,
}

#[tauri::command]
pub fn live_support() -> LiveSupport {
    LiveSupport { supported: capture::supported(), system_audio: capture::system_audio(), languages: speech::languages() }
}

/// The microphones that are connected now.
#[tauri::command(async)] // off the main thread: a device may take a while to answer
pub fn live_microphones() -> Vec<capture::Microphone> {
    capture::microphones()
}

/// macOS: System Settings → Privacy & Security, at the permission for `kind`.
#[tauri::command]
pub fn live_open_permission_settings(app: AppHandle, kind: String) {
    if cfg!(target_os = "macos") {
        // Listening to other apps' sound is listed with Screen Recording.
        let pane = if kind == "microphone" { "Privacy_Microphone" } else { "Privacy_ScreenCapture" };
        let url = format!("x-apple.systempreferences:com.apple.preference.security?{pane}");
        if let Err(error) = app.opener().open_url(url, None::<&str>) {
            log::warn!("could not open System Settings: {error}");
        }
    }
}

/// The saved talks, newest first.
#[tauri::command(async)] // off the main thread: reads every file
pub fn live_transcripts(app: AppHandle, state: State<LiveState>) -> Result<Vec<TranscriptInfo>, String> {
    let current = state.snapshot().view.transcript_id;
    Ok(store(&app)?.list(current))
}

/// One saved talk with its minutes.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TranscriptDetail {
    #[serde(flatten)]
    transcript: Transcript,
    minutes: Option<Minutes>,
    /// Minutes that are being written, or could not be.
    writing: Option<MinutesView>,
    /// The file with its sound, once the talk is over.
    audio: Option<std::path::PathBuf>,
}

#[tauri::command(async)]
pub fn live_transcript(app: AppHandle, state: State<LiveState>, id: TranscriptId) -> Result<TranscriptDetail, String> {
    let store = store(&app)?;
    let writing = state.minutes.lock().unwrap().clone().filter(|view| view.transcript_id == id);
    let audio = store.sound(id).filter(|_| state.snapshot().view.transcript_id != Some(id));
    Ok(TranscriptDetail { transcript: store.load(id)?, minutes: store.minutes(id), writing, audio })
}

#[tauri::command]
pub fn live_notes(app: AppHandle, id: TranscriptId) -> Result<String, String> {
    Ok(store(&app)?.notes(id))
}

/// Called on each change. On the main thread, so that they are saved in order.
#[tauri::command]
pub fn live_notes_save(app: AppHandle, id: TranscriptId, text: String) -> Result<(), String> {
    super::save_notes(&app, id, &text)
}

/// macOS: the popup or one of its edges (see `window::drag`) was grabbed, or is dragged.
#[tauri::command]
pub fn live_drag(app: AppHandle, edges: String, start: bool) {
    #[cfg(target_os = "macos")]
    if start { window::drag::start(&app) } else { window::drag::to(&app, &edges) }
    #[cfg(not(target_os = "macos"))]
    let _ = (app, edges, start);
}

/// Deletes a talk and its minutes for good. Not the one in the popup, which would be saved again.
#[tauri::command(async)]
pub fn live_transcript_delete(app: AppHandle, state: State<LiveState>, id: TranscriptId) -> Result<(), String> {
    if state.snapshot().view.transcript_id == Some(id) {
        return Err("This session is still open. Close the live window first.".into());
    }
    if state.minutes.lock().unwrap().as_ref().is_some_and(|view| view.transcript_id == id) {
        super::cancel_minutes(&app);
    }
    store(&app)?.delete(id)
}

/// Saves `text` as a new file in the Downloads folder and shows it there.
#[tauri::command(async)]
pub fn live_transcript_export(app: AppHandle, name: String, text: String) -> Result<(), String> {
    let folder = app.path().download_dir().map_err(|e| e.to_string())?;
    let name: String = name.chars().map(|c| if c.is_control() || "/\\:*?\"<>|".contains(c) { ' ' } else { c }).take(80).collect();
    let name = name.trim().trim_start_matches('.');
    let name = if name.is_empty() { "Transcript" } else { name };
    for n in 1.. {
        let path = folder.join(if n == 1 { format!("{name}.md") } else { format!("{name} {n}.md") });
        match std::fs::File::create_new(&path) {
            Ok(mut file) => {
                std::io::Write::write_all(&mut file, text.as_bytes()).map_err(|e| e.to_string())?;
                return app.opener().reveal_item_in_dir(&path).map_err(|e| e.to_string());
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error.to_string()),
        }
    }
    Ok(())
}

/// Writes the minutes of talk `id`, replacing older ones; progress arrives as `live://minutes`.
#[tauri::command]
pub fn live_minutes_write(app: AppHandle, id: TranscriptId) {
    super::write_minutes(&app, id);
}

#[tauri::command]
pub fn live_minutes_cancel(app: AppHandle) {
    super::cancel_minutes(&app);
}

#[tauri::command]
pub async fn live_open_transcripts(app: AppHandle, id: Option<TranscriptId>) {
    window::open_transcripts(&app, id);
}
