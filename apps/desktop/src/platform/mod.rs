//! OS-specific window behaviour. Windows is the product platform; other platforms get no-op or
//! Tauri-only fallbacks so the app can be built and smoke-tested on Linux CI.

use tauri::{PhysicalPosition, PhysicalSize, WebviewWindow};

use crate::island::{Foreground, Rect};

#[cfg(windows)]
mod windows;

/// Move and resize in one step without activating the window.
pub fn set_frame(window: &WebviewWindow, r: Rect) {
    #[cfg(windows)]
    if let Ok(hwnd) = window.hwnd() {
        windows::set_frame(hwnd, r);
        return;
    }
    let _ = window.set_size(PhysicalSize::new(r.w, r.h));
    let _ = window.set_position(PhysicalPosition::new(r.x, r.y));
}

/// Show without taking focus from the window the user is working in (PRD F06).
pub fn show_without_focus(window: &WebviewWindow) {
    #[cfg(windows)]
    if let Ok(hwnd) = window.hwnd() {
        windows::show_no_activate(hwnd);
        return;
    }
    let _ = window.show();
}

/// Hide with the same API that showed the window. On Windows the island is shown with a raw
/// `ShowWindow`, so Tauri still believes it is hidden and its own `hide()` does nothing (real
/// device U05 and U07: the island stayed on screen in fullscreen and after the tray click).
pub fn hide(window: &WebviewWindow) {
    #[cfg(windows)]
    if let Ok(hwnd) = window.hwnd() {
        windows::hide(hwnd);
        return;
    }
    let _ = window.hide();
}

/// Extra styles for the island: never activated by clicks, no taskbar or Alt+Tab entry.
pub fn make_non_activating(window: &WebviewWindow) {
    #[cfg(windows)]
    if let Ok(hwnd) = window.hwnd() {
        windows::make_non_activating(hwnd);
    }
    #[cfg(not(windows))]
    let _ = window;
}

/// If a click still made the island the foreground window, hand focus back to the window the
/// user was in. Fallback for WebView2 taking focus despite WS_EX_NOACTIVATE (spike U01).
pub fn give_back_focus(window: &WebviewWindow) {
    #[cfg(windows)]
    if let Ok(hwnd) = window.hwnd() {
        windows::give_back_focus(hwnd);
    }
    #[cfg(not(windows))]
    let _ = window;
}

/// What the last foreground check saw, for the diagnostics (no window titles).
#[derive(Debug, Clone, Default, serde::Serialize)]
pub struct ForegroundSample {
    pub result: Foreground,
    /// Window class of the foreground window, e.g. `Chrome_WidgetWin_1`.
    pub class: String,
    pub window: Option<[i32; 4]>,
    pub frame: Option<[i32; 4]>,
    pub monitor: Option<[i32; 4]>,
    pub zoomed: bool,
    pub notification_state: i32,
    pub note: &'static str,
}

/// The foreground window relative to the monitor the island is on (F20 and §4.1).
pub fn foreground(monitor: Rect) -> ForegroundSample {
    #[cfg(windows)]
    {
        windows::foreground(monitor)
    }
    #[cfg(not(windows))]
    {
        let _ = monitor;
        ForegroundSample { note: "not windows", ..Default::default() }
    }
}
