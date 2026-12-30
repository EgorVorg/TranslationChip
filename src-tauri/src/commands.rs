use tauri::{AppHandle, Emitter, Manager};

use crate::overlay;
use crate::settings::{self, Settings};
use crate::state::AppState;

/// Shows or hides the subtitle overlay window.
#[tauri::command]
pub fn set_overlay_visible(app: AppHandle, visible: bool) -> Result<(), String> {
    overlay::set_visible(&app, visible).map_err(|error| error.to_string())
}

/// Returns a snapshot of the current settings.
#[tauri::command]
pub fn get_settings(app: AppHandle) -> Settings {
    app.state::<AppState>().settings()
}

/// Persists new settings, updates the shared state and notifies windows.
#[tauri::command]
pub fn set_settings(app: AppHandle, settings: Settings) -> Result<(), String> {
    let path = settings::settings_path(&app);
    settings::save(&path, &settings).map_err(|error| error.to_string())?;
    app.state::<AppState>().set_settings(settings.clone());
    app.emit("settings-updated", &settings)
        .map_err(|error| error.to_string())
}
