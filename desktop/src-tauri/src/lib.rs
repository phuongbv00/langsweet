mod app;
mod features;

use tauri::{AppHandle, RunEvent};

use app::settings::SettingsState;
use app::{Http, jobs::Jobs, secrets::Secrets, shortcuts::ShortcutsState};

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        // Must be first: a second launch forwards its arguments here and exits.
        .plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
            handle_cli(app, &args, true);
        }))
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(tauri_plugin_autostart::Builder::new().build())
        .plugin(tauri_plugin_store::Builder::new().build())
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(SettingsState::default())
        .manage(Secrets::default())
        .manage(Jobs::default())
        .manage(ShortcutsState::default())
        .manage(Http(langsweet_core::llm::http_client()))
        .invoke_handler(tauri::generate_handler![
            app::commands::app_catalog,
            app::commands::app_platform,
            app::commands::app_get_settings,
            app::commands::app_update_settings,
            app::commands::app_profiles,
            app::commands::app_profile_save,
            app::commands::app_profile_get_key,
            app::commands::app_profile_use,
            app::commands::app_profile_remove,
            app::commands::app_profile_models,
            app::commands::app_free_quota,
            app::commands::app_test_connection,
            app::commands::app_open_settings,
            app::commands::app_open_accessibility_settings,
            app::commands::app_update_state,
            app::commands::app_update_check,
            app::commands::app_update_install,
            app::commands::shortcuts_status,
            app::commands::shortcuts_suspend,
            features::selection::commands::selection_state,
            features::selection::commands::selection_translate,
            features::selection::commands::selection_close,
            features::selection::commands::selection_replace,
            features::selection::commands::selection_resize,
            features::screenshot::commands::screenshot_state,
            features::screenshot::commands::screenshot_image,
            features::screenshot::commands::screenshot_translate,
            features::screenshot::commands::screenshot_close,
            features::screenshot::commands::screenshot_trigger,
            features::screenshot::commands::screenshot_open_permission_settings,
            features::screenshot::commands::screenshot_support,
            features::live::commands::live_state,
            features::live::commands::live_start,
            features::live::commands::live_stop,
            features::live::commands::live_close,
            features::live::commands::live_configure,
            features::live::commands::live_support,
            features::live::commands::live_microphones,
            features::live::commands::live_open_permission_settings,
            features::live::commands::live_notes,
            features::live::commands::live_notes_save,
            features::live::commands::live_drag,
            features::live::commands::live_transcripts,
            features::live::commands::live_transcript,
            features::live::commands::live_transcript_delete,
            features::live::commands::live_transcript_export,
            features::live::commands::live_minutes_write,
            features::live::commands::live_minutes_cancel,
            features::live::commands::live_open_transcripts,
        ])
        .setup(|app| {
            // Menu bar only, no Dock icon.
            #[cfg(target_os = "macos")]
            app.set_activation_policy(tauri::ActivationPolicy::Accessory);

            let handle = app.handle().clone();
            let (settings, introduce) = app::settings::load(&handle);
            for feature in features::all() {
                feature.setup(&handle)?;
            }
            app::updater::setup(&handle);
            app::tray::create(&handle)?;
            app::shortcuts::register_all(&handle);

            let args: Vec<String> = std::env::args().collect();
            let handled = handle_cli(&handle, &args, false);
            let welcome = introduce && !handled;
            // The Welcome window explains the permission first and asks for it on a click.
            if !welcome && !app::accessibility_trusted() {
                app::request_accessibility();
            }
            if welcome {
                app::windows::open_welcome(&handle);
            } else if !handled {
                // Off the main thread: the credential store may show an access prompt.
                let handle = handle.clone();
                std::thread::spawn(move || {
                    let choices = settings.features.llm_choices();
                    if choices.iter().any(|choice| app::llm::missing_claude_key(&handle, &settings, choice)) {
                        // Ask for an API key.
                        app::windows::open_settings_at(&handle, Some("providers"));
                    }
                });
            }
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("error while building LangSweet")
        .run(|app, event| match event {
            // Closing every window must not quit a tray app.
            RunEvent::ExitRequested { code: None, api, .. } => api.prevent_exit(),
            RunEvent::Exit => features::all().iter().for_each(|feature| feature.on_exit(app)),
            #[cfg(target_os = "macos")]
            RunEvent::Reopen { .. } => app::windows::reopen(app),
            _ => {
                let _ = app;
            }
        });
}

/// Feature flags (`--translate`, `--preview-popup`, `--screenshot`…). A plain second launch opens Settings
/// (or Welcome, while it is open), since a tray app has no other window to bring forward.
fn handle_cli(app: &AppHandle, args: &[String], from_second_instance: bool) -> bool {
    let handled = features::all().iter().any(|feature| feature.on_cli(app, args));
    if !handled && from_second_instance {
        app::windows::reopen(app);
    }
    handled
}
