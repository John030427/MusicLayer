//! Island presentation rules (PRD F06, F20, §4.1) and geometry. Pure, so it is unit-tested.

use mi_core::config::{IslandConfig, RestStyle};
use serde::{Deserialize, Serialize};

/// Collapsed and expanded sizes in DIP (PRD §4.1).
pub const COLLAPSED: (f64, f64) = (240.0, 42.0);
pub const EXPANDED: (f64, f64) = (360.0, 152.0);
/// The thin bar flush with the top edge of the screen. The pointer finds it by moving to the edge.
pub const STRIP: (f64, f64) = (160.0, 8.0);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    Hidden,
    Strip,
    Collapsed,
    Expanded,
}

/// The mode plus where it sits: `flush` islands touch the top edge (they grew out of the strip and
/// must stay under the pointer that is still at the edge).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Layout {
    pub mode: Mode,
    pub flush: bool,
}

impl Layout {
    pub const HIDDEN: Layout = Layout { mode: Mode::Hidden, flush: false };
}

/// What hover and clicks ask for (from the window, or from the pointer watch over the strip).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Request {
    /// Not hovered: the configured resting look.
    #[default]
    Rest,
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

/// What the island looks like when nobody hovers it.
pub fn rest_mode(cfg: &IslandConfig, s: &IslandState) -> Mode {
    match cfg.rest {
        RestStyle::Strip => Mode::Strip,
        RestStyle::Island => Mode::Collapsed,
        RestStyle::StripOverMaximized if s.foreground == Foreground::Maximized => Mode::Strip,
        RestStyle::StripOverMaximized => Mode::Collapsed,
    }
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
    rest_mode(cfg, s)
}

pub fn layout(cfg: &IslandConfig, s: &IslandState) -> Layout {
    let mode = mode(cfg, s);
    Layout { mode, flush: mode == Mode::Strip || (rest_mode(cfg, s) == Mode::Strip && mode != Mode::Hidden) }
}

/// Physical pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
}

impl Rect {
    /// Whether a point is inside, with `pad` extra pixels left and right.
    pub fn contains(&self, x: f64, y: f64, pad: f64) -> bool {
        x >= f64::from(self.x) - pad
            && x < f64::from(self.x) + f64::from(self.w) + pad
            && y >= f64::from(self.y)
            && y < f64::from(self.y) + f64::from(self.h)
    }
}

/// Top-centre of the work area: flush with the top edge, or `top_margin` DIP below it. Never
/// leaves the work area.
pub fn frame(layout: Layout, work_area: Rect, scale: f64, top_margin: u32) -> Option<Rect> {
    let (w, h) = match layout.mode {
        Mode::Hidden => return None,
        Mode::Strip => STRIP,
        Mode::Collapsed => COLLAPSED,
        Mode::Expanded => EXPANDED,
    };
    let margin = if layout.flush { 0.0 } else { f64::from(top_margin) };
    let scale = if scale.is_finite() && scale > 0.0 { scale } else { 1.0 };
    let w = ((w * scale).round() as u32).min(work_area.w);
    let h = ((h * scale).round() as u32).min(work_area.h);
    let x = work_area.x + ((work_area.w - w) / 2) as i32;
    let max_y = work_area.y + (work_area.h - h) as i32;
    let y = (work_area.y + (margin * scale).round() as i32).min(max_y);
    Some(Rect { x, y, w, h })
}

/// Pointer over the strip long enough expands it; leaving an expanded island collapses it. Runs
/// in Rust from the cursor position, so it does not depend on the web view seeing mouse events in
/// a non-activated window a few pixels high (real device U06).
#[derive(Debug, Clone, Default)]
pub struct PointerWatch {
    inside_since: Option<u64>,
    outside_since: Option<u64>,
}

