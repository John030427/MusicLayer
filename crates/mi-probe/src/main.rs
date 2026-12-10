//! mi-probe: Phase 0 real-device verification tool (docs/PHASE0-RUNBOOK.md).
//!
//! Starts the WNP adapter and the core engine, shows what the browser reports, lets you send
//! commands, and writes an evidence report. It never claims success without a confirmed state change.

mod report;

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use clap::{Parser, Subcommand};
use mi_core::command::CommandStatus;
use mi_core::config::{self, LoadOutcome};
use mi_core::engine::{AppSnapshot, CommandTarget, Engine, SelectError};
use mi_core::model::{CommandKind, Connection, Playback, SourceKey};
use mi_core::runtime::{self, EngineHandle};
use mi_core::selection::Selection;
use mi_core::CommandRecord;
use mi_wnp::{AdapterConfig, WnpHandle};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::sync::mpsc;
use tokio::time::Instant;

use report::Report;

#[derive(Parser)]
#[command(name = "mi-probe", version, about = "MusicIsland Phase 0 验证工具：WNP adapter + 命令确认 + 证据报告")]
struct Cli {
    /// Adapter port (must match "Add custom adapter" in the WebNowPlaying extension). Defaults to the config value.
    #[arg(long)]
    port: Option<u16>,
    /// Config file. Default: %APPDATA%\MusicIsland\config.json (Windows) or ~/.config/music-island/config.json.
    #[arg(long)]
    config: Option<PathBuf>,
    /// Extra allowed Origin (e.g. an unpacked dev build of the extension). Repeatable.
    #[arg(long = "allow-origin")]
    allow_origin: Vec<String>,
    /// Write a JSON evidence report here when exiting.
    #[arg(long)]
    report: Option<PathBuf>,
    /// Include track titles/artists in the report (off by default for privacy).
    #[arg(long)]
    include_metadata: bool,
    #[command(subcommand)]
    mode: Option<Mode>,
}

#[derive(Subcommand)]
enum Mode {
    /// Interactive: type commands (help for the list).
    Run,
    /// Automatic rounds of pause/play/next/previous against the selected Apple Music source.
    Auto {
        /// Each round sends 4 commands (toggle, toggle, next, previous). 5 rounds = 20 commands (T02).
        #[arg(long, default_value_t = 5)]
        rounds: u32,
        /// Also test seeking (one seek per round).
        #[arg(long)]
        include_seek: bool,
        /// Pause between commands, in milliseconds.
        #[arg(long, default_value_t = 1500)]
        gap_ms: u64,
        /// Seconds to wait for an Apple Music source to appear.
        #[arg(long, default_value_t = 120)]
        wait_s: u64,
        /// Required: this will really control your music.
        #[arg(long)]
        yes: bool,
    },
}

fn default_config_path() -> PathBuf {
    if let Some(appdata) = std::env::var_os("APPDATA") {
        return PathBuf::from(appdata).join("MusicIsland").join("config.json");
    }
    if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME") {
        return PathBuf::from(xdg).join("music-island").join("config.json");
    }
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).unwrap_or_default();
    PathBuf::from(home).join(".config").join("music-island").join("config.json")
}

struct App {
    engine: EngineHandle,
    wnp: WnpHandle,
    report: Arc<Mutex<Report>>,
    start: Instant,
}

impl App {
    fn t(&self) -> u64 {
        u64::try_from(self.start.elapsed().as_millis()).unwrap_or(u64::MAX)
    }
}

