//! MusicIsland desktop app (PRD v0.1.0): island at the top of the screen, tray, global hotkeys.
//! The WNP adapter and the engine come from mi-wnp / mi-core; this crate is only the shell.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod hotkeys;
mod island;
mod platform;
mod view;

use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use mi_core::config::{self, AppConfig, IdleBehavior, LoadOutcome};
use mi_core::engine::{CommandTarget, Engine};
use mi_core::model::{CommandKind, SourceKey};
use mi_core::runtime::{self, EngineHandle};
use mi_wnp::{AdapterConfig, StartError, WnpHandle};
use serde::Serialize;
use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, RunEvent, WebviewUrl, WebviewWindowBuilder, Wry};
use tauri_plugin_autostart::ManagerExt as _;
use tauri_plugin_global_shortcut::ShortcutState;

use hotkeys::{Action, HotkeyStatus, Hotkeys};
use island::{IslandState, Layout, Mode, PointerWatch, Rect, Request};
use view::{CommandView, View};

const ISLAND: &str = "island";
const SETTINGS: &str = "settings";

/// A poisoned lock only means another thread panicked mid-update; the data is still usable.
pub fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

#[derive(Clone)]
pub struct Core {
    engine: EngineHandle,
    wnp: WnpHandle,
}

pub struct AppState {
    config_path: PathBuf,
    /// False when the file was written by a newer version: never overwrite it.
    can_save: bool,
    config_note: Option<String>,
    config: Mutex<AppConfig>,
    core: Mutex<Option<Core>>,
    view: Mutex<View>,
    island: Mutex<IslandState>,
    mode: Mutex<Layout>,
    /// Where the island is now (physical pixels) and the scale of its monitor.
    frame: Mutex<Option<(Rect, f64)>>,
    /// Physical rect of the monitor the island is on (for fullscreen detection).
    monitor: Mutex<Option<Rect>>,
    hotkeys: Mutex<Hotkeys>,
    tray_island_item: Mutex<Option<CheckMenuItem<Wry>>>,
    /// Last foreground check (Windows), for the diagnostics.
    foreground: Mutex<platform::ForegroundSample>,
    /// Finished commands, newest last, for the diagnostics (no track metadata).
    commands: Mutex<std::collections::VecDeque<serde_json::Value>>,
}

impl AppState {
    fn core(&self) -> Option<Core> {
        lock(&self.core).clone()
    }

    fn save_config(&self, cfg: &AppConfig) -> Result<(), String> {
        if !self.can_save {
            return Err("配置文件由更新版本写入，本版本不会覆盖它".into());
        }
        config::save(&self.config_path, cfg).map_err(|e| e.to_string())
    }

    fn cover_png(&self, hash: &str) -> Option<Arc<Vec<u8>>> {
        let core = self.core()?;
        let snap = core.engine.snapshots().borrow().clone();
        let png = [snap.current.as_ref(), snap.last_known.as_ref()]
            .into_iter()
            .flatten()
            .filter_map(|s| s.media.cover.as_ref())
            .find(|c| format!("{:016x}", c.hash) == hash)
            .map(|c| c.png.clone());
        png
    }
}

fn log(msg: impl AsRef<str>) {
    // No track metadata here: these lines may be copied into bug reports.
    eprintln!("[music-island] {}", msg.as_ref());
}

// ---------------------------------------------------------------------------------------------
// Adapter + engine

async fn start_core(cfg: &AppConfig) -> Result<Core, String> {
    let (ev_tx, ev_rx) = tokio::sync::mpsc::channel(1024);
    let adapter = AdapterConfig::new(cfg.adapter.port, cfg.adapter.extra_allowed_origins.clone());
    let wnp = mi_wnp::start(adapter, ev_tx).await.map_err(|e| match e {
        StartError::PortInUse(_) => "port_in_use".to_string(),
        StartError::Io(_) => "listen_failed".to_string(),
    })?;
    let engine = Engine::new(cfg.source.rule.clone(), cfg.source.policy());
    let (engine, _task) = runtime::spawn(engine, ev_rx, Arc::new(wnp.clone()));
    Ok(Core { engine, wnp })
}

