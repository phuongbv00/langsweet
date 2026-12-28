//! The tray / menu bar icon. Its menu is rebuilt from the features whenever settings or
//! shortcut registration change.

use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Manager};

use super::settings::SettingsState;
use super::shortcuts::ShortcutsState;
use super::updater::{self, UpdaterState};
use crate::features;

const TRAY_ID: &str = "main";
const SETTINGS_ID: &str = "app.settings";
const WELCOME_ID: &str = "app.welcome";
const QUIT_ID: &str = "app.quit";
const UPDATE_ID: &str = "app.update";

pub fn create(app: &AppHandle) -> tauri::Result<()> {
    let builder = TrayIconBuilder::with_id(TRAY_ID)
        .tooltip("LangSweet")
        .menu(&build_menu(app)?)
        .show_menu_on_left_click(true)
        .on_menu_event(|app, event| on_menu(app, event.id().as_ref()));

    // macOS: a monochrome template image that follows the menu bar's appearance.
    #[cfg(target_os = "macos")]
    let builder = builder
        .icon_templated(tauri::image::Image::from_bytes(include_bytes!("../../icons/tray-template.png"))?);
    #[cfg(not(target_os = "macos"))]
    let builder = match app.default_window_icon() {
        Some(icon) => builder.icon(icon.clone()),
        None => builder,
    };

    builder.build(app)?;
    Ok(())
}

pub fn refresh(app: &AppHandle) {
    let Some(tray) = app.tray_by_id(TRAY_ID) else { return };
    match build_menu(app) {
        Ok(menu) => {
            let _ = tray.set_menu(Some(menu));
        }
        Err(error) => log::warn!("could not rebuild the tray menu: {error}"),
    }
}

fn build_menu(app: &AppHandle) -> tauri::Result<Menu<tauri::Wry>> {
    let settings = app.state::<SettingsState>().get();
    let shortcuts = app.state::<ShortcutsState>().status();
    let menu = Menu::new(app)?;
    for feature in features::all() {
        let prefix = format!("{}.", feature.id());
        let own: Vec<_> = shortcuts.iter().filter(|s| s.id.starts_with(&prefix)).cloned().collect();
        for item in feature.tray_items(&settings, &own) {
            menu.append(&MenuItem::with_id(app, item.id, item.text, item.enabled, None::<&str>)?)?;
        }
        menu.append(&PredefinedMenuItem::separator(app)?)?;
    }
    if let Some((text, enabled)) = app.try_state::<UpdaterState>().and_then(|s| updater::tray_item(&s.view())) {
        menu.append(&MenuItem::with_id(app, UPDATE_ID, text, enabled, None::<&str>)?)?;
    }
    menu.append(&MenuItem::with_id(app, SETTINGS_ID, "Settings…", true, Some("CmdOrCtrl+,"))?)?;
    menu.append(&MenuItem::with_id(app, WELCOME_ID, "Getting Started…", true, None::<&str>)?)?;
    menu.append(&PredefinedMenuItem::separator(app)?)?;
    menu.append(&MenuItem::with_id(app, QUIT_ID, "Quit LangSweet", true, Some("CmdOrCtrl+Q"))?)?;
    Ok(menu)
}

fn on_menu(app: &AppHandle, id: &str) {
    match id {
        SETTINGS_ID => super::windows::open_settings(app),
        WELCOME_ID => super::windows::open_welcome(app),
        UPDATE_ID => {
            let app = app.clone();
            tauri::async_runtime::spawn(async move { updater::install(&app).await });
        }
        QUIT_ID => app.exit(0),
        _ => {
            if let Some(feature) = features::all().iter().find(|f| id.starts_with(&format!("{}.", f.id()))) {
                feature.on_tray(app, id);
            }
        }
    }
}
