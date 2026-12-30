//! Overlay window management and placement.
//!
//! The overlay is shown and hidden with raw Win32 calls (see [`set_visible`]),
//! so avoid calling Tauri window APIs that recompute window flags on it.

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, Monitor, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

/// Label of the overlay webview window.
pub const OVERLAY_LABEL: &str = "overlay";
/// Overlay window width in logical pixels.
pub const OVERLAY_WIDTH: f64 = 1200.0;
/// Initial overlay window height in logical pixels.
///
/// The window is immediately resized by [`apply_overlay_size`] from the saved
/// typography settings (`font_size` and `max_lines`).
pub const OVERLAY_HEIGHT: f64 = 260.0;
/// Margin between the overlay and its monitor's edges, in logical pixels.
pub const OVERLAY_MARGIN: f64 = 24.0;

/// Vertical padding of `.overlay-root` (20 top + 28 bottom), logical pixels.
const OVERLAY_ROOT_PADDING: f64 = 48.0;
/// Vertical padding of `.overlay-backdrop` (10 top + 10 bottom), logical pixels.
const OVERLAY_BACKDROP_PADDING: f64 = 20.0;
/// Gap between the final-line stack and the preliminary line, logical pixels.
const OVERLAY_PRELIMINARY_GAP: f64 = 4.0;
/// Gap between consecutive final lines, logical pixels.
const OVERLAY_LINE_GAP: f64 = 2.0;
/// Line-height multiplier of both subtitle styles.
const OVERLAY_LINE_HEIGHT: f64 = 1.25;
/// Extra vertical slack for subpixel font metrics, logical pixels.
const OVERLAY_HEIGHT_SLACK: f64 = 8.0;
/// Smallest usable overlay height, logical pixels.
const OVERLAY_MIN_HEIGHT: f64 = 120.0;

/// A display monitor offered by the `list_monitors` command.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MonitorInfo {
    /// Human-readable monitor name, used as the value of `Settings::monitor`.
    pub name: String,
    /// Width in physical pixels.
    pub width: u32,
    /// Height in physical pixels.
    pub height: u32,
    /// Whether this is the system's primary monitor.
    pub is_primary: bool,
}

/// Display data of a monitor, decoupled from Tauri so placement and
/// enumeration logic can be unit-tested without a running app.
#[derive(Clone, Debug, PartialEq)]
struct MonitorDescriptor {
    name: Option<String>,
    position: (i32, i32),
    size: (u32, u32),
    scale_factor: f64,
}

impl MonitorDescriptor {
    fn from_monitor(monitor: &Monitor) -> Self {
        let position = monitor.position();
        let size = monitor.size();
        Self {
            name: monitor.name().cloned(),
            position: (position.x, position.y),
            size: (size.width, size.height),
            scale_factor: monitor.scale_factor(),
        }
    }

    /// Identity used to match `primary_monitor()` against `available_monitors()`.
    ///
    /// Scale factor is ignored: it is a per-call float and is not part of a
    /// monitor's identity, while name, origin and size are.
    fn same_monitor(&self, other: &Self) -> bool {
        self.name == other.name && self.position == other.position && self.size == other.size
    }
}

/// Picks the monitor for the overlay.
///
/// Preference order: the monitor whose name equals `requested` (when it is
/// available), the primary monitor, then the first available monitor.
fn select_monitor(
    monitors: &[MonitorDescriptor],
    primary: Option<&MonitorDescriptor>,
    requested: Option<&str>,
) -> Option<MonitorDescriptor> {
    if let Some(found) = requested.and_then(|name| {
        monitors
            .iter()
            .find(|monitor| monitor.name.as_deref() == Some(name))
    }) {
        return Some(found.clone());
    }
    if let Some(primary) = primary {
        return Some(
            monitors
                .iter()
                .find(|monitor| monitor.same_monitor(primary))
                .cloned()
                .unwrap_or_else(|| primary.clone()),
        );
    }
    monitors.first().cloned()
}

/// Describes `monitors` and marks the one matching `primary`.
fn monitor_infos(
    monitors: &[MonitorDescriptor],
    primary: Option<&MonitorDescriptor>,
) -> Vec<MonitorInfo> {
    monitors
        .iter()
        .map(|monitor| MonitorInfo {
            name: monitor.name.clone().unwrap_or_default(),
            width: monitor.size.0,
            height: monitor.size.1,
            is_primary: primary.is_some_and(|primary| monitor.same_monitor(primary)),
        })
        .collect()
}

/// Describes the app's monitors for the settings screen.
pub fn describe_monitors(monitors: &[Monitor], primary: Option<&Monitor>) -> Vec<MonitorInfo> {
    let descriptors: Vec<MonitorDescriptor> = monitors
        .iter()
        .map(MonitorDescriptor::from_monitor)
        .collect();
    let primary = primary.map(MonitorDescriptor::from_monitor);
    monitor_infos(&descriptors, primary.as_ref())
}