/// Start the adapter, or show why it cannot start (PRD F01 state ①).
fn launch_core(app: &AppHandle) -> Result<(), String> {
    let state = app.state::<AppState>();
    let cfg = lock(&state.config).clone();
    match tauri::async_runtime::block_on(start_core(&cfg)) {
        Ok(core) => {
            log(format!("adapter listening on {}", core.wnp.local_addr()));
            *lock(&state.core) = Some(core.clone());
            spawn_view_pump(app.clone(), core.clone(), cfg.adapter.port);
            spawn_rule_persistence(app.clone(), core);
            Ok(())
        }
        Err(reason) => {
            log(format!("adapter did not start: {reason}"));
            publish_view(app, View::start_failed(cfg.adapter.port, &reason));
            Err(reason)
        }
    }
}

fn spawn_view_pump(app: AppHandle, core: Core, port: u16) {
    tauri::async_runtime::spawn(async move {
        let mut rx = core.engine.snapshots();
        let mut last_status = None;
        let mut last_command = None;
        loop {
            let snapshot = rx.borrow_and_update().clone();
            let view = View::from_snapshot(&snapshot, port);
            if last_status != Some((view.status, view.connection)) {
                log(format!("status {:?}, connection {:?}, clients {}", view.status, view.connection, view.clients));
                last_status = Some((view.status, view.connection));
            }
            if let Some(record) = snapshot.last_command.as_ref().filter(|r| r.status.is_final()) {
                let key = (record.request_id, record.status);
                if last_command.as_ref() != Some(&key) {
                    last_command = Some(key);
                    record_command(&app, record);
                }
            }
            publish_view(&app, view);
            if rx.changed().await.is_err() {
                break;
            }
        }
    });
}

fn record_command(app: &AppHandle, r: &mi_core::command::CommandRecord) {
    let since = |t: Option<u64>| t.map(|t| t.saturating_sub(r.requested_at));
    let entry = serde_json::json!({
        "id": r.request_id.0,
        "kind": r.kind,
        "status": r.status,
        "accepted_ms": since(r.accepted_at),
        "finished_ms": since(r.finished_at),
        "late_confirmed_ms": since(r.late_confirmed_at),
    });
    log(format!("command {entry}"));
    let state = app.state::<AppState>();
    let mut commands = lock(&state.commands);
    commands.push_back(entry);
    while commands.len() > 20 {
        commands.pop_front();
    }
}

/// A manual source choice becomes the rule for next time (PRD F02).
fn spawn_rule_persistence(app: AppHandle, core: Core) {
    tauri::async_runtime::spawn(async move {
        let mut rules = core.engine.rules();
        while rules.changed().await.is_ok() {
            let rule = rules.borrow_and_update().clone();
            let state = app.state::<AppState>();
            let cfg = {
                let mut cfg = lock(&state.config);
                if cfg.source.rule == rule {
                    continue;
                }
                cfg.source.rule = rule;
                cfg.clone()
            };
            if let Err(e) = state.save_config(&cfg) {
                log(format!("could not save the source rule: {e}"));
            }
        }
    });
}

fn publish_view(app: &AppHandle, view: View) {
    let state = app.state::<AppState>();
    {
        let mut current = lock(&state.view);
        if *current == view {
            return;
        }
        *current = view.clone();
    }
    let idle_hidden = view.is_idle() && lock(&state.config).island.when_idle == IdleBehavior::Hide;
    let changed = {
        let mut s = lock(&state.island);
        let changed = s.idle_hidden != idle_hidden;
        s.idle_hidden = idle_hidden;
        changed
    };
    let _ = app.emit("view", &view);
    if changed {
        apply_island(app);
    }
}

// ---------------------------------------------------------------------------------------------
// Island window

