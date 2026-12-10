//! What the windows render, derived from the engine snapshot. The engine stays the only source of
//! truth (PRD F12); every window receives the same `View`.

use mi_core::command::CommandStatus;
use mi_core::engine::AppSnapshot;
use mi_core::model::{Capability, CommandKind, Connection, Playback, SourceSnapshot};
use mi_core::selection::Selection;
use serde::Serialize;

/// PRD F01's diagnostic states, plus the choice between several Apple Music tabs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    /// ① The adapter could not listen (e.g. port in use).
    Error,
    /// The adapter is stopped.
    Stopped,
    /// ② Listening; no extension connected.
    Listening,
    /// ③ The extension is connected but reports no Apple Music tab.
    NoSource,
    /// Several Apple Music tabs match; the user must choose (commands are rejected meanwhile).
    ChooseSource,
    /// ④ An Apple Music tab is selected.
    Ready,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SourceRef {
    pub key: String,
    pub generation: u64,
    pub browser: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MediaView {
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    /// Cache key for the `micover` protocol; the bytes never go through IPC.
    pub cover: Option<String>,
    pub playback: Playback,
    pub position_s: Option<u32>,
    pub duration_s: Option<u32>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct Can {
    pub toggle: bool,
    pub previous: bool,
    pub next: bool,
    pub seek: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Candidate {
    pub key: String,
    pub browser: Option<String>,
    pub playback: Playback,
}

/// A controllable Apple Music tab, for switching between tabs (PRD F02).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SourceItem {
    pub key: String,
    pub browser: Option<String>,
    pub playback: Playback,
    pub current: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CommandView {
    pub id: u64,
    pub kind: CommandKind,
    pub status: CommandStatus,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct View {
    pub status: Status,
    pub connection: Connection,
    pub reason: Option<String>,
    pub port: u16,
    pub clients: usize,
    pub source: Option<SourceRef>,
    pub media: Option<MediaView>,
    /// Media is the last known state of a source that is gone or out of date: never shown as live.
    pub stale: bool,
    pub can: Can,
    pub candidates: Vec<Candidate>,
    /// Every controllable Apple Music tab, so the user can switch even when one is selected.
    pub sources: Vec<SourceItem>,
    pub last_command: Option<CommandView>,
}

impl View {
    /// The adapter never started (`reason` is e.g. `port_in_use`).
    pub fn start_failed(port: u16, reason: &str) -> View {
        View {
            status: Status::Error,
            connection: Connection::Error,
            reason: Some(reason.to_string()),
            port,
            clients: 0,
            source: None,
            media: None,
            stale: false,
            can: Can::default(),
            candidates: Vec::new(),
            sources: Vec::new(),
            last_command: None,
        }
    }

    pub fn from_snapshot(s: &AppSnapshot, port: u16) -> View {
        let status = match s.connection.state {
            Connection::Error => Status::Error,
            Connection::Disconnected => Status::Stopped,
            Connection::Connecting => Status::Listening,
            Connection::Connected | Connection::Degraded => match (&s.selection, &s.current) {
                (Selection::Ambiguous { .. }, _) => Status::ChooseSource,
                (_, Some(_)) => Status::Ready,
                _ => Status::NoSource,
            },
        };
        // The last known state is worth showing when the extension went away, not when the user
        // closed or reloaded the tab while the extension stays connected (real device E10).
        let keep_last = matches!(status, Status::Listening | Status::Stopped | Status::Error);
        let last_known = s.last_known.as_ref().filter(|_| keep_last);
        let shown: Option<&SourceSnapshot> = s.current.as_ref().or(last_known);
        let stale = match (&s.current, last_known) {
            (Some(_), _) => s.stale,
            (None, shown) => shown.is_some(),
        };
        let live = status == Status::Ready && !stale && s.connection.state == Connection::Connected;
        let can = match (live, &s.current) {
            (true, Some(c)) => {
                let has = |cap| c.media.capabilities.contains(&cap);
                Can {
                    toggle: has(Capability::SetState),
                    previous: has(Capability::Previous),
                    next: has(Capability::Next),
                    seek: has(Capability::Seek) && c.media.duration_s.is_some_and(|d| d > 0),
                }
            }
            _ => Can::default(),
        };
        let candidates = match &s.selection {
            Selection::Ambiguous { candidates } => candidates
                .iter()
                .filter_map(|k| s.sources.iter().find(|src| &src.key == k))
                .map(|src| Candidate { key: src.key.0.clone(), browser: src.browser.clone(), playback: src.playback })
                .collect(),
            _ => Vec::new(),
        };
        let current_key = s.current.as_ref().map(|c| &c.info.key);
        let sources = s
            .sources
            .iter()
            .filter(|src| src.target && src.controllable)
            .map(|src| SourceItem {
                key: src.key.0.clone(),
                browser: src.browser.clone(),
                playback: src.playback,
                current: Some(&src.key) == current_key,
            })
            .collect();
        View {
            status,
            connection: s.connection.state,
            reason: s.connection.reason.clone(),
            port,
            clients: s.connection.clients,
            source: s.current.as_ref().map(|c| SourceRef {
                key: c.info.key.0.clone(),
                generation: s.generation,
                browser: c.info.browser.clone(),
            }),
            media: shown.map(|c| MediaView {
                title: c.media.title.clone(),
                artist: c.media.artist.clone(),
                album: c.media.album.clone(),
                cover: c.media.cover.as_ref().map(|cv| format!("{:016x}", cv.hash)),
                playback: c.media.playback,
                position_s: c.media.position_s,
                duration_s: c.media.duration_s,
            }),
            stale,
            can,
            candidates,
            sources,
            last_command: s.last_command.as_ref().map(|r| CommandView {
                id: r.request_id.0,
                kind: r.kind,
                status: r.status,
            }),
        }
    }

    /// Nothing to show or control (for "hide when idle").
    pub fn is_idle(&self) -> bool {
        self.media.is_none()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mi_core::engine::Engine;
    use mi_core::model::{
        ConnectionStatus, MediaState, Platform, ProviderEvent, ProviderKind, SourceInfo, SourceKey, APPLE_MUSIC_NAME,
    };
    use mi_core::selection::{SelectionPolicy, SelectionRule};

    fn connection(state: Connection) -> ProviderEvent {
        ProviderEvent::Connection(ConnectionStatus { state, reason: None, clients: 1 })
    }

    fn tab(key: &str, browser: &str, playback: Playback) -> ProviderEvent {
        ProviderEvent::SourceUpserted {
            info: SourceInfo {
                key: SourceKey(key.into()),
                provider: ProviderKind::Wnp,
                name: APPLE_MUSIC_NAME.into(),
                platform: Platform::Web,
                browser: Some(browser.into()),
                origin_trusted: true,
            },
            media: MediaState {
                title: Some("Song".into()),
                playback,
                position_s: Some(10),
                duration_s: Some(200),
                capabilities: [Capability::SetState, Capability::Next, Capability::Previous, Capability::Seek].into(),
                ..MediaState::default()
            },
        }
    }

    fn engine() -> Engine {
        Engine::new(SelectionRule::default(), SelectionPolicy::default())
    }

    #[test]
    fn diagnostic_states_follow_prd_f01() {
        let mut e = engine();
        e.apply(connection(Connection::Connecting), 0);
        assert_eq!(View::from_snapshot(&e.snapshot(), 7391).status, Status::Listening);
        e.apply(connection(Connection::Connected), 0);
        let v = View::from_snapshot(&e.snapshot(), 7391);
        assert_eq!(v.status, Status::NoSource);
        assert!(v.is_idle());
        e.apply(tab("wnp:1:1", "Chrome", Playback::Playing), 0);
        let v = View::from_snapshot(&e.snapshot(), 7391);
        assert_eq!(v.status, Status::Ready);
        assert_eq!(v.can, Can { toggle: true, previous: true, next: true, seek: true });
        assert_eq!(v.source.as_ref().unwrap().browser.as_deref(), Some("Chrome"));
        assert_eq!(View::start_failed(7391, "port_in_use").status, Status::Error);
    }

    #[test]
    fn a_closed_tab_is_not_shown_while_the_extension_stays_connected() {
        // Real device E10: closing the last Apple Music tab kept the old track on the island.
        let mut e = engine();
        e.apply(connection(Connection::Connected), 0);
        e.apply(tab("wnp:1:1", "Chrome", Playback::Playing), 0);
        e.apply(ProviderEvent::SourceRemoved(SourceKey("wnp:1:1".into())), 10);
        let v = View::from_snapshot(&e.snapshot(), 7391);
        assert_eq!(v.status, Status::NoSource);
        assert!(v.media.is_none());
        assert!(!v.stale);
        assert_eq!(v.can, Can::default());
        assert!(v.source.is_none());
        assert!(v.sources.is_empty());
    }

    #[test]
    fn the_last_state_stays_visible_but_stale_when_the_extension_disconnects() {
        let mut e = engine();
        e.apply(connection(Connection::Connected), 0);
        e.apply(tab("wnp:1:1", "Chrome", Playback::Playing), 0);
        e.apply(ProviderEvent::SourceRemoved(SourceKey("wnp:1:1".into())), 10);
        e.apply(connection(Connection::Connecting), 10);
        let v = View::from_snapshot(&e.snapshot(), 7391);
        assert_eq!(v.status, Status::Listening);
        assert!(v.stale);
        assert_eq!(v.media.as_ref().unwrap().title.as_deref(), Some("Song"));
        assert_eq!(v.can, Can::default());
    }

    #[test]
    fn degraded_connection_disables_controls() {
        let mut e = engine();
        e.apply(connection(Connection::Connected), 0);
        e.apply(tab("wnp:1:1", "Chrome", Playback::Paused), 0);
        e.apply(connection(Connection::Degraded), 10);
        let v = View::from_snapshot(&e.snapshot(), 7391);
        assert_eq!(v.status, Status::Ready);
        assert_eq!(v.can, Can::default());
    }

    #[test]
    fn a_second_tab_keeps_the_selection_but_can_be_switched_to() {
        // Real device E07: PRD F02 keeps a settled selection when another tab appears, so the
        // island must offer the switch itself.
        let mut e = engine();
        e.apply(connection(Connection::Connected), 0);
        e.apply(tab("wnp:1:1", "Chrome", Playback::Playing), 0);
        e.tick(5_000);
        e.apply(tab("wnp:1:2", "Chrome", Playback::Paused), 6_000);
        e.tick(10_000);
        let v = View::from_snapshot(&e.snapshot(), 7391);
        assert_eq!(v.status, Status::Ready);
        assert_eq!(v.source.as_ref().unwrap().key, "wnp:1:1");
        let current: Vec<_> = v.sources.iter().map(|s| (s.key.as_str(), s.current)).collect();
        assert_eq!(current.len(), 2);
        assert!(current.contains(&("wnp:1:1", true)) && current.contains(&("wnp:1:2", false)));

        e.select(&SourceKey("wnp:1:2".into()), 11_000).unwrap();
        let v = View::from_snapshot(&e.snapshot(), 7391);
        assert_eq!(v.source.as_ref().unwrap().key, "wnp:1:2");
        assert!(v.sources.iter().any(|s| s.key == "wnp:1:2" && s.current));
    }

    #[test]
    fn two_tabs_ask_the_user_to_choose() {
        let mut e = engine();
        e.apply(connection(Connection::Connected), 0);
        e.apply(tab("wnp:1:1", "Chrome", Playback::Paused), 0);
        e.apply(tab("wnp:2:1", "Edge", Playback::Paused), 0);
        // Past the 1.5 s settle window, with neither playing: ambiguous.
        e.tick(5_000);
        let v = View::from_snapshot(&e.snapshot(), 7391);
        assert_eq!(v.status, Status::ChooseSource, "{v:?}");
        let mut browsers: Vec<_> = v.candidates.iter().filter_map(|c| c.browser.clone()).collect();
        browsers.sort();
        assert_eq!(browsers, ["Chrome", "Edge"]);
        assert_eq!(v.can, Can::default());
    }
}