#[tokio::main]
async fn main() -> std::process::ExitCode {
    let cli = Cli::parse();
    let config_path = cli.config.clone().unwrap_or_else(default_config_path);
    let (mut cfg, outcome) = match config::load(&config_path) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("[错误] 读取配置失败 {}: {e}", config_path.display());
            return std::process::ExitCode::FAILURE;
        }
    };
    let can_save = !matches!(outcome, LoadOutcome::NewerSchema { .. });
    match &outcome {
        LoadOutcome::Loaded => println!("[配置] 已读取 {}", config_path.display()),
        LoadOutcome::Missing => println!("[配置] 未找到，使用默认值（{}）", config_path.display()),
        LoadOutcome::Corrupt { backup } => println!("[配置] 文件损坏，已备份到 {}，使用默认值", backup.display()),
        LoadOutcome::NewerSchema { found } => {
            println!("[配置] 由更新版本写入（schema {found}），本次不会覆盖，使用默认值")
        }
    }
    if let Some(p) = cli.port {
        cfg.adapter.port = p;
    }
    cfg.adapter.extra_allowed_origins.extend(cli.allow_origin.iter().cloned());

    let (ev_tx, ev_rx) = mpsc::channel(1024);
    let adapter_cfg = AdapterConfig::new(cfg.adapter.port, cfg.adapter.extra_allowed_origins.clone());
    println!("[adapter] 允许的 Origin：{:?}", adapter_cfg.allowed_origins);
    let wnp = match mi_wnp::start(adapter_cfg, ev_tx).await {
        Ok(w) => w,
        Err(e) => {
            eprintln!("[错误] adapter 启动失败：{e}");
            eprintln!("        端口被占用时，用 --port 换一个端口，并在扩展的自定义 adapter 中同步修改。");
            return std::process::ExitCode::FAILURE;
        }
    };
    println!("[adapter] 监听 ws://{}（仅本机回环）", wnp.local_addr());
    println!("[提示] 在 WebNowPlaying 扩展设置中“Add custom adapter”，端口填 {}。", wnp.local_addr().port());

    let engine = Engine::new(cfg.source.rule.clone(), cfg.source.policy());
    let (engine, _task) = runtime::spawn(engine, ev_rx, Arc::new(wnp.clone()));
    let app = Arc::new(App {
        engine,
        wnp,
        report: Arc::new(Mutex::new(Report::new(cfg.adapter.port))),
        start: Instant::now(),
    });

    spawn_observers(app.clone(), cli.include_metadata);
    spawn_rule_persistence(app.clone(), config_path.clone(), cfg.clone(), can_save);

    let code = match cli.mode.unwrap_or(Mode::Run) {
        Mode::Run => {
            interactive(app.clone()).await;
            std::process::ExitCode::SUCCESS
        }
        Mode::Auto { rounds, include_seek, gap_ms, wait_s, yes } => {
            if !yes {
                eprintln!("[拒绝] auto 模式会真实控制你的音乐。确认后加 --yes 重新运行。");
                std::process::ExitCode::FAILURE
            } else {
                auto(app.clone(), rounds, include_seek, Duration::from_millis(gap_ms), Duration::from_secs(wait_s))
                    .await
            }
        }
    };

    finish(&app, cli.report.as_ref()).await;
    code
}

fn spawn_observers(app: Arc<App>, include_metadata: bool) {
    let a = app.clone();
    tokio::spawn(async move {
        let mut rx = a.engine.snapshots();
        let mut prev: Option<AppSnapshot> = None;
        loop {
            let snap = rx.borrow_and_update().clone();
            a.report.lock().unwrap().observe_snapshot(a.t(), &snap, include_metadata);
            print_changes(prev.as_ref(), &snap);
            prev = Some(snap);
            if rx.changed().await.is_err() {
                break;
            }
        }
    });
    let a = app;
    tokio::spawn(async move {
        let mut rx = a.engine.records();
        while let Ok(r) = rx.recv().await {
            a.report.lock().unwrap().observe_record(a.t(), &r);
            if r.late_confirmed_at.is_some() {
                println!("[命令] {} 超时后才观察到状态变化（迟到确认，仍计为超时）", r.request_id);
            }
        }
    });
}

fn spawn_rule_persistence(app: Arc<App>, path: PathBuf, mut cfg: config::AppConfig, can_save: bool) {
    tokio::spawn(async move {
        let mut rules = app.engine.rules();
        while rules.changed().await.is_ok() {
            let rule = rules.borrow_and_update().clone();
            if rule == cfg.source.rule {
                continue;
            }
            cfg.source.rule = rule;
            if !can_save {
                continue;
            }
            match config::save(&path, &cfg) {
                Ok(()) => println!("[配置] 已保存来源选择规则（下次启动自动恢复）"),
                Err(e) => println!("[配置] 保存失败：{e}"),
            }
        }
    });
}

