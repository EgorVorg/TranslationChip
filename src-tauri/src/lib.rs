pub mod asr;
pub mod audio;
pub mod commands;
pub mod models;
pub mod overlay;
pub mod settings;
pub mod state;
pub mod subtitle;
pub mod translate;

use tauri::Manager;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .setup(|app| {
            let path = settings::settings_path(app.handle());
            let loaded = settings::load(&path);
            app.manage(state::AppState {
                settings: std::sync::Mutex::new(loaded),
            });
            overlay::create_overlay(app.handle())?;
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::set_overlay_visible,
            commands::get_settings,
            commands::set_settings,
            commands::list_sources
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
