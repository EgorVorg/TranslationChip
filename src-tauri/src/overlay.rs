//! Overlay window management and placement.
//!
//! The overlay is shown and hidden with raw Win32 calls (see [`set_visible`]),
//! so avoid calling Tauri window APIs that recompute window flags on it.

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
        // Keeps WS_EX_NOACTIVATE in tao's own style computation as well.
        .focusable(false)
        .resizable(false)
        .visible(false)
        .build()?;

    window.set_ignore_cursor_events(true)?;
    #[cfg(windows)]
    apply_overlay_ex_style(window.hwnd()?);

    Ok(window)
}

/// Shows or hides the overlay without activating or focusing it.
///
/// This deliberately uses raw `ShowWindow` for both directions instead of
/// Tauri's `WebviewWindow::show`/`hide`. Tauri/tao's `show` uses `SW_SHOW`
/// after creation (the `focused(false)` marker is cleared at the end of window
/// creation), which can activate the overlay, and its cached visibility would
/// not match a raw show. Do not call Tauri window APIs that recompute window
/// flags on the overlay; visibility changes must go through this function.
pub fn set_visible(app: &AppHandle, visible: bool) -> tauri::Result<()> {
    let window = app
        .get_webview_window(OVERLAY_LABEL)
        .ok_or(tauri::Error::WindowNotFound)?;

    if visible {
        show_without_activation(&window)
    } else {
        hide_overlay(&window)
    }
}

/// Extended window style the overlay must have.
///
/// tao marks every top-level window as `ON_TASKBAR`, which becomes
/// `WS_EX_APPWINDOW` whenever it recomputes the window styles. That bit forces
/// the window into the taskbar and Alt+Tab, so it has to be cleared even though
/// Tauri's `skip_taskbar` removes the taskbar button. `WS_EX_TOOLWINDOW` keeps
/// the overlay out of the task switcher and `WS_EX_NOACTIVATE` keeps it from
/// taking focus.
#[cfg(windows)]
pub(crate) fn overlay_ex_style(current: u32) -> u32 {
    use windows::Win32::UI::WindowsAndMessaging::{
        WS_EX_APPWINDOW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    };

    (current & !WS_EX_APPWINDOW.0) | WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0
}

#[cfg(windows)]
fn apply_overlay_ex_style(hwnd: windows::Win32::Foundation::HWND) {
    use windows::Win32::UI::WindowsAndMessaging::{
        GWL_EXSTYLE, GetWindowLongPtrW, SetWindowLongPtrW,
    };

    // SAFETY: `hwnd` is a live top-level window handle owned by the overlay.
    unsafe {
        let current = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, overlay_ex_style(current) as isize);
    }
}

#[cfg(windows)]
fn show_without_activation(window: &WebviewWindow) -> tauri::Result<()> {
    use windows::Win32::UI::WindowsAndMessaging::{SW_SHOWNOACTIVATE, ShowWindow};

    let hwnd = window.hwnd()?;
    apply_overlay_ex_style(hwnd);
    // SAFETY: `hwnd` is the live handle owned by this window.
    unsafe {
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
    }
    // Re-assert the styles after showing in case anything touched them.
    apply_overlay_ex_style(hwnd);
    Ok(())
}

#[cfg(windows)]
fn hide_overlay(window: &WebviewWindow) -> tauri::Result<()> {
    use windows::Win32::UI::WindowsAndMessaging::{SW_HIDE, ShowWindow};

    let hwnd = window.hwnd()?;
    // SAFETY: `hwnd` is the live handle owned by this window.
    unsafe {
        let _ = ShowWindow(hwnd, SW_HIDE);
    }
    // Showing bypasses tao, so its cached visibility is normally false and
    // `hide()` is a no-op. If something ever showed the overlay through Tauri,
    // this resets the cache so a later flag update cannot make the hidden
    // overlay reappear. Re-assert the styles in case that reset rewrote them.
    let result = window.hide();
    apply_overlay_ex_style(hwnd);
    result
}

#[cfg(not(windows))]
fn show_without_activation(window: &WebviewWindow) -> tauri::Result<()> {
    window.show()
}

#[cfg(not(windows))]
fn hide_overlay(window: &WebviewWindow) -> tauri::Result<()> {
    window.hide()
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

    #[cfg(windows)]
    #[test]
    fn overlay_ex_style_clears_appwindow_and_sets_tool_and_noactivate() {
        use windows::Win32::UI::WindowsAndMessaging::{
            WS_EX_APPWINDOW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
            WS_EX_TRANSPARENT,
        };

        let current = WS_EX_APPWINDOW.0 | WS_EX_TOPMOST.0 | WS_EX_LAYERED.0 | WS_EX_TRANSPARENT.0;
        let styled = overlay_ex_style(current);

        assert_eq!(styled & WS_EX_APPWINDOW.0, 0);
        assert_eq!(styled & WS_EX_TOOLWINDOW.0, WS_EX_TOOLWINDOW.0);
        assert_eq!(styled & WS_EX_NOACTIVATE.0, WS_EX_NOACTIVATE.0);
        // Unrelated overlay bits (topmost, click-through layers) stay intact.
        assert_eq!(styled & WS_EX_TOPMOST.0, WS_EX_TOPMOST.0);
        assert_eq!(styled & WS_EX_LAYERED.0, WS_EX_LAYERED.0);
        assert_eq!(styled & WS_EX_TRANSPARENT.0, WS_EX_TRANSPARENT.0);
        assert_eq!(overlay_ex_style(styled), styled);
    }
}
