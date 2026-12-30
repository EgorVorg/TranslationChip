pub mod commands;
pub mod models;
pub mod overlay;
pub mod translate;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .setup(|app| {
            overlay::create_overlay(app.handle())?;
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![commands::set_overlay_visible])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
