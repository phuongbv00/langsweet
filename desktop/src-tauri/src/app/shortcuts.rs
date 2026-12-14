//! Collects every feature's global shortcuts and registers them.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};

use super::settings::SettingsState;
use crate::features;

pub const CHANGED_EVENT: &str = "shortcuts://changed";

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ShortcutStatus {
    pub id: &'static str,
    pub label: &'static str,
    pub accelerator: String,
    pub registered: bool,
    pub error: Option<String>,
}

#[derive(Default)]
pub struct ShortcutsState {
    status: Mutex<Vec<ShortcutStatus>>,
    /// While Settings records a new shortcut, nothing is registered.
    suspended: AtomicBool,
}

impl ShortcutsState {
    pub fn status(&self) -> Vec<ShortcutStatus> {
        self.status.lock().unwrap().clone()
    }
}

/// (Re-)registers all shortcuts from the current settings, then refreshes the tray.
pub fn register_all(app: &AppHandle) {
    let shortcuts = app.global_shortcut();
    if let Err(error) = shortcuts.unregister_all() {
        log::warn!("could not unregister shortcuts: {error}");
    }

    let state = app.state::<ShortcutsState>();
    let mut status = Vec::new();
    if !state.suspended.load(Ordering::SeqCst) {
        let settings = app.state::<SettingsState>().get();
        for feature in features::all() {
            for spec in feature.shortcuts(&settings) {
                let action = spec.action.clone();
                let result = shortcuts.on_shortcut(spec.accelerator.as_str(), move |app, _shortcut, event| {
                    if event.state == ShortcutState::Pressed {
                        action(app);
                    }
                });
                if let Err(error) = &result {
                    log::warn!("shortcut {} ({}) not registered: {error}", spec.id, spec.accelerator);
                }
                status.push(ShortcutStatus {
                    id: spec.id,
                    label: spec.label,
                    accelerator: spec.accelerator,
                    registered: result.is_ok(),
                    error: result.err().map(|e| e.to_string()),
                });
            }
        }
    }
    *state.status.lock().unwrap() = status.clone();
    let _ = app.emit(CHANGED_EVENT, &status);
    super::tray::refresh(app);
}

/// Unregisters everything (so the current combination can be recorded again) or restores it.
pub fn set_suspended(app: &AppHandle, suspended: bool) {
    app.state::<ShortcutsState>().suspended.store(suspended, Ordering::SeqCst);
    register_all(app);
}