fn island_monitor(app: &AppHandle) -> Option<tauri::Monitor> {
    let win = app.get_webview_window(ISLAND)?;
    let wanted = lock(&app.state::<AppState>().config).island.monitor.clone();
    let monitors = win.available_monitors().unwrap_or_default();
    if let Some(name) = wanted {
        if let Some(m) = monitors.iter().find(|m| m.name().is_some_and(|n| *n == name)) {
            return Some(m.clone());
        }
    }
    win.primary_monitor().ok().flatten().or_else(|| monitors.into_iter().next())
}

/// Recompute the island's mode and frame and apply them (on the main thread).
fn apply_island(app: &AppHandle) {
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        let app = &handle;
        let state = app.state::<AppState>();
        let Some(win) = app.get_webview_window(ISLAND) else { return };
        let cfg = lock(&state.config).island.clone();
        let layout = island::layout(&cfg, &lock(&state.island));
        let monitor = island_monitor(app);
        *lock(&state.monitor) = monitor.as_ref().map(|m| Rect {
            x: m.position().x,
            y: m.position().y,
            w: m.size().width,
            h: m.size().height,
        });
        let frame = monitor.as_ref().and_then(|m| {
            let wa = m.work_area();
            let wa = Rect { x: wa.position.x, y: wa.position.y, w: wa.size.width, h: wa.size.height };
            island::frame(layout, wa, m.scale_factor(), cfg.top_margin)
        });
        *lock(&state.frame) = frame.zip(Some(monitor.as_ref().map_or(1.0, |m| m.scale_factor())));
        let previous = std::mem::replace(&mut *lock(&state.mode), layout);
        // Content first, so a shrinking island never shows the larger layout clipped.
        if previous != layout {
            let _ = win.emit("island-mode", layout);
        }
        match frame {
            None => platform::hide(&win),
            Some(r) => {
                platform::set_frame(&win, r);
                if previous.mode == Mode::Hidden || !win.is_visible().unwrap_or(false) {
                    platform::show_without_focus(&win);
                    // GTK drops a resize issued before the window is first mapped.
                    platform::set_frame(&win, r);
                }
            }
        }
        let shown = !lock(&state.island).user_hidden;
        let item = lock(&state.tray_island_item).clone();
        if let Some(item) = item {
            let _ = item.set_checked(shown);
        }
    });
}

fn toggle_island(app: &AppHandle) {
    let state = app.state::<AppState>();
    {
        let mut s = lock(&state.island);
        s.user_hidden = !s.user_hidden;
        s.pinned = false;
        s.request = Request::Rest;
    }
    apply_island(app);
}

/// Fullscreen and maximized windows in front (F20, §4.1). Only Windows reports anything.
fn spawn_foreground_watch(app: AppHandle) {
    if !cfg!(windows) {
        return;
    }
    std::thread::spawn(move || loop {
        std::thread::sleep(Duration::from_millis(400));
        let state = app.state::<AppState>();
        let Some(monitor) = *lock(&state.monitor) else { continue };
        let sample = platform::foreground(monitor);
        let fg = sample.result;
        *lock(&state.foreground) = sample;
        let changed = {
            let mut s = lock(&state.island);
            let changed = s.foreground != fg;
            s.foreground = fg;
            changed
        };
        if changed {
            log(format!("foreground {fg:?}"));
            apply_island(&app);
        }
    });
}

/// Opens the controls when the pointer rests on the strip and closes them when it leaves (see
/// `island::PointerWatch`). Polls the cursor; cheap, and only acts in the strip and expanded modes.
fn spawn_pointer_watch(app: AppHandle) {
    std::thread::spawn(move || {
        let start = std::time::Instant::now();
        let mut watch = PointerWatch::default();
        loop {
            std::thread::sleep(Duration::from_millis(80));
            let state = app.state::<AppState>();
            let mode = lock(&state.mode).mode;
            if !matches!(mode, Mode::Strip | Mode::Expanded) {
                watch = PointerWatch::default();
                continue;
            }
            let cfg = lock(&state.config).island.clone();
            let island = lock(&state.island).clone();
            let placed = *lock(&state.frame);
            let cursor = app.cursor_position().ok().map(|p| (p.x, p.y));
            let now = start.elapsed().as_millis() as u64;
            if let Some(request) = watch.step(now, &cfg, mode, &island, placed, cursor) {
                {
                    let mut s = lock(&state.island);
                    if s.request == request {
                        continue;
                    }
                    s.request = request;
                }
                apply_island(&app);
            }
        }
    });
}

