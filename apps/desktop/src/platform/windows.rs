//! Win32 calls. The only module allowed to use `unsafe`.
#![allow(unsafe_code)]

use std::sync::atomic::{AtomicIsize, Ordering};

use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST};
use windows::Win32::UI::Shell::{
    SHQueryUserNotificationState, QUERY_USER_NOTIFICATION_STATE, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetClassNameW, GetForegroundWindow, GetWindowLongPtrW, GetWindowRect, GetWindowThreadProcessId, IsIconic, IsWindow,
    IsWindowVisible, IsZoomed, SetForegroundWindow, SetWindowLongPtrW, SetWindowPos, ShowWindow, GWL_EXSTYLE,
    HWND_TOPMOST, SWP_NOACTIVATE, SW_SHOWNOACTIVATE, WS_EX_APPWINDOW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
};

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

pub fn foreground(monitor: Rect) -> Foreground {
    // Exclusive fullscreen (D3D) and presentation mode, whichever window is in front.
    let mut state = QUERY_USER_NOTIFICATION_STATE::default();
    if unsafe { SHQueryUserNotificationState() }.map(|s| state = s).is_ok()
        && (state == QUNS_RUNNING_D3D_FULL_SCREEN || state == QUNS_PRESENTATION_MODE)
    {
        return Foreground::Fullscreen;
    }
    let fg = unsafe { GetForegroundWindow() };
    if fg.is_invalid() || own_process(fg) {
        return Foreground::Normal;
    }
    LAST_EXTERNAL.store(fg.0 as isize, Ordering::Relaxed);
    unsafe {
        if !IsWindowVisible(fg).as_bool() || IsIconic(fg).as_bool() {
            return Foreground::Normal;
        }
    }
    // The desktop itself covers the screen but is not fullscreen content.
    if matches!(class_name(fg).as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd") {
        return Foreground::Normal;
    }
    let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    let on_island_monitor = unsafe {
        let hmon = MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST);
        GetMonitorInfoW(hmon, &mut info).as_bool() && same_rect(&info.rcMonitor, monitor)
    };
    if !on_island_monitor {
        return Foreground::Normal;
    }
    let mut r = RECT::default();
    if unsafe { GetWindowRect(fg, &mut r) }.is_ok() {
        let m = info.rcMonitor;
        if r.left <= m.left && r.top <= m.top && r.right >= m.right && r.bottom >= m.bottom {
            return Foreground::Fullscreen;
        }
    }
    if unsafe { IsZoomed(fg) }.as_bool() {
        return Foreground::Maximized;
    }
    Foreground::Normal
}
