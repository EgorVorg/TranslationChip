//! System tray icon and menu.

use tauri::AppHandle;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::TrayIconBuilder;

use crate::editor;
use crate::overlay;

/// Tray icon id.
const TRAY_ID: &str = "main-tray";
/// Menu item ids.
const MENU_TOGGLE_OVERLAY: &str = "toggle-overlay";
const MENU_SETTINGS: &str = "settings";
const MENU_QUIT: &str = "quit";

/// Creates the tray icon with the "Toggle overlay", "Settings" and "Quit"
/// menu items. The tray uses the application icon.
pub fn create(app: &AppHandle) -> tauri::Result<()> {
    let toggle_overlay = MenuItem::with_id(
        app,
        MENU_TOGGLE_OVERLAY,
        "Toggle overlay",
        true,
        None::<&str>,
    )?;
    let settings = MenuItem::with_id(app, MENU_SETTINGS, "Settings", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, MENU_QUIT, "Quit", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&toggle_overlay, &settings, &quit])?;

    let mut builder = TrayIconBuilder::with_id(TRAY_ID)
        .menu(&menu)
        .tooltip("TranslationChip")
        .on_menu_event(|app, event| match event.id.as_ref() {
            MENU_TOGGLE_OVERLAY => {
                if !editor::session_open(app) {
                    let _ = overlay::toggle_visible(app);
                }
            }
            MENU_SETTINGS => crate::show_main_window(app),
            MENU_QUIT => app.exit(0),
            _ => {}
        });
    if let Some(icon) = app.default_window_icon().cloned() {
        builder = builder.icon(icon);
    }

    // The tray icon is kept alive by Tauri's resource table, so the returned
    // handle does not need to be stored here.
    let _tray = builder.build(app)?;
    Ok(())
}