fn conn_text(s: &AppSnapshot) -> String {
    let c = &s.connection;
    let state = match c.state {
        Connection::Disconnected => "已停止",
        Connection::Connecting => "监听中，等待扩展连接",
        Connection::Connected => "已连接",
        Connection::Degraded => "连接异常（degraded）",
        Connection::Error => "错误",
    };
    match &c.reason {
        Some(r) => format!("{state} [{r}]，连接数 {}", c.clients),
        None => format!("{state}，连接数 {}", c.clients),
    }
}

fn playback_text(p: Playback) -> &'static str {
    match p {
        Playback::Playing => "播放中",
        Playback::Paused => "已暂停",
        Playback::NoMedia => "无媒体",
        Playback::Buffering => "缓冲中",
        Playback::Unknown => "未知",
    }
}

fn now_playing(s: &AppSnapshot) -> String {
    let Some(c) = &s.current else {
        return match &s.last_known {
            Some(l) => format!("（来源已断开；最后状态：{}，已过期）", l.media.title.clone().unwrap_or_default()),
            None => "（无选中来源）".into(),
        };
    };
    let m = &c.media;
    let pos = match (m.position_s, m.duration_s) {
        (Some(p), Some(d)) => format!(" {}:{:02}/{}:{:02}", p / 60, p % 60, d / 60, d % 60),
        _ => String::new(),
    };
    format!(
        "{} · {} — {} [{}]{}{}",
        c.info.name,
        m.title.clone().unwrap_or_else(|| "（无标题）".into()),
        m.artist.clone().unwrap_or_else(|| "（未知艺人）".into()),
        playback_text(m.playback),
        pos,
        if s.stale { " (过期)" } else { "" }
    )
}

fn print_changes(prev: Option<&AppSnapshot>, s: &AppSnapshot) {
    if prev.map(|p| &p.connection) != Some(&s.connection) {
        println!("[连接] {}", conn_text(s));
    }
    if prev.map(|p| &p.selection) != Some(&s.selection) {
        match &s.selection {
            Selection::Selected { key, manual } => {
                let name = s.sources.iter().find(|x| &x.key == key).map(|x| x.name.clone()).unwrap_or_default();
                println!(
                    "[来源] 已选择 {name}（{}，generation {}）",
                    if *manual { "手动" } else { "自动" },
                    s.generation
                );
            }
            Selection::Ambiguous { candidates } => {
                println!(
                    "[来源] 有 {} 个 Apple Music 来源，无法自动确定。输入 sources 查看，select <序号> 选择。",
                    candidates.len()
                )
            }
            Selection::None => println!("[来源] 无可控制的 Apple Music 来源"),
        }
    }
    let key = |x: &AppSnapshot| {
        x.current.as_ref().map(|c| (c.track, c.media.playback, c.media.capabilities.clone(), x.stale))
    };
    if prev.map(key) != Some(key(s)) {
        println!("[状态] {}", now_playing(s));
    }
}

fn print_sources(s: &AppSnapshot) {
    if s.sources.is_empty() {
        println!("  （没有来源）");
    }
    for (i, src) in s.sources.iter().enumerate() {
        let selected = s.selection.selected_key() == Some(&src.key);
        println!(
            "  [{i}] {}{} · 浏览器(推断) {} · {} · {}{}",
            src.name,
            if src.target { "（目标源）" } else { "" },
            src.browser.clone().unwrap_or_else(|| "?".into()),
            playback_text(src.playback),
            if src.controllable { "可控制" } else { "不可控制" },
            if selected { " ← 已选择" } else { "" }
        );
    }
}

