//! Feature "selection": select text anywhere → shortcut → popup with the streamed translation.

pub mod commands;
mod popup;
mod reader;
mod replace;

use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use futures_util::StreamExt;
use langsweet_core::translate::{self, Language, TranslateEvent, TranslateJob};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_clipboard_manager::ClipboardExt;

use super::{Feature, ShortcutSpec, TrayItem};
use crate::app::jobs::Jobs;
use crate::app::settings::{Settings, SettingsState};
use crate::app::shortcuts::ShortcutStatus;
use crate::app::windows::{self, DesktopPoint};
use crate::app::{self, effective_target, target_label};

pub const ID: &str = "selection";
const TRANSLATE_ID: &str = "selection.translate";
const SESSION_EVENT: &str = "selection://session";
const TRANSLATION_EVENT: &str = "selection://translation";

pub struct SelectionFeature;

impl Feature for SelectionFeature {
    fn id(&self) -> &'static str {
        ID
    }

    fn setup(&self, app: &AppHandle) -> tauri::Result<()> {
        app.manage(SelectionState::default());
        popup::create(app)
    }

    fn shortcuts(&self, settings: &Settings) -> Vec<ShortcutSpec> {
        vec![ShortcutSpec {
            id: TRANSLATE_ID,
            label: "Translate selection",
            accelerator: settings.features.selection.hotkey.clone(),
            cli_flag: "--translate",
            action: std::sync::Arc::new(trigger),
        }]
    }

    fn tray_items(&self, settings: &Settings, shortcuts: &[ShortcutStatus]) -> Vec<TrayItem> {
        let mut items = vec![TrayItem {
            id: TRANSLATE_ID.into(),
            text: format!("Translate Selection ({})", display_accelerator(&settings.features.selection.hotkey)),
            enabled: true,
        }];
        if shortcuts.iter().any(|s| s.id == TRANSLATE_ID && !s.registered) {
            items.push(TrayItem {
                id: "selection.shortcut-warning".into(),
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
        if args.iter().any(|a| a == "--translate") {
            trigger(app);
            true
        } else if args.iter().any(|a| a == "--preview-popup") {
            show_preview(app);
            true
        } else {
            false
        }
    }
}

/// "Alt+KeyT" → "⌥T" on macOS, "Alt+T" elsewhere.
pub fn display_accelerator(accelerator: &str) -> String {
    let mac = cfg!(target_os = "macos");
    let parts: Vec<String> = accelerator
        .split('+')
        .map(|part| {
            let lower = part.to_ascii_lowercase();
            let name = match lower.as_str() {
                "alt" | "option" => if mac { "⌥" } else { "Alt" },
                "ctrl" | "control" => if mac { "⌃" } else { "Ctrl" },
                "shift" => if mac { "⇧" } else { "Shift" },
                "super" | "cmd" | "command" | "meta" => if mac { "⌘" } else { "Win" },
                "commandorcontrol" | "cmdorctrl" => if mac { "⌘" } else { "Ctrl" },
                _ => {
                    let key = part.strip_prefix("Key").or_else(|| part.strip_prefix("Digit")).unwrap_or(part);
                    return match key {
                        "Space" => "Space".into(),
                        "Enter" => if mac { "↩".into() } else { "Enter".into() },
                        "Tab" => if mac { "⇥".into() } else { "Tab".into() },
                        other => other.to_uppercase(),
                    };
                }
            };
            name.to_string()
        })
        .collect();
    parts.join(if mac { "" } else { "+" })
}

/// The text shown in the popup and what it was detected as.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Session {
    pub id: u64,
    pub source_text: String,
    pub source: Option<Language>,
    /// Set when nothing could be read (no selection, no permission).
    pub error: Option<String>,
    pub needs_accessibility: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Status {
    #[default]
    Idle,
    Loading,
    Streaming,
    Done,
    Error,
}

/// Full state of the current translation; every update sends the whole thing.
#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TranslationView {
    pub session_id: u64,
    pub status: Status,
    pub text: String,
    pub provider_name: String,
    pub source_label: String,
    pub target_label: String,
    /// Language picked in the popup; `None` = automatic.
    pub target_override: Option<String>,
    pub error: Option<String>,
    pub needs_settings: bool,
}

#[derive(Default)]
pub struct SelectionState {
    next_id: AtomicU64,
    session: Mutex<Option<Session>>,
    translation: Mutex<TranslationView>,
    /// The app the current session's text was read from, for "Replace".
    target: Mutex<replace::Target>,
    /// The white space selected around that text; "Replace" puts it back.
    around: Mutex<(String, String)>,
    pub(crate) popup: Mutex<popup::PopupPlacement>,
}

impl SelectionState {
    pub fn snapshot(&self) -> (Option<Session>, TranslationView) {
        (self.session.lock().unwrap().clone(), self.translation.lock().unwrap().clone())
    }

    fn publish(&self, app: &AppHandle, view: TranslationView) {
        *self.translation.lock().unwrap() = view.clone();
        let _ = app.emit_to(popup::LABEL, TRANSLATION_EVENT, view);
    }
}

/// Hotkey / tray / `--translate`: read the selection, then open the popup.
pub fn trigger(app: &AppHandle) {
    let cursor = windows::cursor(app);
    // Before the popup takes focus.
    *app.state::<SelectionState>().target.lock().unwrap() = replace::capture_target();
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let read = tauri::async_runtime::spawn_blocking(reader::read_selected_text).await;
        let (text, error, needs_accessibility) = match read {
            Ok(Ok(Some(selection))) => {
                *app.state::<SelectionState>().around.lock().unwrap() = (selection.before, selection.after);
                (selection.text, None, false)
            }
            Ok(Ok(None)) => (String::new(), Some("No selected text found.".to_string()), false),
            Ok(Err(reader::ReadError::AccessibilityDenied)) => {
                app::request_accessibility();
                (
                    String::new(),
                    Some(
                        "LangSweet needs Accessibility access to read the selected text. Enable LangSweet in \
System Settings → Privacy & Security → Accessibility, then try again."
                            .to_string(),
                    ),
                    true,
                )
            }
            Err(error) => (String::new(), Some(format!("Could not read the selection: {error}")), false),
        };
        open_session(&app, text, error, needs_accessibility, cursor);
    });
}

