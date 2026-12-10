//! WNP adapter server. The browser extension connects to us (`ws://127.0.0.1:<port>`).
//!
//! Hardening compared to the official C library (ADR-001): Origin allowlist, message size and
//! rate limits, connection/player caps, heartbeat, strict parsing with failure counting.

use std::collections::{BTreeMap, HashMap};
use std::net::{Ipv4Addr, SocketAddr};
use std::sync::atomic::{AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use futures_util::{SinkExt, StreamExt};
use mi_core::model::{
    Connection, ConnectionStatus, Cover, ProviderEvent, RequestId, SourceKey, TargetState, WireCommand,
};
use mi_core::runtime::{CommandSink, SendError};
use mi_core::track::fnv1a;
use serde::Serialize;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{mpsc, watch};
use tokio_tungstenite::tungstenite::handshake::server::{ErrorResponse, Request, Response};
use tokio_tungstenite::tungstenite::http::StatusCode;
use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;
use tokio_tungstenite::tungstenite::protocol::{CloseFrame, WebSocketConfig};
use tokio_tungstenite::tungstenite::Message;

use crate::player::{browser_from_user_agent, WnpPlayer};
use crate::protocol::{self, Incoming, WireEvent, WnpState};

/// The WebNowPlaying extension in the Chrome Web Store (Edge also installs from there, per the
/// extension README). Confirmed on Windows 11 + Chrome (docs/POC-RESULTS.md, R02).
pub const WNP_EXTENSION_ORIGIN: &str = "chrome-extension://jfakgfcdgpghbbefmdfjkbdlibjgnbli";

/// MusicIsland's own extension (extensions/music-island). The ID is fixed by the public `key` in
/// its manifest, so it is the same in Chrome and Edge when loaded unpacked.
pub const MUSIC_ISLAND_EXTENSION_ORIGIN: &str = "chrome-extension://kcoejfcmhdjaogmgecodpfdcmojmmplp";

/// Origins accepted without configuration.
pub const DEFAULT_ALLOWED_ORIGINS: [&str; 2] = [MUSIC_ISLAND_EXTENSION_ORIGIN, WNP_EXTENSION_ORIGIN];

#[derive(Debug, Clone)]
pub struct Limits {
    pub max_connections: usize,
    pub max_players_per_connection: usize,
    pub max_text_bytes: usize,
    /// Covers above this are dropped; the connection stays open.
    pub max_cover_bytes: usize,
    /// Any frame above this closes the connection (it is never buffered whole).
    pub max_frame_bytes: usize,
    pub max_messages_per_sec: u32,
    pub parse_failures_degraded: u32,
    pub parse_failures_close: u32,
    pub handshake_timeout: Duration,
    pub ping_interval: Duration,
    pub pong_degraded_after: Duration,
    pub pong_close_after: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Limits {
            max_connections: 8,
            max_players_per_connection: 64,
            max_text_bytes: 64 * 1024,
            max_cover_bytes: 2 * 1024 * 1024,
            max_frame_bytes: 16 * 1024 * 1024,
            max_messages_per_sec: 300,
            parse_failures_degraded: 20,
            parse_failures_close: 200,
            handshake_timeout: Duration::from_secs(5),
            ping_interval: Duration::from_secs(5),
            pong_degraded_after: Duration::from_secs(15),
            pong_close_after: Duration::from_secs(30),
        }
    }
}

#[derive(Debug, Clone)]
pub struct AdapterConfig {
    /// 0 picks a free port (tests).
    pub port: u16,
    pub adapter_version: String,
    pub allowed_origins: Vec<String>,
    pub limits: Limits,
}