/// Height in logical pixels needed to show `max_lines` finalized lines, one
/// preliminary line and the padding of the overlay layout.
///
/// This mirrors the CSS in `Overlay.svelte`: root padding, backdrop padding,
/// the final-line stack gap, the gap before the preliminary line, line-height
/// 1.25, and a little slack for subpixel font metrics. It reserves space for
/// the preliminary line even while it is empty, so a new partial line never
/// needs a resize mid-speech.
fn desired_overlay_height(font_size: u32, max_lines: usize) -> f64 {
    let line = font_size as f64 * OVERLAY_LINE_HEIGHT;
    let lines = max_lines as f64;
    let finals = if max_lines > 0 {
        lines * line + (lines - 1.0) * OVERLAY_LINE_GAP
    } else {
        0.0
    };
    let preliminary = line
        + if max_lines > 0 {
            OVERLAY_PRELIMINARY_GAP
        } else {
            0.0
        };
    OVERLAY_ROOT_PADDING + OVERLAY_BACKDROP_PADDING + finals + preliminary + OVERLAY_HEIGHT_SLACK
}

/// Picks the overlay height for the configured typography, capped by
/// `max_height` (the usable height of the target monitor) and floored at
/// [`OVERLAY_MIN_HEIGHT`].
fn overlay_height(font_size: u32, max_lines: usize, max_height: f64) -> f64 {
    let desired = desired_overlay_height(font_size, max_lines).max(OVERLAY_MIN_HEIGHT);
    let max_height = max_height.max(OVERLAY_MIN_HEIGHT);
    desired.clamp(OVERLAY_MIN_HEIGHT, max_height)
}

/// Resolves the monitor the overlay should live on for a requested name, with
/// the primary monitor and then the first monitor as fallbacks.
fn overlay_target_monitor(
    app: &AppHandle,
    monitor: Option<&str>,
) -> tauri::Result<Option<MonitorDescriptor>> {
    let available = app.available_monitors()?;
    let primary = app.primary_monitor()?;
    let descriptors: Vec<MonitorDescriptor> = available
        .iter()
        .map(MonitorDescriptor::from_monitor)
        .collect();
    let primary_descriptor = primary.as_ref().map(MonitorDescriptor::from_monitor);
    Ok(select_monitor(
        &descriptors,
        primary_descriptor.as_ref(),
        monitor,
    ))
}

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

/// Resizes the overlay window so the configured typography fits.
///
/// The height is computed by [`overlay_height`] from `font_size`, `max_lines`
/// and the layout padding, capped to the usable height of the selected
/// monitor. The width stays [`OVERLAY_WIDTH`] logical pixels. Call
/// [`apply_overlay_position`] afterwards: the anchor depends on the new
/// height. When the overlay does not exist this is a no-op.
pub fn apply_overlay_size(
    app: &AppHandle,
    font_size: u32,
    max_lines: usize,
    monitor: Option<&str>,
) -> tauri::Result<()> {
    let Some(window) = app.get_webview_window(OVERLAY_LABEL) else {
        return Ok(());
    };
    let Some(target) = overlay_target_monitor(app, monitor)? else {
        return Ok(());
    };
    let monitor_height = target.size.1 as f64 / target.scale_factor;
    let max_height = monitor_height - 2.0 * OVERLAY_MARGIN;
    let height = overlay_height(font_size, max_lines, max_height);
    window.set_size(tauri::Size::Logical(tauri::LogicalSize::new(
        OVERLAY_WIDTH,
        height,
    )))
}