fn open_session(
    app: &AppHandle,
    text: String,
    error: Option<String>,
    needs_accessibility: bool,
    cursor: Option<DesktopPoint>,
) {
    let state = app.state::<SelectionState>();
    app.state::<Jobs>().cancel(ID);
    let session = Session {
        id: state.next_id.fetch_add(1, Ordering::SeqCst) + 1,
        source: if error.is_none() { translate::detect(&text) } else { None },
        source_text: text,
        error,
        needs_accessibility,
    };
    *state.session.lock().unwrap() = Some(session.clone());
    state.publish(app, TranslationView { session_id: session.id, ..Default::default() });
    let _ = app.emit_to(popup::LABEL, SESSION_EVENT, &session);

    popup::show(app, cursor);
    if session.error.is_none() {
        start_translation(app, None);
    }
}

/// (Re)starts the translation of the current session, into `target_override` if given.
pub fn start_translation(app: &AppHandle, target_override: Option<String>) {
    let state = app.state::<SelectionState>();
    let Some(session) = state.session.lock().unwrap().clone() else { return };
    if session.error.is_some() || session.source_text.is_empty() {
        return;
    }

    let settings = app.state::<SettingsState>().get();
    let target = effective_target(session.source.as_ref(), &settings, target_override.as_deref());
    let base = TranslationView {
        session_id: session.id,
        status: Status::Loading,
        text: String::new(),
        provider_name: app::llm::provider_name(app, &settings, &settings.features.selection.llm),
        source_label: session.source.as_ref().map(|l| l.display_name.clone()).unwrap_or_else(|| "Auto-detect".into()),
        target_label: target_label(&target),
        target_override,
        error: None,
        needs_settings: false,
    };
    state.publish(app, base.clone());

    let job = TranslateJob::new(session.source_text.clone(), target, session.source.clone());
    let task_app = app.clone();
    app.state::<Jobs>().spawn(ID, async move {
        let app = task_app;
        let state = app.state::<SelectionState>();
        let mut view = base;
        let provider = app::llm::provider(&app, &settings, &settings.features.selection.llm).await;
        let mut stream = translate::translate(provider, job);
        let mut last_flush = Instant::now() - Duration::from_secs(1);
        while let Some(event) = stream.next().await {
            match event {
                Ok(TranslateEvent::Delta(delta)) => {
                    view.text.push_str(&delta);
                    view.status = Status::Streaming;
                    // At most ~20 updates per second: fewer re-renders and resizes.
                    if last_flush.elapsed() > Duration::from_millis(50) {
                        state.publish(&app, view.clone());
                        last_flush = Instant::now();
                    }
                }
                Ok(TranslateEvent::Restart) => view.text.clear(),
                Err(error) => {
                    view.status = Status::Error;
                    view.needs_settings = error.needs_settings() || app::llm::missing_claude_key(&app, &settings, &settings.features.selection.llm);
                    view.error = Some(error.to_string());
                    state.publish(&app, view);
                    return;
                }
            }
        }
        view.status = Status::Done;
        state.publish(&app, view);
    });
}

