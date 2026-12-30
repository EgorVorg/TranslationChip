use tauri::{AppHandle, Emitter, Manager};

use crate::audio::{self, AudioSource};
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

/// Enumerates applications with active audio sessions on all render endpoints.
///
/// WASAPI enumeration is blocking and touches COM, so it runs on Tauri's
/// blocking thread pool instead of the async runtime.
#[tauri::command]
pub async fn list_sources() -> Result<Vec<AudioSource>, String> {
    tauri::async_runtime::spawn_blocking(audio::list_sources)
        .await
        .map_err(|error| error.to_string())?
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