/// Positions the overlay on the requested monitor (by name) according to
/// `position`, falling back to the primary monitor when it is absent.
///
/// When the overlay does not exist this is a no-op.
pub fn apply_overlay_position(
    app: &AppHandle,
    position: OverlayPosition,
    monitor: Option<&str>,
) -> tauri::Result<()> {
    let Some(window) = app.get_webview_window(OVERLAY_LABEL) else {
        return Ok(());
    };
    let Some(target) = overlay_target_monitor(app, monitor)? else {
        return Ok(());
    };
    let margin = (OVERLAY_MARGIN * target.scale_factor).round() as i32;
    let window_size = window.outer_size()?;
    let (x, y) = compute_overlay_position(
        target.position,
        target.size,
        (window_size.width, window_size.height),
        position,
        margin,
    );
    window.set_position(tauri::PhysicalPosition::new(x, y))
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

/// Reports whether the overlay is currently visible.
///
/// On Windows this asks Win32 instead of trusting tao's cached visibility,
/// because [`set_visible`] shows and hides the window with raw `ShowWindow`
/// calls that tao does not observe.
pub fn is_visible(app: &AppHandle) -> bool {
    let Some(window) = app.get_webview_window(OVERLAY_LABEL) else {
        return false;
    };
    #[cfg(windows)]
    {
        use windows::Win32::UI::WindowsAndMessaging::IsWindowVisible;

        match window.hwnd() {
            // SAFETY: `hwnd` is the live handle owned by this window.
            Ok(hwnd) => unsafe { IsWindowVisible(hwnd).as_bool() },
            Err(_) => false,
        }
    }
    #[cfg(not(windows))]
    {
        window.is_visible().unwrap_or(false)
    }
}

/// Toggles the overlay between shown and hidden and returns the new state.
///
/// Used by both the tray menu and the global hotkey.
pub fn toggle_visible(app: &AppHandle) -> tauri::Result<bool> {
    let visible = !is_visible(app);
    set_visible(app, visible)?;
    Ok(visible)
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

    fn desc(name: Option<&str>, x: i32, y: i32, width: u32, height: u32) -> MonitorDescriptor {
        MonitorDescriptor {
            name: name.map(str::to_owned),
            position: (x, y),
            size: (width, height),
            scale_factor: 1.0,
        }
    }

    #[test]
    fn monitor_infos_reports_name_size_and_primary_flag() {
        let monitors = [
            desc(Some("DISPLAY1"), 0, 0, 1920, 1080),
            desc(Some("DISPLAY2"), 1920, 0, 2560, 1440),
        ];
        let primary = desc(Some("DISPLAY2"), 1920, 0, 2560, 1440);

        let infos = monitor_infos(&monitors, Some(&primary));
        assert_eq!(
            infos,
            vec![
                MonitorInfo {
                    name: "DISPLAY1".into(),
                    width: 1920,
                    height: 1080,
                    is_primary: false,
                },
                MonitorInfo {
                    name: "DISPLAY2".into(),
                    width: 2560,
                    height: 1440,
                    is_primary: true,
                },
            ]
        );

        let json = serde_json::to_value(&infos[1]).unwrap();
        assert_eq!(json["name"], "DISPLAY2");
        assert_eq!(json["width"], 2560);
        assert_eq!(json["height"], 1440);
        assert_eq!(json["is_primary"], true);
    }

    #[test]
    fn monitor_infos_matches_primary_ignoring_scale_factor() {
        let monitors = [desc(Some("DISPLAY1"), 0, 0, 1920, 1080)];
        let mut primary = monitors[0].clone();
        primary.scale_factor = 1.25;

        let infos = monitor_infos(&monitors, Some(&primary));
        assert!(infos[0].is_primary);

        // A monitor with a different name/position/size is not the primary.
        let other = desc(Some("DISPLAY2"), 0, 0, 1920, 1080);
        let infos = monitor_infos(&monitors, Some(&other));
        assert!(!infos[0].is_primary);
    }

    #[test]
    fn select_monitor_uses_requested_name_then_primary_then_first() {
        let monitors = [
            desc(Some("DISPLAY1"), 0, 0, 1920, 1080),
            desc(Some("DISPLAY2"), 1920, 0, 2560, 1440),
        ];
        let primary = monitors[0].clone();

        // An explicit, available monitor wins.
        assert_eq!(
            select_monitor(&monitors, Some(&primary), Some("DISPLAY2")),
            Some(monitors[1].clone())
        );
        // No selection means the primary monitor.
        assert_eq!(
            select_monitor(&monitors, Some(&primary), None),
            Some(primary.clone())
        );
        // A monitor that disappeared falls back to the primary.
        assert_eq!(
            select_monitor(&monitors, Some(&primary), Some("DISPLAY9")),
            Some(primary.clone())
        );
        // Without a primary, the first available monitor is used.
        assert_eq!(
            select_monitor(&monitors, None, None),
            Some(monitors[0].clone())
        );
        // The primary is still used when enumeration does not list it.
        assert_eq!(
            select_monitor(&[], Some(&primary), None),
            Some(primary.clone())
        );
        assert_eq!(select_monitor(&[], None, None), None);
    }

    #[test]
    fn overlay_height_covers_font_and_line_boundaries() {
        // Generous cap: only the typography limits the height here.
        assert_eq!(overlay_height(16, 1, 10_000.0), 120.0);
        assert_eq!(overlay_height(16, 5, 10_000.0), 208.0);
        assert_eq!(overlay_height(48, 1, 10_000.0), 200.0);
        assert_eq!(overlay_height(48, 5, 10_000.0), 448.0);
        // Defaults (28 px, 3 final lines plus a preliminary line).
        assert_eq!(overlay_height(28, 3, 10_000.0), 224.0);
    }

    #[test]
    fn overlay_height_caps_at_available_monitor_height() {
        // A tall content configuration cannot exceed the monitor's usable height.
        assert_eq!(overlay_height(48, 5, 300.0), 300.0);
        // Content that already fits is not stretched to the cap.
        assert_eq!(overlay_height(16, 1, 300.0), 120.0);
        // Extreme small caps still leave a minimum usable window.
        assert_eq!(overlay_height(48, 5, 50.0), 120.0);
    }
}