fn describe(r: &CommandRecord) -> String {
    let ms =
        |a: Option<u64>| a.map(|v| format!("{}ms", v.saturating_sub(r.requested_at))).unwrap_or_else(|| "-".into());
    let status = match r.status {
        CommandStatus::Confirmed { noop: false } => "已确认（网页状态已变化）".to_string(),
        CommandStatus::Confirmed { noop: true } => "已确认（原本就是该状态）".to_string(),
        CommandStatus::Accepted => "网页已执行，等待状态确认".to_string(),
        CommandStatus::Pending => "已发送".to_string(),
        CommandStatus::Timeout => "超时：结果未知（未观察到状态变化）".to_string(),
        CommandStatus::Failed { reason } => format!("失败：{reason:?}"),
        CommandStatus::Rejected { reason } => format!("未发送：{reason:?}"),
    };
    format!("{} {:?} → {status}（回执 {}，结束 {}）", r.request_id, r.kind, ms(r.accepted_at), ms(r.finished_at))
}

const HELP: &str = "命令：play | pause | toggle(t) | next(n) | prev(p) | seek <秒> | sources | select <序号> | status(s) | diag | quit(q)";

async fn interactive(app: Arc<App>) {
    println!("{HELP}");
    let mut lines = BufReader::new(tokio::io::stdin()).lines();
    // `select <n>` refers to this listing, not to whatever the source list looks like now.
    let mut listed: Vec<SourceKey> = Vec::new();
    loop {
        let line = tokio::select! {
            l = lines.next_line() => match l { Ok(Some(l)) => l, _ => break },
            _ = tokio::signal::ctrl_c() => break,
        };
        let mut parts = line.split_whitespace();
        let Some(cmd) = parts.next() else { continue };
        let kind = match cmd {
            "play" => Some(CommandKind::Play),
            "pause" => Some(CommandKind::Pause),
            "toggle" | "t" => Some(CommandKind::TogglePlayPause),
            "next" | "n" => Some(CommandKind::Next),
            "prev" | "p" => Some(CommandKind::Previous),
            "seek" => match parts.next().and_then(|v| v.parse().ok()) {
                Some(position_s) => Some(CommandKind::Seek { position_s }),
                None => {
                    println!("用法：seek <秒>");
                    continue;
                }
            },
            "sources" => {
                let snap = app.engine.snapshots().borrow().clone();
                print_sources(&snap);
                listed = snap.sources.iter().map(|s| s.key.clone()).collect();
                None
            }
            "select" => {
                match parts.next().and_then(|v| v.parse::<usize>().ok()).and_then(|i| listed.get(i)) {
                    Some(key) => match app.engine.select(key.clone()).await {
                        Ok(Ok(())) => {}
                        Ok(Err(SelectError::UnknownSource)) => println!("该来源已不存在，请重新运行 sources"),
                        Ok(Err(e)) => println!("无法选择：{e}"),
                        Err(e) => println!("{e}"),
                    },
                    None => println!("用法：select <序号>（序号来自最近一次 sources 的输出）"),
                }
                None
            }
            "status" | "s" => {
                let s = app.engine.snapshots().borrow().clone();
                println!("[连接] {}\n[状态] {}", conn_text(&s), now_playing(&s));
                if let Some(c) = &s.current {
                    println!("[能力] {:?}", c.media.capabilities);
                }
                None
            }
            "diag" => {
                println!("{}", serde_json::to_string_pretty(&app.wnp.diagnostics()).unwrap_or_default());
                None
            }
            "quit" | "q" | "exit" => break,
            "help" | "h" | "?" => {
                println!("{HELP}");
                None
            }
            other => {
                println!("未知命令 {other:?}。{HELP}");
                None
            }
        };
        if let Some(kind) = kind {
            match app.engine.command_and_wait(CommandTarget::Current, kind, Duration::from_secs(5)).await {
                Ok(r) => println!("[命令] {}", describe(&r)),
                Err(e) => println!("[命令] {e}"),
            }
        }
    }
}

