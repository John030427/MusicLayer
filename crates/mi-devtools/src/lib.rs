//! DEV/TEST ONLY. A simulated WebNowPlaying browser extension that speaks rev3 to an adapter.
//!
//! It exists so the adapter and engine can be tested end to end without Windows or Apple Music.
//! It is NOT evidence that the real extension or Apple Music Web behave the same way; see
//! `docs/POC-RESULTS.md` for what has and has not been verified on real hardware.

use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tokio_tungstenite::tungstenite::Message;

pub use mi_wnp::DEFAULT_ALLOWED_ORIGIN as EXTENSION_ORIGIN;

pub const CHROME_UA: &str =
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";
pub const EDGE_UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36 Edg/131.0.0.0";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AckMode {
    Succeed,
    Fail,
    Never,
}

#[derive(Debug, Clone)]
pub struct Track {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration: u32,
}

impl Track {
    pub fn new(title: &str, artist: &str, album: &str, duration: u32) -> Self {
        Track { title: title.into(), artist: artist.into(), album: album.into(), duration }
    }
}

/// A simulated player (one browser tab).
#[derive(Debug, Clone)]
pub struct FakePlayer {
    pub name: String,
    pub tracks: Vec<Track>,
    pub index: usize,
    /// 0 playing, 1 paused, 2 stopped (WNP codes).
    pub state: u8,
    pub position: u32,
    pub volume: u32,
    pub can_set_state: bool,
    pub can_skip_previous: bool,
    pub can_skip_next: bool,
    pub can_set_position: bool,
    pub ack: AckMode,
    /// Whether executing an event actually changes the player (false = "page ignored it").
    pub apply_events: bool,
    /// Delay before the state update is sent after an event.
    pub update_delay: Duration,
}

impl FakePlayer {
    pub fn apple_music() -> Self {
        FakePlayer {
            name: "Apple Music".into(),
            tracks: vec![
                Track::new("Track One", "Artist A", "Album X", 201),
                Track::new("Track Two", "Artist B", "Album Y", 187),
                Track::new("Track Three", "Artist C", "Album Z", 245),
            ],
            index: 1,
            state: 1,
            position: 30,
            volume: 100,
            can_set_state: true,
            can_skip_previous: true,
            can_skip_next: true,
            can_set_position: true,
            ack: AckMode::Succeed,
            apply_events: true,
            update_delay: Duration::from_millis(20),
        }
    }

    pub fn named(name: &str) -> Self {
        FakePlayer { name: name.into(), ..FakePlayer::apple_music() }
    }

    fn track(&self) -> Option<&Track> {
        self.tracks.get(self.index)
    }

    /// Full field list, encoded like the extension's `makePlayerData`.
    pub fn fields(&self, id: i64) -> String {
        let t = self.track();
        let b = |v: bool| if v { "1".to_string() } else { "0".to_string() };
        let values: Vec<String> = vec![
            id.to_string(),
            self.name.clone(),
            t.map(|t| t.title.clone()).unwrap_or_default(),
            t.map(|t| t.artist.clone()).unwrap_or_default(),
            t.map(|t| t.album.clone()).unwrap_or_default(),
            String::new(),
            self.state.to_string(),
            self.position.to_string(),
            t.map(|t| t.duration).unwrap_or(0).to_string(),
            self.volume.to_string(),
            "0".into(),
            "1".into(),
            "0".into(),
            "0".into(),
            "7".into(),
            b(self.can_set_state),
            b(self.can_skip_previous),
            b(self.can_skip_next),
            b(self.can_set_position),
            "1".into(),
            "0".into(),
            "1".into(),
            "1".into(),
            "1700000000000".into(),
            "1700000000000".into(),
            "1700000000000".into(),
        ];
        let mut s = values
            .into_iter()
            .map(|v| if v.is_empty() { "\u{1}".to_string() } else { v.replace('|', "\\|") })
            .collect::<Vec<_>>()
            .join("|");
        s.push('|');
        s
    }

    /// Mirrors what the extension's Apple Music adapter does for each rev3 event.
    fn execute(&mut self, code: u32, data: u32) -> bool {
        let allowed = match code {
            0 => self.can_set_state,
            1 => self.can_skip_previous,
            2 => self.can_skip_next,
            3 => self.can_set_position,
            _ => false,
        };
        if !allowed {
            return false;
        }
        if !self.apply_events {
            return true;
        }
        match code {
            0 => self.state = if data == 2 { 0 } else { data as u8 },
            1 => {
                // The extension seeks to 0 first, then skips to the previous item.
                self.position = 0;
                if self.index > 0 {
                    self.index -= 1;
                }
            }
            2 => {
                self.index = (self.index + 1) % self.tracks.len().max(1);
                self.position = 0;
            }
            3 => self.position = data,
            _ => {}
        }
        true
    }
}

#[derive(Default)]
struct Sim {
    players: BTreeMap<i64, FakePlayer>,
    received: Vec<String>,
}

