//! Global hotkeys (PRD F08, §5). Registration results are shown in settings; a binding that fails
//! to register is reported and the previous binding is kept.

use std::collections::HashMap;
use std::str::FromStr;

use mi_core::config::HotkeyConfig;
use serde::Serialize;
use tauri::{AppHandle, Manager, Runtime};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    TogglePlayPause,
    Previous,
    Next,
    ToggleIsland,
}

pub const ACTIONS: [Action; 4] = [Action::TogglePlayPause, Action::Previous, Action::Next, Action::ToggleIsland];

pub fn binding(cfg: &HotkeyConfig, action: Action) -> Option<&str> {
    match action {
        Action::TogglePlayPause => cfg.toggle_play_pause.as_deref(),
        Action::Previous => cfg.previous.as_deref(),
        Action::Next => cfg.next.as_deref(),
        Action::ToggleIsland => cfg.toggle_island.as_deref(),
    }
}

pub fn set_binding(cfg: &mut HotkeyConfig, action: Action, value: Option<String>) {
    let slot = match action {
        Action::TogglePlayPause => &mut cfg.toggle_play_pause,
        Action::Previous => &mut cfg.previous,
        Action::Next => &mut cfg.next,
        Action::ToggleIsland => &mut cfg.toggle_island,
    };
    *slot = value;
}

#[derive(Debug, Clone, Serialize)]
pub struct HotkeyStatus {
    pub action: Action,
    pub accelerator: Option<String>,
    pub registered: bool,
    /// Why it is not registered (`None` when unbound or registered).
    pub error: Option<String>,
}

#[derive(Debug, Default)]
pub struct Hotkeys {
    by_id: HashMap<u32, Action>,
    pub status: Vec<HotkeyStatus>,
}

impl Hotkeys {
    pub fn action(&self, shortcut: &Shortcut) -> Option<Action> {
        self.by_id.get(&shortcut.id()).copied()
    }
}

#[derive(Debug)]
pub struct Parsed {
    pub action: Action,
    /// Trimmed binding; `None` = unbound.
    pub text: Option<String>,
    /// `Ok(None)` = unbound; `Err` = why it cannot be used.
    pub shortcut: Result<Option<Shortcut>, String>,
}

/// Bindings are trimmed; empty means unbound. Invalid or duplicate bindings are errors.
pub fn parse_all(cfg: &HotkeyConfig) -> Vec<Parsed> {
    let mut seen: Vec<u32> = Vec::new();
    ACTIONS
        .iter()
        .map(|&action| {
            let text = binding(cfg, action).map(str::trim).filter(|s| !s.is_empty()).map(str::to_string);
            let parsed = match &text {
                None => Ok(None),
                Some(t) => match Shortcut::from_str(t) {
                    Err(_) => Err("无法识别的组合键".to_string()),
                    Ok(s) if s.mods.is_empty() => Err("至少需要一个修饰键（Ctrl、Alt、Shift 或 Win）".to_string()),
                    Ok(s) if seen.contains(&s.id()) => Err("与另一项快捷键重复".to_string()),
                    Ok(s) => {
                        seen.push(s.id());
                        Ok(Some(s))
                    }
                },
            };
            Parsed { action, text, shortcut: parsed }
        })
        .collect()
}

/// Replace every registration with `cfg`. Returns the table to store in the app state.
pub fn register<R: Runtime>(app: &AppHandle<R>, cfg: &HotkeyConfig) -> Hotkeys {
    let gs = app.global_shortcut();
    let _ = gs.unregister_all();
    let mut table = Hotkeys::default();
    for Parsed { action, text, shortcut } in parse_all(cfg) {
        let (registered, error) = match shortcut {
            Ok(None) => (false, None),
            Err(e) => (false, Some(e)),
            Ok(Some(s)) => match gs.register(s) {
                Ok(()) => {
                    table.by_id.insert(s.id(), action);
                    (true, None)
                }
                Err(e) => (false, Some(format!("系统拒绝注册，可能已被其他程序占用（{e}）"))),
            },
        };
        table.status.push(HotkeyStatus { action, accelerator: text, registered, error });
    }
    table
}

/// For a save from settings: a new binding that cannot be registered is replaced by the old one.
/// Returns the effective config, the table, and the actions that were reverted.
pub fn register_keeping_old<R: Runtime>(
    app: &AppHandle<R>,
    old: &HotkeyConfig,
    new: &HotkeyConfig,
) -> (HotkeyConfig, Hotkeys, Vec<HotkeyStatus>) {
    let table = register(app, new);
    let mut effective = new.clone();
    let mut reverted = Vec::new();
    for st in &table.status {
        let changed = binding(old, st.action) != binding(new, st.action);
        if st.error.is_some() && changed {
            set_binding(&mut effective, st.action, binding(old, st.action).map(str::to_string));
            reverted.push(st.clone());
        }
    }
    if reverted.is_empty() {
        return (effective, table, reverted);
    }
    let table = register(app, &effective);
    (effective, table, reverted)
}

pub fn manage<R: Runtime>(app: &AppHandle<R>, table: Hotkeys) {
    let state = app.state::<crate::AppState>();
    *crate::lock(&state.hotkeys) = table;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_parse() {
        let parsed = parse_all(&HotkeyConfig::default());
        assert!(parsed[..3].iter().all(|p| matches!(p.shortcut, Ok(Some(_)))), "{parsed:?}");
        assert!(matches!(parsed[3].shortcut, Ok(None)), "toggle island is unbound by default");
    }

    #[test]
    fn invalid_duplicate_and_bare_keys_are_errors() {
        let cfg = HotkeyConfig {
            toggle_play_pause: Some("Ctrl+Alt+Shift+Space".into()),
            previous: Some("ctrl+alt+shift+space".into()),
            next: Some("Ctrl+Nope".into()),
            toggle_island: Some("F9".into()),
        };
        let parsed = parse_all(&cfg);
        assert!(matches!(parsed[0].shortcut, Ok(Some(_))));
        assert_eq!(parsed[1].shortcut.as_ref().unwrap_err(), "与另一项快捷键重复");
        assert_eq!(parsed[2].shortcut.as_ref().unwrap_err(), "无法识别的组合键");
        assert!(parsed[3].shortcut.as_ref().unwrap_err().starts_with("至少需要一个修饰键"));
    }

    #[test]
    fn blank_means_unbound() {
        let cfg = HotkeyConfig { next: Some("   ".into()), ..HotkeyConfig::default() };
        let parsed = parse_all(&cfg);
        assert_eq!(parsed[2].text, None);
        assert!(matches!(parsed[2].shortcut, Ok(None)));
    }
}