fn create_island(app: &AppHandle) -> tauri::Result<()> {
    let win = WebviewWindowBuilder::new(app, ISLAND, WebviewUrl::App("island.html".into()))
        .title("MusicIsland")
        .inner_size(island::COLLAPSED.0, island::COLLAPSED.1)
        .decorations(false)
        .transparent(true)
        .shadow(false)
        // On Linux, GTK clamps a WebKitGTK window to ~200 px high unless it is resizable with an
        // explicit minimum size. Undecorated, the island has no resize border either way.
        .resizable(cfg!(target_os = "linux"))
        .min_inner_size(island::STRIP.0, island::STRIP.1)
        .always_on_top(true)
        .skip_taskbar(true)
        .visible_on_all_workspaces(true)
        .focusable(false)
        .focused(false)
        .visible(false)
        .build()?;
    platform::make_non_activating(&win);
    win.on_window_event({
        let app = app.clone();
        move |e| {
            if let tauri::WindowEvent::ScaleFactorChanged { .. } = e {
                apply_island(&app);
            }
        }
    });
    Ok(())
}

fn open_settings_window(app: &AppHandle) {
    if let Some(w) = app.get_webview_window(SETTINGS) {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
        return;
    }
    // Destroyed when closed (PRD §6: settings must not keep a WebView alive).
    let built = WebviewWindowBuilder::new(app, SETTINGS, WebviewUrl::App("settings.html".into()))
        .title("MusicIsland 设置")
        .inner_size(600.0, 720.0)
        .min_inner_size(480.0, 480.0)
        .center()
        .build();
    if let Err(e) = built {
        log(format!("could not open settings: {e}"));
    }
}

// ---------------------------------------------------------------------------------------------
// Actions shared by hotkeys, tray and the island

fn command_kind(action: &str, position_s: Option<u32>) -> Option<CommandKind> {
    Some(match action {
        "toggle" => CommandKind::TogglePlayPause,
        "previous" => CommandKind::Previous,
        "next" => CommandKind::Next,
        "seek" => CommandKind::Seek { position_s: position_s? },
        _ => return None,
    })
}

/// Hotkeys and tray act on whatever is selected now.
fn control_current(app: &AppHandle, kind: CommandKind) {
    let Some(core) = app.state::<AppState>().core() else { return };
    tauri::async_runtime::spawn(async move {
        let _ = core.engine.command(CommandTarget::Current, kind).await;
    });
}

fn run_action(app: &AppHandle, action: Action) {
    match action {
        Action::TogglePlayPause => control_current(app, CommandKind::TogglePlayPause),
        Action::Previous => control_current(app, CommandKind::Previous),
        Action::Next => control_current(app, CommandKind::Next),
        Action::ToggleIsland => toggle_island(app),
    }
}

// ---------------------------------------------------------------------------------------------
// IPC commands

#[derive(Serialize)]
struct InitState {
    view: View,
    mode: Layout,
    island: config::IslandConfig,
    platform: &'static str,
}

#[tauri::command]
fn get_state(state: tauri::State<'_, AppState>) -> InitState {
    InitState {
        view: lock(&state.view).clone(),
        mode: *lock(&state.mode),
        island: lock(&state.config).island.clone(),
        platform: std::env::consts::OS,
    }
}