async fn wait_for_target(app: &App, wait: Duration) -> bool {
    let mut rx = app.engine.snapshots();
    let ready = |s: &AppSnapshot| {
        s.connection.state == Connection::Connected && s.current.as_ref().is_some_and(|c| c.info.is_target())
    };
    if ready(&rx.borrow()) {
        return true;
    }
    println!("[auto] 等待 Apple Music 来源（最多 {} 秒）……", wait.as_secs());
    let ok = matches!(tokio::time::timeout(wait, rx.wait_for(ready)).await, Ok(Ok(_)));
    ok
}

async fn auto(app: Arc<App>, rounds: u32, include_seek: bool, gap: Duration, wait: Duration) -> std::process::ExitCode {
    if !wait_for_target(&app, wait).await {
        eprintln!("[auto] 没有可控制的 Apple Music 来源，放弃。用 run 模式和 sources 命令排查。");
        return std::process::ExitCode::FAILURE;
    }
    let per_round = 4 + u32::from(include_seek);
    println!("[auto] 开始：{rounds} 轮 × {per_round} 条命令，间隔 {}ms。按 Ctrl+C 中止。", gap.as_millis());

    let mut plan =
        vec![CommandKind::TogglePlayPause, CommandKind::TogglePlayPause, CommandKind::Next, CommandKind::Previous];
    if include_seek {
        plan.push(CommandKind::Seek { position_s: 30 });
    }
    let mut misdirected = 0usize;
    'outer: for round in 1..=rounds {
        for kind in &plan {
            let before = app.engine.snapshots().borrow().generation;
            let r = tokio::select! {
                r = app.engine.command_and_wait(CommandTarget::Current, *kind, Duration::from_secs(5)) => r,
                _ = tokio::signal::ctrl_c() => break 'outer,
            };
            match r {
                Ok(r) => {
                    if r.generation != before {
                        misdirected += 1;
                    }
                    // Record it here too: the observer task may not have seen this record yet.
                    app.report.lock().unwrap().observe_record(app.t(), &r);
                    println!("[auto {round}/{rounds}] {}", describe(&r));
                }
                Err(e) => {
                    println!("[auto] {e}");
                    break 'outer;
                }
            }
            tokio::select! {
                _ = tokio::time::sleep(gap) => {}
                _ = tokio::signal::ctrl_c() => break 'outer,
            }
        }
    }
    let mut report = app.report.lock().unwrap();
    report.summarize();
    println!("\n[auto] 汇总（成功 = 已确认 / 已发送；拒绝不计入分母）：");
    for (kind, s) in &report.summary {
        println!(
            "  {kind:<18} 发送 {:>2} 确认 {:>2} 失败 {:>2} 超时 {:>2} 拒绝 {:>2} 成功率 {} 确认延迟 p50 {} p95 {}",
            s.sent,
            s.confirmed,
            s.failed,
            s.timeout,
            s.rejected,
            s.success_rate.map(|r| format!("{:.0}%", r * 100.0)).unwrap_or_else(|| "-".into()),
            s.confirm_p50_ms.map(|v| format!("{v}ms")).unwrap_or_else(|| "-".into()),
            s.confirm_p95_ms.map(|v| format!("{v}ms")).unwrap_or_else(|| "-".into()),
        );
    }
    if misdirected > 0 {
        println!("  注意：{misdirected} 条命令执行期间来源发生了变化，请检查日志。");
    }
    std::process::ExitCode::SUCCESS
}

async fn finish(app: &App, report_path: Option<&PathBuf>) {
    let diag = app.wnp.diagnostics();
    app.wnp.shutdown().await;
    let Some(path) = report_path else { return };
    let json = {
        let mut r = app.report.lock().unwrap();
        r.summarize();
        r.diagnostics = Some(diag);
        serde_json::to_string_pretty(&*r)
    };
    match json.map_err(|e| e.to_string()).and_then(|j| std::fs::write(path, j).map_err(|e| e.to_string())) {
        Ok(()) => println!("[报告] 已写入 {}", path.display()),
        Err(e) => eprintln!("[报告] 写入失败：{e}"),
    }
}
