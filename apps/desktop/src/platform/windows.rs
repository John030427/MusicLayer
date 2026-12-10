//! Win32 calls. The only module allowed to use `unsafe`.
#![allow(unsafe_code)]

use std::sync::atomic::{AtomicIsize, Ordering};

use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_EXTENDED_FRAME_BOUNDS};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST};
use windows::Win32::UI::Shell::{
    SHQueryUserNotificationState, QUERY_USER_NOTIFICATION_STATE, QUNS_BUSY, QUNS_PRESENTATION_MODE,
    QUNS_RUNNING_D3D_FULL_SCREEN,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetClassNameW, GetForegroundWindow, GetWindowLongPtrW, GetWindowRect, GetWindowThreadProcessId, IsIconic, IsWindow,
    IsWindowVisible, IsZoomed, SetForegroundWindow, SetWindowLongPtrW, SetWindowPos, ShowWindow, GWL_EXSTYLE,
    HWND_TOPMOST, SWP_NOACTIVATE, SW_HIDE, SW_SHOWNOACTIVATE, WS_EX_APPWINDOW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
};

use super::ForegroundSample;
use crate::island::{Foreground, Rect};

/// The last foreground window that belonged to another process.
static LAST_EXTERNAL: AtomicIsize = AtomicIsize::new(0);

pub fn set_frame(hwnd: HWND, r: Rect) {
    unsafe {
        let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), r.x, r.y, r.w as i32, r.h as i32, SWP_NOACTIVATE);
    }
}

pub fn show_no_activate(hwnd: HWND) {
    unsafe {
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
    }
}

pub fn hide(hwnd: HWND) {
    unsafe {
        let _ = ShowWindow(hwnd, SW_HIDE);
    }
}

pub fn make_non_activating(hwnd: HWND) {
    unsafe {
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        let ex = (ex | (WS_EX_NOACTIVATE.0 | WS_EX_TOOLWINDOW.0) as isize) & !(WS_EX_APPWINDOW.0 as isize);
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex);
    }
}

pub fn give_back_focus(island: HWND) {
    unsafe {
        if GetForegroundWindow() != island {
            return;
        }
        let prev = HWND(LAST_EXTERNAL.load(Ordering::Relaxed) as *mut _);
        if !prev.is_invalid() && IsWindow(Some(prev)).as_bool() {
            let _ = SetForegroundWindow(prev);
        }
    }
}

fn own_process(hwnd: HWND) -> bool {
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    pid == std::process::id()
}

fn class_name(hwnd: HWND) -> String {
    let mut buf = [0u16; 64];
    let n = unsafe { GetClassNameW(hwnd, &mut buf) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

fn same_rect(a: &RECT, m: Rect) -> bool {
    a.left == m.x && a.top == m.y && a.right == m.x + m.w as i32 && a.bottom == m.y + m.h as i32
}

/// Covers the whole monitor, allowing a pixel of rounding at each edge.
fn covers(r: &RECT, m: &RECT) -> bool {
    r.left <= m.left + 1 && r.top <= m.top + 1 && r.right >= m.right - 1 && r.bottom >= m.bottom - 1
}

fn arr(r: &RECT) -> [i32; 4] {
    [r.left, r.top, r.right, r.bottom]
}

pub fn foreground(monitor: Rect) -> ForegroundSample {
    let mut sample = ForegroundSample::default();
    let state = unsafe { SHQueryUserNotificationState() }.unwrap_or(QUERY_USER_NOTIFICATION_STATE(0));
    sample.notification_state = state.0;
    // Exclusive fullscreen (D3D) and presentation mode, whichever window is in front.
    if state == QUNS_RUNNING_D3D_FULL_SCREEN || state == QUNS_PRESENTATION_MODE {
        sample.result = Foreground::Fullscreen;
        sample.note = "notification state";
        return sample;
    }
    let fg = unsafe { GetForegroundWindow() };
    if fg.is_invalid() {
        sample.note = "no foreground window";
        return sample;
    }
    if own_process(fg) {
        sample.note = "own window";
        return sample;
    }
    LAST_EXTERNAL.store(fg.0 as isize, Ordering::Relaxed);
    sample.class = class_name(fg);
    unsafe {
        if !IsWindowVisible(fg).as_bool() || IsIconic(fg).as_bool() {
            sample.note = "invisible or minimized";
            return sample;
        }
    }
    // The desktop itself covers the screen but is not fullscreen content.
    if matches!(sample.class.as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd") {
        sample.note = "desktop";
        return sample;
    }
    let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    let on_island_monitor = unsafe {
        let hmon = MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST);
        GetMonitorInfoW(hmon, &mut info).as_bool()
    };
    sample.monitor = on_island_monitor.then(|| arr(&info.rcMonitor));
    if !on_island_monitor || !same_rect(&info.rcMonitor, monitor) {
        sample.note = "other monitor";
        return sample;
    }
    let m = info.rcMonitor;
    let mut r = RECT::default();
    let window_covers = unsafe { GetWindowRect(fg, &mut r) }.is_ok() && {
        sample.window = Some(arr(&r));
        covers(&r, &m)
    };
    // The visible frame, without the invisible resize borders that GetWindowRect includes.
    let mut f = RECT::default();
    let frame_covers = unsafe {
        DwmGetWindowAttribute(
            fg,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            (&mut f as *mut RECT).cast(),
            std::mem::size_of::<RECT>() as u32,
        )
    }
    .is_ok()
        && {
            sample.frame = Some(arr(&f));
            covers(&f, &m)
        };
    sample.zoomed = unsafe { IsZoomed(fg) }.as_bool();
    if window_covers || frame_covers {
        sample.result = Foreground::Fullscreen;
        sample.note = "covers monitor";
    } else if state == QUNS_BUSY {
        // Windows itself considers a fullscreen app to be in front.
        sample.result = Foreground::Fullscreen;
        sample.note = "busy";
    } else if sample.zoomed {
        sample.result = Foreground::Maximized;
        sample.note = "maximized";
    } else {
        sample.note = "normal";
    }
    sample
}