/// From the island: aimed at exactly the source and generation it rendered (PRD §4.5).
#[tauri::command]
async fn control(
    app: AppHandle,
    action: String,
    source: Option<String>,
    generation: Option<u64>,
    position_s: Option<u32>,
) -> Result<CommandView, String> {
    let kind = command_kind(&action, position_s).ok_or("unknown action")?;
    let core = app.state::<AppState>().core().ok_or("adapter not running")?;
    let target = match (source, generation) {
        (Some(source), Some(generation)) => CommandTarget::Exact { source: SourceKey(source), generation },
        _ => CommandTarget::Current,
    };
    let record = core.engine.command(target, kind).await.map_err(|e| e.to_string())?;
    if let Some(win) = app.get_webview_window(ISLAND) {
        platform::give_back_focus(&win);
    }
    Ok(CommandView { id: record.request_id.0, kind: record.kind, status: record.status })
}

#[tauri::command]
fn island_request(app: AppHandle, request: Request, pinned: bool) {
    {
        let state = app.state::<AppState>();
        let mut s = lock(&state.island);
        s.request = request;
        s.pinned = pinned;
    }
    apply_island(&app);
}

#[tauri::command]
async fn select_source(app: AppHandle, key: String) -> Result<(), String> {
    let core = app.state::<AppState>().core().ok_or("adapter not running")?;
    match core.engine.select(SourceKey(key)).await.map_err(|e| e.to_string())? {
        Ok(()) => Ok(()),
        Err(e) => Err(format!("{e:?}")),
    }
}

#[tauri::command]
async fn open_settings(app: AppHandle) {
    open_settings_window(&app);
}

#[derive(Serialize)]
struct SettingsView {
    config: AppConfig,
    config_path: String,
    can_save: bool,
    config_note: Option<String>,
    hotkeys: Vec<HotkeyStatus>,
    autostart: Option<bool>,
    monitors: Vec<String>,
    allowed_origins: Vec<String>,
    version: &'static str,
}

#[tauri::command]
fn get_settings(app: AppHandle) -> SettingsView {
    let state = app.state::<AppState>();
    let monitors = app
        .get_webview_window(ISLAND)
        .and_then(|w| w.available_monitors().ok())
        .unwrap_or_default()
        .into_iter()
        .filter_map(|m| m.name().cloned())
        .collect();
    let cfg = lock(&state.config).clone();
    let allowed_origins =
        AdapterConfig::new(cfg.adapter.port, cfg.adapter.extra_allowed_origins.clone()).allowed_origins;
    let hotkeys = lock(&state.hotkeys).status.clone();
    SettingsView {
        config: cfg,
        config_path: state.config_path.display().to_string(),
        can_save: state.can_save,
        config_note: state.config_note.clone(),
        hotkeys,
        autostart: app.autolaunch().is_enabled().ok(),
        monitors,
        allowed_origins,
        version: env!("CARGO_PKG_VERSION"),
    }
}

#[derive(Serialize)]
struct SaveResult {
    saved: bool,
    error: Option<String>,
    hotkeys: Vec<HotkeyStatus>,
    /// New bindings that failed; the old ones are kept (F08).
    reverted: Vec<HotkeyStatus>,
    restart_needed: bool,
}

#[tauri::command]
fn save_settings(app: AppHandle, mut config: AppConfig) -> SaveResult {
    let state = app.state::<AppState>();
    let old = lock(&state.config).clone();
    // Fields the settings page does not own.
    config.schema_version = old.schema_version;
    config.source.rule = old.source.rule.clone();
    let (effective, table, reverted) = hotkeys::register_keeping_old(&app, &old.hotkeys, &config.hotkeys);
    config.hotkeys = effective;
    let statuses = table.status.clone();
    hotkeys::manage(&app, table);
    let restart_needed = config.adapter != old.adapter;
    *lock(&state.config) = config.clone();
    let result = state.save_config(&config);
    let _ = app.emit("island-config", &config.island);
    apply_island(&app);
    SaveResult { saved: result.is_ok(), error: result.err(), hotkeys: statuses, reverted, restart_needed }
}

#[tauri::command]
fn set_autostart(app: AppHandle, enabled: bool) -> Result<bool, String> {
    let auto = app.autolaunch();
    let r = if enabled { auto.enable() } else { auto.disable() };
    r.map_err(|e| e.to_string())?;
    auto.is_enabled().map_err(|e| e.to_string())
}

