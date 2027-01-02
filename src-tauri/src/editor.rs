//! Modal caption box editor: window lifecycle, session and commands.

use tauri::{
    AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindow,
    WebviewWindowBuilder,
};

use crate::commands;
use crate::overlay::{self, MonitorDescriptor};
use crate::settings::{self, CaptionStyle, Settings};
use crate::state::{AppState, EditorSession};

/// Label of the caption box editor window.
pub const EDITOR_LABEL: &str = "overlay-edit";

/// Layout data the editor needs to draw and constrain the caption box.
#[derive(serde::Serialize)]
pub struct OverlayBoxLayout {
    /// Effective box left edge, logical pixels from the monitor's left edge.
    pub x: f64,
    /// Effective box top edge, logical pixels from the monitor's top edge.
    pub y: f64,
    /// Effective box width, logical pixels.
    pub width: f64,
    /// Effective box height, logical pixels.
    pub height: f64,
    /// Monitor width in logical pixels.
    pub monitor_width: f64,
    /// Monitor height in logical pixels.
    pub monitor_height: f64,
    /// Margin between the box and the monitor edges, logical pixels.
    pub margin: f64,
    /// Smallest usable box width, logical pixels.
    pub min_width: f64,
    /// Smallest usable box height, logical pixels.
    pub min_height: f64,
}

/// Brings the caption box editor window to the foreground.
fn present_editor(window: &WebviewWindow) -> Result<(), String> {
    window
        .show()
        .and_then(|()| window.unminimize())
        .and_then(|()| window.set_focus())
        .map_err(|error| format!("failed to show the caption box editor: {error}"))
}

/// Logical size of a monitor in CSS pixels.
fn logical_size(monitor: &MonitorDescriptor) -> (f64, f64) {
    (
        monitor.size.0 as f64 / monitor.scale_factor,
        monitor.size.1 as f64 / monitor.scale_factor,
    )
}

/// Computes the editor's initial layout for `settings` on `monitor`.
fn layout_for(settings: &Settings, monitor: &MonitorDescriptor) -> OverlayBoxLayout {
    let monitor_logical = logical_size(monitor);
    let box_ = overlay::effective_overlay_box(settings, monitor_logical);
    OverlayBoxLayout {
        x: box_.x,
        y: box_.y,
        width: box_.width,
        height: box_.height,
        monitor_width: monitor_logical.0,
        monitor_height: monitor_logical.1,
        margin: overlay::BOX_MARGIN,
        min_width: overlay::BOX_MIN_WIDTH,
        min_height: overlay::BOX_MIN_HEIGHT,
    }
}

