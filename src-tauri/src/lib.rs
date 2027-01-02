pub mod asr;
pub mod audio;
pub mod commands;
pub mod editor;
pub mod models;
pub mod overlay;
pub mod settings;
pub mod state;
pub mod subtitle;
pub mod translate;
pub mod tray;

use std::sync::Mutex;

use tauri::{AppHandle, Manager};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};

use crate::state::{AppState, StatusInner};
use crate::subtitle::SubtitleConfig;

/// Global hotkey that toggles the subtitle overlay.
const TOGGLE_OVERLAY_SHORTCUT: &str = "Ctrl+Shift+O";

/// Shows, restores and focuses the settings window.
///
/// The caption box editor is modal, so the session controls the main window
/// while it is open. Its cleanup ends the session before restoring the window.
pub(crate) fn show_main_window(app: &AppHandle) {
    if editor::session_open(app) {
        return;
    }
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        // The single-instance plugin must be registered first: a second launch
        // has to be detected before any other plugin or setup code runs.
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            show_main_window(app);
        }))
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, _shortcut, event| {
                    // Toggle once per key press, not again on release.
                    if event.state == ShortcutState::Pressed && !editor::session_open(app) {
                        let _ = overlay::toggle_visible(app);
                    }
                })
                .build(),
        )
        .on_window_event(|window, event| {
            // Closing the caption box editor ends its modal session and
            // restores the windows the session hid.
            if window.label() == editor::EDITOR_LABEL {
                if let tauri::WindowEvent::CloseRequested { .. } = event {
                    editor::cleanup(window.app_handle());
                }
                return;
            }
            // The settings window lives in the tray: closing it hides it so
            // the tray's "Settings" item can bring it back. Only "Quit" exits.
            if window.label() != "main" {
                return;
            }
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                let _ = window.hide();
            }
        })
        .setup(|app| {
            let handle = app.handle().clone();
            let settings = settings::load(&settings::settings_path(&handle));
            let status = StatusInner::new(handle.clone());
            let models_dir = commands::models_dir();
            let model_paths = models::paths(&models_dir);

            // The actor accepts a setup-time ingress as well as the channel
            // behind `subtitle.tx()`. ASR events go through `subtitle.tx()`;
            // dropping the setup-time sender only disables that extra ingress,
            // which the actor supports.
            let (_sub_tx, sub_rx) = crossbeam_channel::unbounded();
            let (tr_tx, tr_rx) = crossbeam_channel::unbounded();
            let translation = translate::spawn_translation_worker(model_paths.ct2, 2, tr_tx);
            let subtitle = subtitle::spawn_subtitle_actor(
                handle.clone(),
                SubtitleConfig::from(&settings),
                sub_rx,
                tr_rx,
                translation.clone(),
            );
            let asr = asr::spawn_asr_worker(models_dir, status.clone());

            app.manage(AppState {
                settings: Mutex::new(settings.clone()),
                status,
                asr,
                subtitle,
                translation,
                capture: Mutex::new(None),
                editor: Mutex::new(None),
            });

            overlay::create_overlay(&handle).map_err(|error| {
                std::io::Error::other(format!("failed to create the overlay window: {error}"))
            })?;
            overlay::apply_overlay_layout(&handle, &settings).map_err(|error| {
                std::io::Error::other(format!("failed to lay out the overlay window: {error}"))
            })?;
            tray::create(&handle).map_err(|error| {
                std::io::Error::other(format!("failed to create the tray icon: {error}"))
            })?;

            // Registration can fail if another application owns the hotkey;
            // the tray menu still toggles the overlay in that case.
            if let Err(error) = handle.global_shortcut().register(TOGGLE_OVERLAY_SHORTCUT) {
                eprintln!("failed to register global shortcut {TOGGLE_OVERLAY_SHORTCUT}: {error}");
            }

            // The settings window starts hidden (see tauri.conf.json). Auto-start
            // silently when the saved source is alive and the models are ready;
            // otherwise the user needs the settings window.
            if !commands::auto_start_capture(&handle) {
                show_main_window(&handle);
            }

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::start_capture,
            commands::stop_capture,
            commands::get_status,
            commands::open_models_folder,
            commands::set_overlay_visible,
            commands::set_overlay_content_height,
            editor::open_overlay_box_editor,
            editor::get_overlay_box_layout,
            editor::apply_overlay_box_edit,
            editor::close_overlay_box_editor,
            commands::get_settings,
            commands::set_settings,
            commands::list_sources,
            commands::list_monitors
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