/// Copyable diagnostics without track metadata (PRD §4.3).
#[tauri::command]
fn diagnostics(app: AppHandle) -> serde_json::Value {
    let state = app.state::<AppState>();
    let view = lock(&state.view).clone();
    let island = lock(&state.island).clone();
    let core = state.core();
    serde_json::json!({
        "version": env!("CARGO_PKG_VERSION"),
        "os": std::env::consts::OS,
        "status": view.status,
        "connection": view.connection,
        "reason": view.reason,
        "port": view.port,
        "clients": view.clients,
        "browser": view.source.as_ref().and_then(|s| s.browser.clone()),
        "playback": view.media.as_ref().map(|m| m.playback),
        "has_cover": view.media.as_ref().is_some_and(|m| m.cover.is_some()),
        "stale": view.stale,
        "can": view.can,
        "candidates": view.candidates.len(),
        "sources": view.sources.len(),
        "last_command": view.last_command,
        "recent_commands": lock(&state.commands).iter().cloned().collect::<Vec<_>>(),
        "island": {
            "mode": *lock(&state.mode),
            "request": island.request,
            "foreground": island.foreground,
            "pinned": island.pinned,
            "user_hidden": island.user_hidden,
            "idle_hidden": island.idle_hidden,
            "visible": app.get_webview_window(ISLAND).and_then(|w| w.is_visible().ok()),
            "monitor": *lock(&state.monitor),
            "foreground_sample": lock(&state.foreground).clone(),
        },
        "hotkeys": lock(&state.hotkeys).status,
        "adapter": core.map(|c| c.wnp.diagnostics()),
    })
}

#[tauri::command]
fn retry_adapter(app: AppHandle) -> Result<(), String> {
    if app.state::<AppState>().core().is_some() {
        return Ok(());
    }
    launch_core(&app)
}

#[tauri::command]
fn quit(app: AppHandle) {
    app.exit(0);
}

// ---------------------------------------------------------------------------------------------
// Tray

