//! Overlay window management and placement.

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

/// Label of the overlay webview window.
pub const OVERLAY_LABEL: &str = "overlay";
/// Overlay window width in logical pixels.
pub const OVERLAY_WIDTH: f64 = 1200.0;
/// Overlay window height in logical pixels.
pub const OVERLAY_HEIGHT: f64 = 260.0;

/// Anchor of the overlay on its monitor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OverlayPosition {
    #[default]
    BottomCenter,
    TopCenter,
    BottomLeft,
    BottomRight,
    TopLeft,
    TopRight,
}

/// Computes the overlay's top-left corner in physical screen coordinates.
pub fn compute_overlay_position(
    monitor_pos: (i32, i32),
    monitor_size: (u32, u32),
    window_size: (u32, u32),
    position: OverlayPosition,
    margin: i32,
) -> (i32, i32) {
    let (monitor_x, monitor_y) = monitor_pos;
    let (monitor_w, monitor_h) = (monitor_size.0 as i32, monitor_size.1 as i32);
    let (window_w, window_h) = (window_size.0 as i32, window_size.1 as i32);

    let x = match position {
        OverlayPosition::BottomLeft | OverlayPosition::TopLeft => monitor_x + margin,
        OverlayPosition::BottomRight | OverlayPosition::TopRight => {
            monitor_x + monitor_w - window_w - margin
        }
        OverlayPosition::BottomCenter | OverlayPosition::TopCenter => {
            monitor_x + (monitor_w - window_w) / 2
        }
    };
    let y = match position {
        OverlayPosition::TopCenter | OverlayPosition::TopLeft | OverlayPosition::TopRight => {
            monitor_y + margin
        }
        OverlayPosition::BottomCenter
        | OverlayPosition::BottomLeft
        | OverlayPosition::BottomRight => monitor_y + monitor_h - window_h - margin,
    };

    (x, y)
}

/// Creates the hidden, transparent, click-through overlay window.
///
/// Returns the existing window when it has already been created.
pub fn create_overlay(app: &AppHandle) -> tauri::Result<WebviewWindow> {
    if let Some(window) = app.get_webview_window(OVERLAY_LABEL) {
        return Ok(window);
    }

    let window = WebviewWindowBuilder::new(app, OVERLAY_LABEL, WebviewUrl::App("/".into()))
        .title("TranslationChip Overlay")
        .inner_size(OVERLAY_WIDTH, OVERLAY_HEIGHT)
        .transparent(true)
        .decorations(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .shadow(false)
        .focused(false)
        .resizable(false)
        .visible(false)
        .build()?;

    window.set_ignore_cursor_events(true)?;
    #[cfg(windows)]
    apply_no_activate_styles(&window)?;

    Ok(window)
}

/// Shows or hides the overlay without activating or focusing it.
///
/// Show through this function rather than [`WebviewWindow::show`], which would
/// activate the overlay.
pub fn set_visible(app: &AppHandle, visible: bool) -> tauri::Result<()> {
    let window = app
        .get_webview_window(OVERLAY_LABEL)
        .ok_or(tauri::Error::WindowNotFound)?;

    if visible {
        show_without_activation(&window)
    } else {
        window.hide()
    }
}

#[cfg(windows)]
fn apply_no_activate_styles(window: &WebviewWindow) -> tauri::Result<()> {
    use windows::Win32::UI::WindowsAndMessaging::{
        GWL_EXSTYLE, GetWindowLongPtrW, SetWindowLongPtrW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    };

    let hwnd = window.hwnd()?;
    // SAFETY: `hwnd` is the live handle owned by this window; the style flags are valid.
    unsafe {
        let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        let style = style | (WS_EX_NOACTIVATE.0 as isize) | (WS_EX_TOOLWINDOW.0 as isize);
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, style);
    }
    Ok(())
}

#[cfg(windows)]
fn show_without_activation(window: &WebviewWindow) -> tauri::Result<()> {
    use windows::Win32::UI::WindowsAndMessaging::{SW_SHOWNOACTIVATE, ShowWindow};

    let hwnd = window.hwnd()?;
    // SAFETY: `hwnd` is the live handle owned by this window.
    unsafe {
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
    }
    Ok(())
}

#[cfg(not(windows))]
fn show_without_activation(window: &WebviewWindow) -> tauri::Result<()> {
    window.show()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn computes_anchor_positions() {
        use OverlayPosition::*;
        let w = (1200, 260);
        assert_eq!(
            compute_overlay_position((0, 0), (1920, 1080), w, BottomCenter, 24),
            (360, 796)
        );
        assert_eq!(
            compute_overlay_position((0, 0), (1920, 1080), w, TopCenter, 24),
            (360, 24)
        );
        assert_eq!(
            compute_overlay_position((0, 0), (1920, 1080), w, BottomLeft, 24),
            (24, 796)
        );
        assert_eq!(
            compute_overlay_position((0, 0), (1920, 1080), w, BottomRight, 24),
            (696, 796)
        );
        assert_eq!(
            compute_overlay_position((1920, 0), (2560, 1440), w, BottomCenter, 24),
            (2600, 1156)
        );
    }

    #[test]
    fn position_serializes_snake_case_and_defaults_to_bottom_center() {
        assert_eq!(OverlayPosition::default(), OverlayPosition::BottomCenter);
        assert_eq!(
            serde_json::to_string(&OverlayPosition::BottomCenter).unwrap(),
            "\"bottom_center\""
        );
        assert_eq!(
            serde_json::from_str::<OverlayPosition>("\"top_right\"").unwrap(),
            OverlayPosition::TopRight
        );
    }
}