/// Opens the caption box editor on the overlay's target monitor.
///
/// The session is modal: the main window and the overlay are hidden until the
/// editor closes. Opening while the editor is already open brings the
/// existing window forward instead of creating a second one.
// Window creation on Windows/WebView2 deadlocks inside a synchronous command, so
// run this command on the async runtime instead of the main thread. This is
// Tauri's documented workaround (see WebviewWindowBuilder::new's known issues).
#[tauri::command(async)]
pub fn open_overlay_box_editor(app: AppHandle) -> Result<(), String> {
    if let Some(window) = app.get_webview_window(EDITOR_LABEL) {
        return present_editor(&window);
    }
    // A capture transition that was already accepted may still show the
    // overlay when it finishes. Reserve the capture pipeline while the
    // session is inserted and the overlay is hidden, so that transition
    // re-checks the session once it gets the lock. Try-lock only: the UI
    // thread must not wait for a slow model load or audio setup.
    let Some(_capture_guard) = commands::try_lock_capture()? else {
        return Err("Capture is starting. Try Edit box again when it finishes.".to_owned());
    };
    // A session without its window can only be left over from a closed
    // window. Restore the windows it hid before opening a fresh editor.
    if session_open(&app) {
        cleanup(&app);
    }

    let settings = app.state::<AppState>().settings();
    let target = overlay::overlay_target_monitor(&app, settings.monitor.as_deref())
        .map_err(|error| error.to_string())?
        .ok_or_else(|| "No monitor available for the caption box editor.".to_owned())?;

    // Build hidden so nothing flashes before the window covers its monitor.
    let window = WebviewWindowBuilder::new(&app, EDITOR_LABEL, WebviewUrl::App("/".into()))
        .title("TranslationChip Caption Box Editor")
        .transparent(true)
        .decorations(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .resizable(false)
        .shadow(false)
        .visible(false)
        .build()
        .map_err(|error| format!("failed to create the caption box editor window: {error}"))?;

    if let Err(error) = window
        .set_position(PhysicalPosition::new(target.position.0, target.position.1))
        .and_then(|()| window.set_size(PhysicalSize::new(target.size.0, target.size.1)))
    {
        let _ = window.destroy();
        return Err(format!(
            "failed to position the caption box editor window: {error}"
        ));
    }

    let main_window = app.get_webview_window("main");
    let overlay_was_visible = overlay::is_visible(&app);
    let main_was_visible = main_window
        .as_ref()
        .and_then(|window| window.is_visible().ok())
        .unwrap_or(false);

    {
        let state = app.state::<AppState>();
        let mut editor = match state.editor.lock() {
            Ok(editor) => editor,
            Err(_) => {
                let _ = window.destroy();
                return Err("the caption box editor state is unavailable".to_owned());
            }
        };
        *editor = Some(EditorSession {
            monitor: target,
            overlay_was_visible,
            main_was_visible,
        });
    }

    // The session is recorded before hiding anything, so cleanup can restore
    // the previous visibility if any of these window operations fails.
    let opened = overlay::set_visible(&app, false)
        .map_err(|error| error.to_string())
        .and_then(|()| match &main_window {
            Some(main) => main.hide().map_err(|error| error.to_string()),
            None => Ok(()),
        })
        .and_then(|()| present_editor(&window));

    if let Err(error) = opened {
        cleanup(&app);
        let _ = window.destroy();
        return Err(error);
    }

    Ok(())
}

/// Returns the effective caption box and its limits for the editor.
///
/// The pinned session monitor wins while a session is open; otherwise the
/// monitor is resolved from the saved settings with the usual fallback.
#[tauri::command]
pub fn get_overlay_box_layout(app: AppHandle) -> Result<OverlayBoxLayout, String> {
    let state = app.state::<AppState>();
    let pinned = match state.editor.lock() {
        Ok(editor) => editor.as_ref().map(|session| session.monitor.clone()),
        Err(_) => return Err("the caption box editor state is unavailable".to_owned()),
    };
    let settings = state.settings();
    let monitor = match pinned {
        Some(monitor) => monitor,
        None => overlay::overlay_target_monitor(&app, settings.monitor.as_deref())
            .map_err(|error| error.to_string())?
            .ok_or_else(|| "No monitor available for the caption box editor.".to_owned())?,
    };
    Ok(layout_for(&settings, &monitor))
}

/// Saves the edited caption box and applies it to the overlay.
///
/// The rectangle is normalized against the monitor pinned when the editor
/// opened. The editor window stays open; the frontend closes it after a
/// successful response so this command's result reaches it.
#[tauri::command]
pub fn apply_overlay_box_edit(
    app: AppHandle,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
) -> Result<(), String> {
    let state = app.state::<AppState>();
    let monitor = {
        let editor = state
            .editor
            .lock()
            .map_err(|_| "the caption box editor state is unavailable".to_owned())?;
        let Some(session) = editor.as_ref() else {
            return Err("The caption box editor is not open.".to_owned());
        };
        session.monitor.clone()
    };

    let box_ = overlay::clamp_overlay_box(
        overlay::OverlayBox {
            x,
            y,
            width,
            height,
        },
        logical_size(&monitor),
    );

    let mut settings = state.settings();
    settings.caption_style = CaptionStyle::FixedBox;
    settings.box_x = Some(box_.x);
    settings.box_y = Some(box_.y);
    settings.box_width = box_.width;
    settings.box_height = box_.height;

    settings::save(&settings::settings_path(&app), &settings).map_err(|error| error.to_string())?;
    state.set_settings(settings.clone());
    overlay::overlay_box_geometry_for_target(&app, box_, &monitor)
        .map_err(|error| error.to_string())?;
    app.emit("settings-updated", &settings)
        .map_err(|error| error.to_string())?;
    Ok(())
}

/// Closes the caption box editor.
///
/// When the window exists, its close event performs the session cleanup. If
/// only a session remains, cleanup runs here.
#[tauri::command]
pub fn close_overlay_box_editor(app: AppHandle) -> Result<(), String> {
    if let Some(window) = app.get_webview_window(EDITOR_LABEL) {
        return window.close().map_err(|error| error.to_string());
    }
    if session_open(&app) {
        cleanup(&app);
    }
    Ok(())
}

/// Restores the windows hidden for the editor and ends the session.
///
/// Safe to call repeatedly; only the first call while a session is active has
/// an effect. The editor window is not closed here because cleanup normally
/// runs while that window is closing.
pub fn cleanup(app: &AppHandle) {
    let Some(state) = app.try_state::<AppState>() else {
        return;
    };
    let session = match state.editor.lock() {
        Ok(mut editor) => editor.take(),
        Err(_) => None,
    };
    let Some(session) = session else {
        return;
    };
    if session.overlay_was_visible {
        let _ = overlay::set_visible(app, true);
    }
    if session.main_was_visible {
        crate::show_main_window(app);
    }
}

/// Reports whether a caption box editor session is active.
///
/// Returns `false` before the application state has been managed.
pub fn session_open(app: &AppHandle) -> bool {
    app.try_state::<AppState>().is_some_and(|state| {
        state
            .editor
            .lock()
            .ok()
            .is_some_and(|editor| editor.is_some())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn monitor(size: (u32, u32), scale_factor: f64) -> MonitorDescriptor {
        MonitorDescriptor {
            name: None,
            position: (0, 0),
            size,
            scale_factor,
        }
    }

    #[test]
    fn layout_uses_the_logical_monitor_size_and_box_limits() {
        let layout = layout_for(&Settings::default(), &monitor((3840, 2160), 2.0));

        assert_eq!(layout.x, 360.0);
        assert_eq!(layout.y, 816.0);
        assert_eq!(layout.width, 1200.0);
        assert_eq!(layout.height, 240.0);
        assert_eq!(layout.monitor_width, 1920.0);
        assert_eq!(layout.monitor_height, 1080.0);
        assert_eq!(layout.margin, overlay::BOX_MARGIN);
        assert_eq!(layout.min_width, overlay::BOX_MIN_WIDTH);
        assert_eq!(layout.min_height, overlay::BOX_MIN_HEIGHT);

        let json = serde_json::to_value(&layout).unwrap();
        assert_eq!(json["x"], 360.0);
        assert_eq!(json["monitor_width"], 1920.0);
        assert_eq!(json["min_height"], overlay::BOX_MIN_HEIGHT);
        assert!(json.get("monitor").is_none());
    }
}
