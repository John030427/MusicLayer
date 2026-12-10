//! Internal domain model. This is MusicIsland's own contract, not the WNP wire format
//! (see `mi-wnp::protocol` for that).

use std::collections::BTreeSet;
use std::fmt;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::track::TrackId;

/// Source name the WNP extension reports for Apple Music Web (`sites/AppleMusic.ts`).
pub const APPLE_MUSIC_NAME: &str = "Apple Music";

/// Monotonic milliseconds supplied by the caller (tests pass fake clocks).
pub type Millis = u64;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProviderKind {
    Wnp,
}

/// Session-scoped identity of a player. Never persisted: it changes on reconnect or page reload.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct SourceKey(pub String);

impl SourceKey {
    pub fn wnp(connection_id: u64, player_id: i64) -> Self {
        SourceKey(format!("wnp:{connection_id}:{player_id}"))
    }
}

impl fmt::Display for SourceKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Platform {
    Web,
    Desktop,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceInfo {
    pub key: SourceKey,
    pub provider: ProviderKind,
    /// Player name as reported by the provider, e.g. "Apple Music".
    pub name: String,
    pub platform: Platform,
    /// Browser inferred from the handshake User-Agent ("Edge", "Chrome", ...). Inferred, not verified.
    pub browser: Option<String>,
    /// The connection's Origin was on the allowlist (i.e. it came from the official extension).
    pub origin_trusted: bool,
}

impl SourceInfo {
    /// PRD §1.1: only Apple Music web players reported over a trusted connection are targets.
    pub fn is_target(&self) -> bool {
        self.origin_trusted && self.platform == Platform::Web && self.name == APPLE_MUSIC_NAME
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Playback {
    NoMedia,
    Playing,
    Paused,
    Buffering,
    Unknown,
}

/// What a source says it can do right now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Capability {
    SetState,
    Previous,
    Next,
    Seek,
    Volume,
    Rating,
    Repeat,
    Shuffle,
}

/// PNG cover delivered by the provider. Bytes are kept in memory only.
#[derive(Clone, PartialEq, Eq, Serialize)]
pub struct Cover {
    /// FNV-1a hash of the PNG bytes, used by UIs as a cache key.
    pub hash: u64,
    pub len: usize,
    #[serde(skip)]
    pub png: Arc<Vec<u8>>,
}

impl fmt::Debug for Cover {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Cover").field("hash", &self.hash).field("len", &self.len).finish()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MediaState {
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub cover: Option<Cover>,
    pub playback: Playback,
    pub position_s: Option<u32>,
    pub duration_s: Option<u32>,
    pub volume: Option<u8>,
    pub capabilities: BTreeSet<Capability>,
    /// Provider-side timestamp of the last change (ms since epoch), if reported.
    pub provider_updated_at_ms: Option<u64>,
}

impl Default for MediaState {
    fn default() -> Self {
        MediaState {
            title: None,
            artist: None,
            album: None,
            cover: None,
            playback: Playback::Unknown,
            position_s: None,
            duration_s: None,
            volume: None,
            capabilities: BTreeSet::new(),
            provider_updated_at_ms: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SourceSnapshot {
    pub info: SourceInfo,
    pub media: MediaState,
    pub track: Option<TrackId>,
    /// Engine-local monotonic time at which this state was observed.
    pub observed_at: Millis,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Connection {
    Disconnected,
    Connecting,
    Connected,
    Degraded,
    Error,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ConnectionStatus {
    pub state: Connection,
    /// Machine-readable reason, e.g. `port_in_use`, `heartbeat_timeout`, `protocol_mismatch`.
    pub reason: Option<String>,
    pub clients: usize,
}

impl ConnectionStatus {
    pub fn new(state: Connection) -> Self {
        ConnectionStatus { state, reason: None, clients: 0 }
    }
}

/// What the user (UI, hotkey, probe) asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum CommandKind {
    Play,
    Pause,
    TogglePlayPause,
    Next,
    Previous,
    Seek { position_s: u32 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TargetState {
    Playing,
    Paused,
}

/// Explicit command sent to a provider after validation and toggle resolution.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "wire")]
pub enum WireCommand {
    SetState { state: TargetState },
    Next,
    Previous,
    SetPosition { position_s: u32 },
}

impl WireCommand {
    pub fn required_capability(&self) -> Capability {
        match self {
            WireCommand::SetState { .. } => Capability::SetState,
            WireCommand::Next => Capability::Next,
            WireCommand::Previous => Capability::Previous,
            WireCommand::SetPosition { .. } => Capability::Seek,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct RequestId(pub u64);

impl fmt::Display for RequestId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "cmd-{}", self.0)
    }
}

/// Events every provider feeds into the engine.
#[derive(Debug, Clone)]
pub enum ProviderEvent {
    Connection(ConnectionStatus),
    /// Full current state of one source (providers apply partial updates themselves).
    SourceUpserted {
        info: SourceInfo,
        media: MediaState,
    },
    SourceRemoved(SourceKey),
    /// The provider's acknowledgement for a dispatched command. `ok` only means the page
    /// executed the call without error; it is NOT a confirmation of the new state.
    CommandAck {
        request_id: RequestId,
        ok: bool,
    },
}