/// A connected simulated extension.
pub struct FakeExtension {
    sim: Arc<Mutex<Sim>>,
    out: mpsc::Sender<Message>,
    pub handshake: String,
}

#[derive(Debug, thiserror::Error)]
pub enum FakeError {
    #[error("websocket: {0}")]
    Ws(#[from] tokio_tungstenite::tungstenite::Error),
    #[error("no handshake from adapter")]
    NoHandshake,
}

impl FakeExtension {
    /// Connect like the real extension: `ws://127.0.0.1:<port>`, with Origin and User-Agent.
    pub async fn connect(addr: SocketAddr, origin: Option<&str>, user_agent: &str) -> Result<Self, FakeError> {
        let mut req = format!("ws://{addr}").into_client_request()?;
        if let Some(o) = origin {
            req.headers_mut().insert("Origin", HeaderValue::from_str(o).expect("valid origin header"));
        }
        req.headers_mut().insert("User-Agent", HeaderValue::from_str(user_agent).expect("valid UA"));
        let (ws, _) = tokio_tungstenite::connect_async(req).await?;
        let (mut sink, mut stream) = ws.split();

        let handshake = match tokio::time::timeout(Duration::from_secs(2), stream.next()).await {
            Ok(Some(Ok(Message::Text(t)))) => t.to_string(),
            _ => return Err(FakeError::NoHandshake),
        };
        // The extension answers a rev3 handshake with its desktop-player setting.
        sink.send(Message::text("4 1")).await?;

        let (out, mut out_rx) = mpsc::channel::<Message>(256);
        tokio::spawn(async move {
            while let Some(m) = out_rx.recv().await {
                let close = matches!(m, Message::Close(_));
                if sink.send(m).await.is_err() || close {
                    break;
                }
            }
            let _ = sink.close().await;
        });

        let sim = Arc::new(Mutex::new(Sim::default()));
        let reader_sim = sim.clone();
        let reader_out = out.clone();
        tokio::spawn(async move {
            while let Some(Ok(msg)) = stream.next().await {
                if let Message::Text(t) = msg {
                    handle_event(&reader_sim, &reader_out, t.to_string());
                }
            }
        });

        Ok(FakeExtension { sim, out, handshake })
    }

    pub async fn send_text(&self, s: impl Into<String>) {
        let _ = self.out.send(Message::text(s.into())).await;
    }

    pub async fn send_binary(&self, b: Vec<u8>) {
        let _ = self.out.send(Message::binary(b)).await;
    }

    pub async fn add_player(&self, id: i64, p: FakePlayer) {
        let fields = p.fields(id);
        self.sim.lock().unwrap().players.insert(id, p);
        self.send_text(format!("0 {id} {fields}")).await;
    }

    /// Change a player locally and send a full update.
    pub async fn update_player(&self, id: i64, f: impl FnOnce(&mut FakePlayer)) {
        let fields = {
            let mut sim = self.sim.lock().unwrap();
            let p = sim.players.get_mut(&id).expect("player exists");
            f(p);
            p.fields(id)
        };
        self.send_text(format!("1 {id} {fields}")).await;
    }

    pub async fn remove_player(&self, id: i64) {
        self.sim.lock().unwrap().players.remove(&id);
        self.send_text(format!("2 {id}")).await;
    }

    pub fn player(&self, id: i64) -> Option<FakePlayer> {
        self.sim.lock().unwrap().players.get(&id).cloned()
    }

    /// Raw command messages received from the adapter (excluding the handshake).
    pub fn received(&self) -> Vec<String> {
        self.sim.lock().unwrap().received.clone()
    }

    pub async fn close(&self) {
        let _ = self.out.send(Message::Close(None)).await;
    }
}

fn handle_event(sim: &Arc<Mutex<Sim>>, out: &mpsc::Sender<Message>, text: String) {
    let parts: Vec<&str> = text.split(' ').collect();
    let mut guard = sim.lock().unwrap();
    guard.received.push(text.clone());
    let [pid, eid, code, data] = parts[..] else { return };
    let (Ok(pid), Ok(code), Ok(data)) = (pid.parse::<i64>(), code.parse::<u32>(), data.parse::<u32>()) else {
        return;
    };
    let eid = eid.to_string();
    let Some(player) = guard.players.get_mut(&pid) else {
        // Like the extension: unknown player -> FAILED.
        let _ = out.try_send(Message::text(format!("3 {eid} 2")));
        return;
    };
    let ack = player.ack;
    let delay = player.update_delay;
    let ok = player.execute(code, data) && ack != AckMode::Fail;
    let changed = ok && player.apply_events;
    let fields = player.fields(pid);
    drop(guard);

    match ack {
        AckMode::Never => {}
        AckMode::Succeed | AckMode::Fail => {
            let _ = out.try_send(Message::text(format!("3 {eid} {}", if ok { 1 } else { 2 })));
        }
    }
    if changed {
        let out = out.clone();
        tokio::spawn(async move {
            tokio::time::sleep(delay).await;
            let _ = out.send(Message::text(format!("1 {pid} {fields}"))).await;
        });
    }
}
