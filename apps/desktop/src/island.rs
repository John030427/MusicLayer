//! Island presentation rules (PRD F06, F20, §4.1) and geometry. Pure, so it is unit-tested.

use mi_core::config::IslandConfig;
use serde::{Deserialize, Serialize};

/// Collapsed and expanded sizes in DIP (PRD §4.1).
pub const COLLAPSED: (f64, f64) = (240.0, 42.0);
pub const EXPANDED: (f64, f64) = (360.0, 152.0);
/// Thin handle shown over a maximized window's title bar.
pub const HANDLE: (f64, f64) = (120.0, 6.0);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    Hidden,
    Handle,
    Collapsed,
    Expanded,
}

/// What the front end asks for, from hover and clicks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Request {
    /// Not hovered: collapsed, or the handle over a maximized window.
    #[default]
    Rest,
    /// Hovered the handle long enough: show the collapsed island.
    Peek,
    Expanded,
}

/// The foreground window, relative to the island's monitor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Foreground {
    #[default]
    Normal,
    Maximized,
    Fullscreen,
}

#[derive(Debug, Clone, Default)]
pub struct IslandState {
    /// Hidden from the tray or the hotkey; independent of the config's `enabled`.
    pub user_hidden: bool,
    pub request: Request,
    pub pinned: bool,
    pub foreground: Foreground,
    /// Nothing to control and the user chose to hide the island then.
    pub idle_hidden: bool,
}

pub fn mode(cfg: &IslandConfig, s: &IslandState) -> Mode {
    if !cfg.enabled || s.user_hidden {
        return Mode::Hidden;
    }
    if s.foreground == Foreground::Fullscreen && cfg.hide_in_fullscreen {
        return Mode::Hidden;
    }
    if s.idle_hidden && !s.pinned {
        return Mode::Hidden;
    }
    if s.pinned || s.request == Request::Expanded {
        return Mode::Expanded;
    }
    if s.request == Request::Peek {
        return Mode::Collapsed;
    }
    if s.foreground == Foreground::Maximized && cfg.shrink_over_maximized {
        return Mode::Handle;
    }
    Mode::Collapsed
}

/// Physical pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
}

/// Top-centre of the work area. The handle sits flush with the top edge so the pointer can find it
/// by moving to the edge; the island keeps `top_margin` DIP below it. Never leaves the work area.
pub fn frame(mode: Mode, work_area: Rect, scale: f64, top_margin: u32) -> Option<Rect> {
    let (w, h, margin) = match mode {
        Mode::Hidden => return None,
        Mode::Handle => (HANDLE.0, HANDLE.1, 0.0),
        Mode::Collapsed => (COLLAPSED.0, COLLAPSED.1, f64::from(top_margin)),
        Mode::Expanded => (EXPANDED.0, EXPANDED.1, f64::from(top_margin)),
    };
    let scale = if scale.is_finite() && scale > 0.0 { scale } else { 1.0 };
    let w = ((w * scale).round() as u32).min(work_area.w);
    let h = ((h * scale).round() as u32).min(work_area.h);
    let x = work_area.x + ((work_area.w - w) / 2) as i32;
    let max_y = work_area.y + (work_area.h - h) as i32;
    let y = (work_area.y + (margin * scale).round() as i32).min(max_y);
    Some(Rect { x, y, w, h })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state() -> IslandState {
        IslandState::default()
    }

    #[test]
    fn rests_collapsed_and_expands_on_request() {
        let cfg = IslandConfig::default();
        let mut s = state();
        assert_eq!(mode(&cfg, &s), Mode::Collapsed);
        s.request = Request::Expanded;
        assert_eq!(mode(&cfg, &s), Mode::Expanded);
        s.request = Request::Rest;
        s.pinned = true;
        assert_eq!(mode(&cfg, &s), Mode::Expanded, "a pinned island stays expanded");
    }

    #[test]
    fn handle_over_a_maximized_window_and_peek_on_hover() {
        let mut cfg = IslandConfig::default();
        let mut s = state();
        s.foreground = Foreground::Maximized;
        // Default: the island stays fully visible over maximized windows.
        assert_eq!(mode(&cfg, &s), Mode::Collapsed);
        cfg.shrink_over_maximized = true;
        assert_eq!(mode(&cfg, &s), Mode::Handle);
        s.request = Request::Peek;
        assert_eq!(mode(&cfg, &s), Mode::Collapsed);
    }

    #[test]
    fn fullscreen_hides_unless_disabled() {
        let mut cfg = IslandConfig::default();
        let mut s = state();
        s.foreground = Foreground::Fullscreen;
        s.pinned = true;
        assert_eq!(mode(&cfg, &s), Mode::Hidden, "F20 wins over a pin");
        cfg.hide_in_fullscreen = false;
        assert_eq!(mode(&cfg, &s), Mode::Expanded);
    }

    #[test]
    fn user_hidden_disabled_and_idle() {
        let mut cfg = IslandConfig::default();
        let mut s = state();
        s.user_hidden = true;
        assert_eq!(mode(&cfg, &s), Mode::Hidden);
        s.user_hidden = false;
        s.idle_hidden = true;
        assert_eq!(mode(&cfg, &s), Mode::Hidden);
        s.idle_hidden = false;
        cfg.enabled = false;
        assert_eq!(mode(&cfg, &s), Mode::Hidden);
    }

    const FHD: Rect = Rect { x: 0, y: 0, w: 1920, h: 1040 };

    #[test]
    fn top_centre_at_100_percent() {
        assert_eq!(frame(Mode::Collapsed, FHD, 1.0, 6), Some(Rect { x: 840, y: 6, w: 240, h: 42 }));
        assert_eq!(frame(Mode::Expanded, FHD, 1.0, 6), Some(Rect { x: 780, y: 6, w: 360, h: 152 }));
        assert_eq!(frame(Mode::Handle, FHD, 1.0, 6), Some(Rect { x: 900, y: 0, w: 120, h: 6 }));
        assert_eq!(frame(Mode::Hidden, FHD, 1.0, 6), None);
    }

    #[test]
    fn scales_with_dpi_on_a_secondary_monitor() {
        // A 150% monitor to the left of the primary, with its work area starting at y = 0.
        let wa = Rect { x: -2560, y: 0, w: 2560, h: 1380 };
        assert_eq!(frame(Mode::Expanded, wa, 1.5, 6), Some(Rect { x: -1550, y: 9, w: 540, h: 228 }));
    }

    #[test]
    fn stays_inside_a_tiny_work_area() {
        let wa = Rect { x: 100, y: 50, w: 200, h: 100 };
        let r = frame(Mode::Expanded, wa, 1.0, 6).unwrap();
        assert!(r.x >= wa.x && r.y >= wa.y);
        assert!(r.x + r.w as i32 <= wa.x + wa.w as i32 && r.y + r.h as i32 <= wa.y + wa.h as i32);
        assert_eq!(frame(Mode::Collapsed, wa, f64::NAN, 6).unwrap().w, 200);
    }
}