impl AdapterConfig {
    pub fn new(port: u16, extra_origins: impl IntoIterator<Item = String>) -> Self {
        let mut allowed_origins: Vec<String> = DEFAULT_ALLOWED_ORIGINS.iter().map(|o| o.to_string()).collect();
        for origin in extra_origins {
            if !allowed_origins.contains(&origin) {
                allowed_origins.push(origin);
            }
        }
        AdapterConfig {
            port,
            adapter_version: env!("CARGO_PKG_VERSION").to_string(),
            allowed_origins,
            limits: Limits::default(),
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum StartError {
    #[error("port {0} is already in use")]
    PortInUse(u16),
    #[error("cannot listen: {0}")]
    Io(#[from] std::io::Error),
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct ConnectionDiag {
    pub id: u64,
    pub origin: String,
    pub browser: Option<String>,
    pub players: usize,
    pub degraded_reason: Option<String>,
}

/// Counters for the diagnostics page and probe reports. Contains no track metadata.
#[derive(Debug, Clone, Default, Serialize)]
pub struct Diagnostics {
    pub local_addr: Option<SocketAddr>,
    pub connections: Vec<ConnectionDiag>,
    pub accepted_total: u64,
    pub rejected_origins: BTreeMap<String, u64>,
    pub refused_over_capacity: u64,
    pub handshake_failures: u64,
    pub parse_errors: u64,
    pub oversized_messages: u64,
    pub rate_limited: u64,
    pub invalid_covers: u64,
    /// Valid PNG covers received.
    pub accepted_covers: u64,
    /// Covers dropped for exceeding `max_cover_bytes` (e.g. a full-size YouTube thumbnail).
    pub oversized_covers: u64,
    pub unknown_players: u64,
    pub use_desktop_players: Option<bool>,
}

struct ConnEntry {
    tx: mpsc::Sender<Message>,
    diag: ConnectionDiag,
}

struct Shared {
    cfg: AdapterConfig,
    events: mpsc::Sender<ProviderEvent>,
    conns: Mutex<HashMap<u64, ConnEntry>>,
    /// WNP event id -> (connection, request id, created).
    pending: Mutex<HashMap<u32, (u64, RequestId, Instant)>>,
    next_event_id: AtomicU32,
    next_conn_id: AtomicU64,
    /// TCP connections that have not finished the WebSocket handshake yet.
    handshaking: AtomicUsize,
    diag: Mutex<Diagnostics>,
    last_status: Mutex<Option<ConnectionStatus>>,
    shutdown: watch::Sender<bool>,
}

impl Shared {
    fn status(&self) -> ConnectionStatus {
        if *self.shutdown.borrow() {
            return ConnectionStatus::new(Connection::Disconnected);
        }
        let conns = self.conns.lock().unwrap();
        let clients = conns.len();
        if clients == 0 {
            return ConnectionStatus {
                state: Connection::Connecting,
                reason: Some("waiting_for_extension".into()),
                clients,
            };
        }
        if conns.values().any(|c| c.diag.degraded_reason.is_none()) {
            return ConnectionStatus { state: Connection::Connected, reason: None, clients };
        }
        let reason = conns.values().find_map(|c| c.diag.degraded_reason.clone());
        ConnectionStatus { state: Connection::Degraded, reason, clients }
    }

    /// Emit the aggregated connection status if it changed.
    async fn publish_status(&self) {
        let status = self.status();
        {
            let mut last = self.last_status.lock().unwrap();
            if last.as_ref() == Some(&status) {
                return;
            }
            *last = Some(status.clone());
        }
        let _ = self.events.send(ProviderEvent::Connection(status)).await;
    }

    fn set_degraded(&self, conn_id: u64, reason: Option<&str>) -> bool {
        let mut conns = self.conns.lock().unwrap();
        let Some(c) = conns.get_mut(&conn_id) else { return false };
        let new = reason.map(str::to_string);
        if c.diag.degraded_reason == new {
            return false;
        }
        c.diag.degraded_reason = new;
        true
    }

    fn bump<F: FnOnce(&mut Diagnostics)>(&self, f: F) {
        f(&mut self.diag.lock().unwrap());
    }
}

/// Handle to a running adapter. Also the `CommandSink` the engine dispatches through.
#[derive(Clone)]
pub struct WnpHandle {
    shared: Arc<Shared>,
    local_addr: SocketAddr,
}

impl WnpHandle {
    pub fn local_addr(&self) -> SocketAddr {
        self.local_addr
    }

    pub fn diagnostics(&self) -> Diagnostics {
        let mut d = self.shared.diag.lock().unwrap().clone();
        d.local_addr = Some(self.local_addr);
        d.connections = self.shared.conns.lock().unwrap().values().map(|c| c.diag.clone()).collect();
        d.connections.sort_by_key(|c| c.id);
        d
    }

    /// Stop listening and close all connections. Sources are removed and the status becomes
    /// `Disconnected`.
    pub async fn shutdown(&self) {
        let _ = self.shared.shutdown.send(true);
        // Give connection tasks a moment to send close frames and removals.
        for _ in 0..50 {
            if self.shared.conns.lock().unwrap().is_empty() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        self.shared.publish_status().await;
    }
}

fn parse_source_key(key: &SourceKey) -> Option<(u64, i64)> {
    let rest = key.0.strip_prefix("wnp:")?;
    let (conn, player) = rest.split_once(':')?;
    Some((conn.parse().ok()?, player.parse().ok()?))
}

fn to_wire_event(wire: WireCommand) -> WireEvent {
    match wire {
        WireCommand::SetState { state: TargetState::Playing } => WireEvent::SetState(WnpState::Playing),
        WireCommand::SetState { state: TargetState::Paused } => WireEvent::SetState(WnpState::Paused),
        WireCommand::Next => WireEvent::SkipNext,
        WireCommand::Previous => WireEvent::SkipPrevious,
        WireCommand::SetPosition { position_s } => WireEvent::SetPosition(position_s),
    }
}

const PENDING_TTL: Duration = Duration::from_secs(60);
const ACCEPT_ERROR_BACKOFF: Duration = Duration::from_millis(100);

impl CommandSink for WnpHandle {
    fn send(&self, source: &SourceKey, request_id: RequestId, wire: WireCommand) -> Result<(), SendError> {
        let (conn_id, player_id) = parse_source_key(source).ok_or_else(|| SendError("not a wnp source".into()))?;
        let tx = {
            let conns = self.shared.conns.lock().unwrap();
            conns.get(&conn_id).map(|c| c.tx.clone()).ok_or_else(|| SendError("connection closed".into()))?
        };
        let event_id = self.shared.next_event_id.fetch_add(1, Ordering::Relaxed) % (1 << 31);
        {
            let mut pending = self.shared.pending.lock().unwrap();
            pending.retain(|_, (_, _, at)| at.elapsed() < PENDING_TTL);
            pending.insert(event_id, (conn_id, request_id, Instant::now()));
        }
        let text = protocol::encode_event(player_id, event_id, to_wire_event(wire));
        tx.try_send(Message::text(text)).map_err(|e| {
            self.shared.pending.lock().unwrap().remove(&event_id);
            SendError(format!("cannot queue command: {e}"))
        })
    }
}

/// Bind `127.0.0.1:<port>` and start accepting extension connections.
/// On failure an `Error` connection status is also sent to `events`.
pub async fn start(cfg: AdapterConfig, events: mpsc::Sender<ProviderEvent>) -> Result<WnpHandle, StartError> {
    let listener = match TcpListener::bind((Ipv4Addr::LOCALHOST, cfg.port)).await {
        Ok(l) => l,
        Err(e) => {
            let in_use = e.kind() == std::io::ErrorKind::AddrInUse;
            let reason = if in_use { "port_in_use" } else { "listen_failed" };
            let _ = events
                .send(ProviderEvent::Connection(ConnectionStatus {
                    state: Connection::Error,
                    reason: Some(reason.into()),
                    clients: 0,
                }))
                .await;
            return Err(if in_use { StartError::PortInUse(cfg.port) } else { StartError::Io(e) });
        }
    };
    let local_addr = listener.local_addr()?;
    let (shutdown, _) = watch::channel(false);
    let shared = Arc::new(Shared {
        cfg,
        events,
        conns: Mutex::new(HashMap::new()),
        pending: Mutex::new(HashMap::new()),
        next_event_id: AtomicU32::new(1),
        next_conn_id: AtomicU64::new(1),
        handshaking: AtomicUsize::new(0),
        diag: Mutex::new(Diagnostics::default()),
        last_status: Mutex::new(None),
        shutdown,
    });
    shared.publish_status().await;

    let accept_shared = shared.clone();
    tokio::spawn(async move {
        let mut stop = accept_shared.shutdown.subscribe();
        loop {
            tokio::select! {
                res = listener.accept() => {
                    let (stream, peer) = match res {
                        Ok(v) => v,
                        Err(_) => {
                            // e.g. out of handles: back off instead of spinning.
                            tokio::time::sleep(ACCEPT_ERROR_BACKOFF).await;
                            continue;
                        }
                    };
                    // Defence in depth: we only listen on loopback.
                    if !peer.ip().is_loopback() {
                        continue;
                    }
                    let max = accept_shared.cfg.limits.max_connections;
                    let full = accept_shared.conns.lock().unwrap().len() >= max
                        || accept_shared.handshaking.load(Ordering::Relaxed) >= max;
                    if full {
                        accept_shared.bump(|d| d.refused_over_capacity += 1);
                        continue;
                    }
                    accept_shared.handshaking.fetch_add(1, Ordering::Relaxed);
                    tokio::spawn(handle_connection(accept_shared.clone(), stream));
                }
                _ = stop.changed() => break,
            }
        }
    });

    Ok(WnpHandle { shared, local_addr })
}

#[derive(Default)]
struct HandshakeInfo {
    origin: Option<String>,
    user_agent: Option<String>,
    rejected_origin: Option<String>,
}

fn forbidden(msg: &str) -> ErrorResponse {
    let mut r = ErrorResponse::new(Some(msg.to_string()));
    *r.status_mut() = StatusCode::FORBIDDEN;
    r
}

async fn handle_connection(shared: Arc<Shared>, stream: TcpStream) {
    let limits = shared.cfg.limits.clone();
    let mut hs = HandshakeInfo::default();
    let allowed = shared.cfg.allowed_origins.clone();
    let ws_config = WebSocketConfig::default()
        .max_message_size(Some(limits.max_frame_bytes))
        .max_frame_size(Some(limits.max_frame_bytes));

    let callback = |req: &Request, resp: Response| -> Result<Response, ErrorResponse> {
        let header = |name: &str| req.headers().get(name).and_then(|v| v.to_str().ok()).map(str::to_string);
        hs.user_agent = header("user-agent");
        match header("origin") {
            Some(o) if allowed.iter().any(|a| a == &o) => {
                hs.origin = Some(o);
                Ok(resp)
            }
            Some(o) => {
                hs.rejected_origin = Some(o);
                Err(forbidden("origin not allowed"))
            }
            None => {
                hs.rejected_origin = Some("<none>".into());
                Err(forbidden("origin required"))
            }
        }
    };
    let accepted = tokio::time::timeout(
        limits.handshake_timeout,
        tokio_tungstenite::accept_hdr_async_with_config(stream, callback, Some(ws_config)),
    )
    .await;
    shared.handshaking.fetch_sub(1, Ordering::Relaxed);
    let ws = match accepted {
        Ok(Ok(ws)) => ws,
        _ => {
            match hs.rejected_origin.take() {
                Some(o) => shared.bump(|d| *d.rejected_origins.entry(o.chars().take(128).collect()).or_default() += 1),
                None => shared.bump(|d| d.handshake_failures += 1),
            }
            return;
        }
    };

    let conn_id = shared.next_conn_id.fetch_add(1, Ordering::Relaxed);
    let browser = hs.user_agent.as_deref().and_then(browser_from_user_agent);
    let origin = hs.origin.clone().unwrap_or_default();
    let (tx, mut out_rx) = mpsc::channel::<Message>(64);
    {
        let mut conns = shared.conns.lock().unwrap();
        if conns.len() >= limits.max_connections {
            shared.bump(|d| d.refused_over_capacity += 1);
            return;
        }
        conns.insert(
            conn_id,
            ConnEntry {
                tx,
                diag: ConnectionDiag {
                    id: conn_id,
                    origin: origin.clone(),
                    browser: browser.clone(),
                    ..Default::default()
                },
            },
        );
    }
    shared.bump(|d| d.accepted_total += 1);
    shared.publish_status().await;

    let mut conn = Conn {
        shared: shared.clone(),
        id: conn_id,
        browser,
        trusted: true, // only allowlisted origins get this far
        players: HashMap::new(),
        pending_covers: HashMap::new(),
        consecutive_parse_failures: 0,
        rate_window: Instant::now(),
        rate_count: 0,
    };
    let (mut sink, mut stream) = ws.split();
    let mut stop = shared.shutdown.subscribe();
    let mut ping = tokio::time::interval(limits.ping_interval);
    ping.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut last_pong = Instant::now();
    let mut close: Option<CloseFrame> = None;

    if sink.send(Message::text(protocol::encode_handshake(&shared.cfg.adapter_version))).await.is_ok() {
        loop {
            tokio::select! {
                incoming = stream.next() => {
                    let msg = match incoming {
                        Some(Ok(m)) => m,
                        Some(Err(tokio_tungstenite::tungstenite::Error::Capacity(_))) => {
                            shared.bump(|d| d.oversized_messages += 1);
                            close = Some(close_frame(CloseCode::Size, "message too big"));
                            break;
                        }
                        _ => break,
                    };
                    // Any frame proves the peer is alive, not only a pong.
                    last_pong = Instant::now();
                    if let Message::Pong(_) = msg {
                        if shared.set_degraded(conn_id, conn.degraded_reason()) {
                            shared.publish_status().await;
                        }
                        continue;
                    }
                    if !conn.within_rate(limits.max_messages_per_sec) {
                        shared.bump(|d| d.rate_limited += 1);
                        close = Some(close_frame(CloseCode::Policy, "rate limit"));
                        break;
                    }
                    match conn.handle_message(msg, &limits).await {
                        Ok(()) => {}
                        Err(frame) => { close = Some(frame); break; }
                    }
                    if shared.set_degraded(conn_id, conn.degraded_reason()) {
                        shared.publish_status().await;
                    }
                }
                out = out_rx.recv() => {
                    let Some(m) = out else { break };
                    if sink.send(m).await.is_err() { break; }
                }
                _ = ping.tick() => {
                    let silent = last_pong.elapsed();
                    if silent >= limits.pong_close_after {
                        close = Some(close_frame(CloseCode::Away, "heartbeat timeout"));
                        break;
                    }
                    let reason = if silent >= limits.pong_degraded_after { Some("heartbeat_timeout") } else { conn.degraded_reason() };
                    if shared.set_degraded(conn_id, reason) {
                        shared.publish_status().await;
                    }
                    if sink.send(Message::Ping(Vec::new().into())).await.is_err() { break; }
                }
                _ = stop.changed() => {
                    close = Some(close_frame(CloseCode::Away, "adapter stopped"));
                    break;
                }
            }
        }
    }

    // Unregister first: from here on `send` fails at once instead of queueing a command that
    // nobody will write (which would only surface as a timeout).
    shared.conns.lock().unwrap().remove(&conn_id);
    out_rx.close();
    shared.pending.lock().unwrap().retain(|_, (c, _, _)| *c != conn_id);

    if let Some(frame) = close {
        let _ = sink.send(Message::Close(Some(frame))).await;
    }
    let _ = sink.close().await;

    for player_id in conn.players.keys() {
        let _ = shared.events.send(ProviderEvent::SourceRemoved(SourceKey::wnp(conn_id, *player_id))).await;
    }
    shared.publish_status().await;
}

fn close_frame(code: CloseCode, reason: &str) -> CloseFrame {
    CloseFrame { code, reason: reason.to_string().into() }
}

struct Conn {
    shared: Arc<Shared>,
    id: u64,
    browser: Option<String>,
    trusted: bool,
    players: HashMap<i64, WnpPlayer>,
    pending_covers: HashMap<i64, Cover>,
    consecutive_parse_failures: u32,
    rate_window: Instant,
    rate_count: u32,
}

impl Conn {
    fn within_rate(&mut self, max_per_sec: u32) -> bool {
        if self.rate_window.elapsed() >= Duration::from_secs(1) {
            self.rate_window = Instant::now();
            self.rate_count = 0;
        }
        self.rate_count += 1;
        self.rate_count <= max_per_sec
    }

    fn degraded_reason(&self) -> Option<&'static str> {
        (self.consecutive_parse_failures >= self.shared.cfg.limits.parse_failures_degraded)
            .then_some("protocol_mismatch")
    }

    fn key(&self, player_id: i64) -> SourceKey {
        SourceKey::wnp(self.id, player_id)
    }

    async fn emit_player(&self, player_id: i64) {
        let Some(p) = self.players.get(&player_id) else { return };
        let info = p.source_info(self.key(player_id), self.browser.clone(), self.trusted);
        let _ = self.shared.events.send(ProviderEvent::SourceUpserted { info, media: p.to_media() }).await;
        let n = self.players.len();
        if let Some(c) = self.shared.conns.lock().unwrap().get_mut(&self.id) {
            c.diag.players = n;
        }
    }

    async fn handle_message(&mut self, msg: Message, limits: &Limits) -> Result<(), CloseFrame> {
        match msg {
            Message::Text(text) => {
                if text.len() > limits.max_text_bytes {
                    self.shared.bump(|d| d.oversized_messages += 1);
                    return Err(close_frame(CloseCode::Size, "text message too big"));
                }
                match protocol::parse_text(&text) {
                    Ok(incoming) => {
                        self.consecutive_parse_failures = 0;
                        self.handle_incoming(incoming, limits).await;
                    }
                    Err(_) => {
                        self.consecutive_parse_failures += 1;
                        self.shared.bump(|d| d.parse_errors += 1);
                        if self.consecutive_parse_failures >= limits.parse_failures_close {
                            return Err(close_frame(CloseCode::Protocol, "too many invalid messages"));
                        }
                    }
                }
            }
            Message::Binary(bin) => self.handle_cover(&bin, limits).await,
            Message::Close(_) => return Err(close_frame(CloseCode::Normal, "bye")),
            Message::Ping(_) | Message::Pong(_) | Message::Frame(_) => {}
        }
        Ok(())
    }

    async fn handle_incoming(&mut self, incoming: Incoming, limits: &Limits) {
        match incoming {
            Incoming::PlayerAdded { id, patch } => {
                if !self.players.contains_key(&id) && self.players.len() >= limits.max_players_per_connection {
                    self.shared.bump(|d| d.unknown_players += 1);
                    return;
                }
                let mut p = WnpPlayer::default();
                p.apply(patch);
                p.cover = self.pending_covers.remove(&id);
                self.players.insert(id, p);
                self.emit_player(id).await;
            }
            Incoming::PlayerUpdated { id, patch } => match self.players.get_mut(&id) {
                Some(p) => {
                    p.apply(patch);
                    self.emit_player(id).await;
                }
                None => self.shared.bump(|d| d.unknown_players += 1),
            },
            Incoming::PlayerRemoved { id } => {
                self.pending_covers.remove(&id);
                if self.players.remove(&id).is_some() {
                    let _ = self.shared.events.send(ProviderEvent::SourceRemoved(self.key(id))).await;
                    let n = self.players.len();
                    if let Some(c) = self.shared.conns.lock().unwrap().get_mut(&self.id) {
                        c.diag.players = n;
                    }
                }
            }
            Incoming::EventResult { event_id, succeeded } => {
                let entry = self.shared.pending.lock().unwrap().remove(&event_id);
                match entry {
                    Some((conn, request_id, _)) if conn == self.id => {
                        let _ = self.shared.events.send(ProviderEvent::CommandAck { request_id, ok: succeeded }).await;
                    }
                    Some(other) => {
                        // Result for another connection's event: put it back, ignore.
                        self.shared.pending.lock().unwrap().insert(event_id, other);
                    }
                    None => {}
                }
            }
            Incoming::UseDesktopPlayers(on) => self.shared.bump(|d| d.use_desktop_players = Some(on)),
        }
    }

    async fn handle_cover(&mut self, bin: &[u8], limits: &Limits) {
        let Ok((id, png)) = protocol::parse_cover(bin) else {
            self.shared.bump(|d| d.invalid_covers += 1);
            return;
        };
        // Drop the cover, never the connection: the extension would reconnect and resend the
        // same cover, looping once per second (real device, R11).
        if png.len() > limits.max_cover_bytes {
            self.shared.bump(|d| d.oversized_covers += 1);
            return;
        }
        if !protocol::is_png(png) {
            self.shared.bump(|d| d.invalid_covers += 1);
            return;
        }
        self.shared.bump(|d| d.accepted_covers += 1);
        let cover = Cover { hash: fnv1a(png), len: png.len(), png: Arc::new(png.to_vec()) };
        if let Some(p) = self.players.get_mut(&id) {
            p.cover = Some(cover);
            self.emit_player(id).await;
        } else if self.pending_covers.len() < limits.max_players_per_connection {
            // Covers may arrive before the PLAYER_ADDED message.
            self.pending_covers.insert(id, cover);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn source_keys_round_trip() {
        assert_eq!(parse_source_key(&SourceKey::wnp(3, 17)), Some((3, 17)));
        assert_eq!(parse_source_key(&SourceKey("gsmtc:x".into())), None);
        assert_eq!(parse_source_key(&SourceKey("wnp:a:1".into())), None);
    }

    #[test]
    fn wire_mapping() {
        assert_eq!(
            to_wire_event(WireCommand::SetState { state: TargetState::Paused }),
            WireEvent::SetState(WnpState::Paused)
        );
        assert_eq!(to_wire_event(WireCommand::Previous), WireEvent::SkipPrevious);
    }
}
