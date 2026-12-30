use tauri::AppHandle;

use crate::overlay;

/// Shows or hides the subtitle overlay window.
#[tauri::command]
pub fn set_overlay_visible(app: AppHandle, visible: bool) -> Result<(), String> {
    overlay::set_visible(&app, visible).map_err(|error| error.to_string())
}