fn build_tray(app: &AppHandle) -> tauri::Result<()> {
    let island_item = CheckMenuItem::with_id(app, "island", "显示灵动岛", true, true, None::<&str>)?;
    let menu = Menu::with_items(
        app,
        &[
            &island_item,
            &PredefinedMenuItem::separator(app)?,
            &MenuItem::with_id(app, "toggle", "播放/暂停", true, None::<&str>)?,
            &MenuItem::with_id(app, "previous", "上一首", true, None::<&str>)?,
            &MenuItem::with_id(app, "next", "下一首", true, None::<&str>)?,
            &PredefinedMenuItem::separator(app)?,
            &MenuItem::with_id(app, "settings", "设置…", true, None::<&str>)?,
            &MenuItem::with_id(app, "quit", "退出 MusicIsland", true, None::<&str>)?,
        ],
    )?;
    *lock(&app.state::<AppState>().tray_island_item) = Some(island_item);
    let mut tray = TrayIconBuilder::with_id("main")
        .tooltip("MusicIsland")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            "island" => toggle_island(app),
            "toggle" => run_action(app, Action::TogglePlayPause),
            "previous" => run_action(app, Action::Previous),
            "next" => run_action(app, Action::Next),
            "settings" => open_settings_window(app),
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event {
                toggle_island(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.build(app)?;
    Ok(())
}

// ---------------------------------------------------------------------------------------------

fn load_config() -> (PathBuf, AppConfig, bool, Option<String>) {
    let path = std::env::var_os("MUSIC_ISLAND_CONFIG").map(PathBuf::from).unwrap_or_else(config::default_path);
    match config::load(&path) {
        Ok((cfg, LoadOutcome::NewerSchema { found })) => {
            (path, cfg, false, Some(format!("配置由更新版本写入（schema {found}），本次使用默认值且不会覆盖")))
        }
        Ok((cfg, LoadOutcome::Corrupt { backup })) => {
            (path, cfg, true, Some(format!("配置文件损坏，已备份到 {}，使用默认值", backup.display())))
        }
        Ok((cfg, _)) => (path, cfg, true, None),
        Err(e) => (path, AppConfig::default(), false, Some(format!("读取配置失败：{e}；本次不会写入"))),
    }
}

fn main() {
    let (config_path, cfg, can_save, config_note) = load_config();
    let port = cfg.adapter.port;
    let state = AppState {
        config_path,
        can_save,
        config_note,
        config: Mutex::new(cfg),
        core: Mutex::new(None),
        view: Mutex::new(View::start_failed(port, "starting")),
        island: Mutex::new(IslandState::default()),
        mode: Mutex::new(Layout::HIDDEN),
        frame: Mutex::new(None),
        monitor: Mutex::new(None),
        hotkeys: Mutex::new(Hotkeys::default()),
        tray_island_item: Mutex::new(None),
        foreground: Mutex::new(platform::ForegroundSample::default()),
        commands: Mutex::new(std::collections::VecDeque::new()),
    };

    let app = tauri::Builder::default()
        // First: a second launch opens settings in the running instance instead of fighting for the port.
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| open_settings_window(app)))
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, shortcut, event| {
                    if event.state() != ShortcutState::Pressed {
                        return;
                    }
                    let action = lock(&app.state::<AppState>().hotkeys).action(shortcut);
                    if let Some(action) = action {
                        run_action(app, action);
                    }
                })
                .build(),
        )
        .plugin(tauri_plugin_autostart::init(tauri_plugin_autostart::MacosLauncher::LaunchAgent, None))
        .manage(state)
        .register_uri_scheme_protocol("micover", |ctx, request| {
            let hash = request.uri().path().trim_start_matches('/');
            let png = ctx.app_handle().state::<AppState>().cover_png(hash);
            let builder = tauri::http::Response::builder();
            match png {
                Some(png) => builder
                    .header("Content-Type", "image/png")
                    .header("Cache-Control", "max-age=86400, immutable")
                    .body(png.as_ref().clone()),
                None => builder.status(404).body(Vec::new()),
            }
            .unwrap_or_default()
        })
        .invoke_handler(tauri::generate_handler![
            get_state,
            control,
            island_request,
            select_source,
            open_settings,
            get_settings,
            save_settings,
            set_autostart,
            diagnostics,
            retry_adapter,
            quit
        ])
        .setup(|app| {
            let handle = app.handle().clone();
            create_island(&handle)?;
            if let Err(e) = build_tray(&handle) {
                // No tray host (e.g. a bare Linux session): the island and hotkeys still work.
                log(format!("tray unavailable: {e}"));
            }
            let hotkey_cfg = lock(&handle.state::<AppState>().config).hotkeys.clone();
            let table = hotkeys::register(&handle, &hotkey_cfg);
            for s in &table.status {
                if let Some(e) = &s.error {
                    log(format!("hotkey {:?} not registered: {e}", s.action));
                }
            }
            hotkeys::manage(&handle, table);
            let _ = launch_core(&handle);
            apply_island(&handle);
            spawn_pointer_watch(handle.clone());
            spawn_foreground_watch(handle);
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("failed to build the MusicIsland app");

    app.run(|app, event| match event {
        // Windows may all be closed (settings) while the island is hidden: keep running in the tray.
        RunEvent::ExitRequested { code: None, api, .. } => api.prevent_exit(),
        RunEvent::Exit => {
            if let Some(core) = app.state::<AppState>().core() {
                tauri::async_runtime::block_on(core.wnp.shutdown());
            }
        }
        _ => {}
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn island_actions_map_to_commands() {
        assert_eq!(command_kind("toggle", None), Some(CommandKind::TogglePlayPause));
        assert_eq!(command_kind("seek", Some(42)), Some(CommandKind::Seek { position_s: 42 }));
        assert_eq!(command_kind("seek", None), None, "seek needs a position");
        assert_eq!(command_kind("rm -rf", None), None);
    }
}