/// Closes the popup and pastes the finished translation over the selection in the source app.
pub async fn replace_selection(app: &AppHandle) -> Result<(), String> {
    let state = app.state::<SelectionState>();
    let (session, view) = state.snapshot();
    let text = view.text.trim().to_string();
    if session.is_none_or(|s| s.id != view.session_id) || view.status != Status::Done || text.is_empty() {
        return Err("The translation is not finished yet.".into());
    }
    let target = *state.target.lock().unwrap();
    close(app);
    let pasted = {
        let (before, after) = state.around.lock().unwrap().clone();
        let text = format!("{before}{text}{after}");
        tauri::async_runtime::spawn_blocking(move || replace::replace(target, &text))
            .await
            .unwrap_or_else(|e| Err(format!("Could not replace the selection: {e}")))
    };
    pasted.map_err(|error| {
        // Bring the popup back to say so, and leave the translation ready to paste by hand.
        log::warn!("replace failed: {error}");
        let copied = app.clipboard().write_text(text).is_ok();
        popup::show_again(app);
        if copied { format!("{error} The translation is on the clipboard.") } else { error }
    })
}

pub fn close(app: &AppHandle) {
    app.state::<Jobs>().cancel(ID);
    popup::hide(app);
}

/// `--preview-popup`: sample content, to check the design without an API call.
fn show_preview(app: &AppHandle) {
    let state = app.state::<SelectionState>();
    let source_text = "CSはCSが管理する専用の詳細画面があるのでそこでCS用のダイアログを表示するのがよいとおもいます。".to_string();
    let source = translate::detect(&source_text);
    let session = Session {
        id: state.next_id.fetch_add(1, Ordering::SeqCst) + 1,
        source_text,
        source: source.clone(),
        error: None,
        needs_accessibility: false,
    };
    *state.session.lock().unwrap() = Some(session.clone());
    let settings = app.state::<SettingsState>().get();
    let target = effective_target(source.as_ref(), &settings, None);
    state.publish(
        app,
        TranslationView {
            session_id: session.id,
            status: Status::Done,
            text: "## Đề xuất\nVì CS có **màn hình chi tiết riêng**, tôi nghĩ nên hiển thị hộp thoại dành cho CS ở đó.\n\n\
- Tránh việc hành vi thay đổi tùy theo *người dùng đăng nhập*\n\
- Giữ `CSDialog` tách biệt khỏi màn hình Admin\n\
1. Hoàn thiện trước ngày 23/12\n\
2. Nếu dời triển khai sang năm sau thì revert"
                .into(),
            provider_name: app::llm::provider_name(app, &settings, &settings.features.selection.llm),
            source_label: source.map(|l| l.display_name).unwrap_or_else(|| "Auto-detect".into()),
            target_label: target_label(&target),
            ..Default::default()
        },
    );
    let _ = app.emit_to(popup::LABEL, SESSION_EVENT, &session);
    popup::show(app, None);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accelerator_display() {
        let expected = if cfg!(target_os = "macos") { "⌥T" } else { "Alt+T" };
        assert_eq!(display_accelerator("Alt+KeyT"), expected);
        let expected = if cfg!(target_os = "macos") { "⌃⇧1" } else { "Ctrl+Shift+1" };
        assert_eq!(display_accelerator("Control+Shift+Digit1"), expected);
    }

    #[test]
    fn default_hotkey_parses() {
        use tauri_plugin_global_shortcut::Shortcut;
        assert!(Settings::default().features.selection.hotkey.parse::<Shortcut>().is_ok());
        assert!(Settings::default().features.screenshot.hotkey.parse::<Shortcut>().is_ok());
        assert!("Alt+Space".parse::<Shortcut>().is_ok());
    }

    #[test]
    fn target_resolution() {
        let settings = Settings::default(); // primary = Vietnamese
        let english = Language::english();
        assert_eq!(target_label(&effective_target(Some(&english), &settings, None)), "Vietnamese");
        assert_eq!(target_label(&effective_target(Some(&Language::vietnamese()), &settings, None)), "English");
        assert_eq!(target_label(&effective_target(None, &settings, None)), "Vietnamese / English");
        assert_eq!(target_label(&effective_target(Some(&english), &settings, Some("ja"))), "Japanese");
    }
}