impl PointerWatch {
    /// `placed` is where the island is now and the scale it was placed at. Returns the request
    /// to make, if any.
    pub fn step(
        &mut self,
        now_ms: u64,
        cfg: &IslandConfig,
        mode: Mode,
        s: &IslandState,
        placed: Option<(Rect, f64)>,
        cursor: Option<(f64, f64)>,
    ) -> Option<Request> {
        let (Some((frame, scale)), Some((x, y))) = (placed, cursor) else {
            *self = PointerWatch::default();
            return None;
        };
        match mode {
            Mode::Strip => {
                self.outside_since = None;
                // A little extra width: the strip is a small target.
                if !frame.contains(x, y, 24.0 * scale) {
                    self.inside_since = None;
                    return None;
                }
                let since = *self.inside_since.get_or_insert(now_ms);
                if now_ms - since >= u64::from(cfg.strip_hover_ms) {
                    self.inside_since = None;
                    return Some(Request::Expanded);
                }
                None
            }
            Mode::Expanded if !s.pinned && s.request == Request::Expanded => {
                self.inside_since = None;
                if frame.contains(x, y, 0.0) {
                    self.outside_since = None;
                    return None;
                }
                let since = *self.outside_since.get_or_insert(now_ms);
                if now_ms - since >= u64::from(cfg.hover_collapse_ms) {
                    self.outside_since = None;
                    return Some(Request::Rest);
                }
                None
            }
            _ => {
                *self = PointerWatch::default();
                None
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state() -> IslandState {
        IslandState::default()
    }

    fn island_style() -> IslandConfig {
        IslandConfig { rest: RestStyle::Island, ..IslandConfig::default() }
    }

    #[test]
    fn rests_as_a_strip_by_default_and_expands_on_request() {
        let cfg = IslandConfig::default();
        let mut s = state();
        assert_eq!(mode(&cfg, &s), Mode::Strip);
        s.foreground = Foreground::Maximized;
        assert_eq!(mode(&cfg, &s), Mode::Strip, "visible over maximized windows too");
        s.request = Request::Expanded;
        assert_eq!(layout(&cfg, &s), Layout { mode: Mode::Expanded, flush: true });
        s.request = Request::Rest;
        s.pinned = true;
        assert_eq!(mode(&cfg, &s), Mode::Expanded, "a pinned island stays expanded");
    }

    #[test]
    fn island_style_rests_collapsed_below_the_edge() {
        let cfg = island_style();
        let mut s = state();
        assert_eq!(layout(&cfg, &s), Layout { mode: Mode::Collapsed, flush: false });
        s.foreground = Foreground::Maximized;
        assert_eq!(mode(&cfg, &s), Mode::Collapsed);
        s.request = Request::Expanded;
        assert_eq!(layout(&cfg, &s), Layout { mode: Mode::Expanded, flush: false });
    }

    #[test]
    fn strip_only_over_maximized_windows_when_chosen() {
        let cfg = IslandConfig { rest: RestStyle::StripOverMaximized, ..IslandConfig::default() };
        let mut s = state();
        assert_eq!(mode(&cfg, &s), Mode::Collapsed);
        s.foreground = Foreground::Maximized;
        assert_eq!(mode(&cfg, &s), Mode::Strip);
    }

    #[test]
    fn fullscreen_hides_unless_disabled() {
        let mut cfg = IslandConfig::default();
        let mut s = state();
        s.foreground = Foreground::Fullscreen;
        s.pinned = true;
        assert_eq!(mode(&cfg, &s), Mode::Hidden, "F20 wins over a pin");
        assert_eq!(layout(&cfg, &s), Layout::HIDDEN);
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
    const fn at(mode: Mode, flush: bool) -> Layout {
        Layout { mode, flush }
    }

    #[test]
    fn top_centre_at_100_percent() {
        assert_eq!(frame(at(Mode::Collapsed, false), FHD, 1.0, 6), Some(Rect { x: 840, y: 6, w: 240, h: 42 }));
        assert_eq!(frame(at(Mode::Expanded, false), FHD, 1.0, 6), Some(Rect { x: 780, y: 6, w: 360, h: 152 }));
        assert_eq!(frame(at(Mode::Strip, true), FHD, 1.0, 6), Some(Rect { x: 880, y: 0, w: 160, h: 8 }));
        // Grown out of the strip: still flush, so the pointer at the edge stays inside.
        assert_eq!(frame(at(Mode::Expanded, true), FHD, 1.0, 6), Some(Rect { x: 780, y: 0, w: 360, h: 152 }));
        assert_eq!(frame(Layout::HIDDEN, FHD, 1.0, 6), None);
    }

    #[test]
    fn scales_with_dpi_on_a_secondary_monitor() {
        // A 150% monitor to the left of the primary, with its work area starting at y = 0.
        let wa = Rect { x: -2560, y: 0, w: 2560, h: 1380 };
        assert_eq!(frame(at(Mode::Expanded, false), wa, 1.5, 6), Some(Rect { x: -1550, y: 9, w: 540, h: 228 }));
        assert_eq!(frame(at(Mode::Strip, true), wa, 1.5, 6), Some(Rect { x: -1400, y: 0, w: 240, h: 12 }));
    }

    #[test]
    fn stays_inside_a_tiny_work_area() {
        let wa = Rect { x: 100, y: 50, w: 200, h: 100 };
        let r = frame(at(Mode::Expanded, false), wa, 1.0, 6).unwrap();
        assert!(r.x >= wa.x && r.y >= wa.y);
        assert!(r.x + r.w as i32 <= wa.x + wa.w as i32 && r.y + r.h as i32 <= wa.y + wa.h as i32);
        assert_eq!(frame(at(Mode::Collapsed, false), wa, f64::NAN, 6).unwrap().w, 200);
    }

    #[test]
    fn pointer_on_the_strip_expands_after_the_delay_and_leaving_collapses() {
        let cfg = IslandConfig::default(); // 300 ms in, 450 ms out
        let strip = frame(at(Mode::Strip, true), FHD, 1.0, 6).map(|r| (r, 1.0));
        let expanded = frame(at(Mode::Expanded, true), FHD, 1.0, 6).map(|r| (r, 1.0));
        let mut s = state();
        let mut w = PointerWatch::default();
        let edge = Some((960.0, 0.0));
        assert_eq!(w.step(0, &cfg, Mode::Strip, &s, strip, edge), None);
        assert_eq!(w.step(200, &cfg, Mode::Strip, &s, strip, edge), None);
        assert_eq!(w.step(300, &cfg, Mode::Strip, &s, strip, edge), Some(Request::Expanded));
        // Just beside the strip still counts; elsewhere on the top edge does not.
        let mut w2 = PointerWatch::default();
        assert_eq!(w2.step(0, &cfg, Mode::Strip, &s, strip, Some((870.0, 2.0))), None);
        assert_eq!(w2.step(400, &cfg, Mode::Strip, &s, strip, Some((870.0, 2.0))), Some(Request::Expanded));
        assert_eq!(w2.step(0, &cfg, Mode::Strip, &s, strip, Some((100.0, 0.0))), None);
        assert_eq!(w2.step(900, &cfg, Mode::Strip, &s, strip, Some((100.0, 0.0))), None);

        s.request = Request::Expanded;
        assert_eq!(w.step(400, &cfg, Mode::Expanded, &s, expanded, Some((960.0, 100.0))), None);
        assert_eq!(w.step(500, &cfg, Mode::Expanded, &s, expanded, Some((960.0, 600.0))), None);
        assert_eq!(w.step(949, &cfg, Mode::Expanded, &s, expanded, Some((960.0, 600.0))), None);
        assert_eq!(w.step(950, &cfg, Mode::Expanded, &s, expanded, Some((960.0, 600.0))), Some(Request::Rest));

        // A pinned island stays open.
        s.pinned = true;
        let mut w3 = PointerWatch::default();
        assert_eq!(w3.step(0, &cfg, Mode::Expanded, &s, expanded, Some((960.0, 600.0))), None);
        assert_eq!(w3.step(5_000, &cfg, Mode::Expanded, &s, expanded, Some((960.0, 600.0))), None);
    }
}
