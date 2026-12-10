//! Per-connection player state: applies partial updates and maps to the core model.

use std::collections::BTreeSet;

use mi_core::model::{Capability, Cover, MediaState, Platform, Playback, ProviderKind, SourceInfo, SourceKey};

use crate::protocol::{PlayerPatch, WnpState};

/// Mirrors the extension's `defaultPlayer` so partial updates start from the same baseline.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WnpPlayer {
    pub name: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub state: WnpState,
    pub position: u32,
    pub duration: u32,
    pub volume: u32,
    pub can_set_state: bool,
    pub can_skip_previous: bool,
    pub can_skip_next: bool,
    pub can_set_position: bool,
    pub can_set_volume: bool,
    pub can_set_rating: bool,
    pub can_set_repeat: bool,
    pub can_set_shuffle: bool,
    pub updated_at: u64,
    pub active_at: u64,
    pub cover: Option<Cover>,
}

impl Default for WnpPlayer {
    fn default() -> Self {
        WnpPlayer {
            name: String::new(),
            title: String::new(),
            artist: String::new(),
            album: String::new(),
            state: WnpState::Stopped,
            position: 0,
            duration: 0,
            volume: 100,
            can_set_state: false,
            can_skip_previous: false,
            can_skip_next: false,
            can_set_position: false,
            can_set_volume: false,
            can_set_rating: false,
            can_set_repeat: false,
            can_set_shuffle: false,
            updated_at: 0,
            active_at: 0,
            cover: None,
        }
    }
}

macro_rules! set {
    ($dst:expr, $src:expr) => {
        if let Some(v) = $src {
            $dst = v;
        }
    };
}

impl WnpPlayer {
    pub fn apply(&mut self, p: PlayerPatch) {
        set!(self.name, p.name);
        set!(self.title, p.title);
        set!(self.artist, p.artist);
        set!(self.album, p.album);
        set!(self.state, p.state);
        set!(self.position, p.position);
        set!(self.duration, p.duration);
        set!(self.volume, p.volume);
        set!(self.can_set_state, p.can_set_state);
        set!(self.can_skip_previous, p.can_skip_previous);
        set!(self.can_skip_next, p.can_skip_next);
        set!(self.can_set_position, p.can_set_position);
        set!(self.can_set_volume, p.can_set_volume);
        set!(self.can_set_rating, p.can_set_rating);
        set!(self.can_set_repeat, p.can_set_repeat);
        set!(self.can_set_shuffle, p.can_set_shuffle);
        set!(self.updated_at, p.updated_at);
        set!(self.active_at, p.active_at);
        // A new cover URL means the old PNG no longer applies until the new one arrives.
        if p.cover_url.is_some() {
            self.cover = None;
        }
    }

    pub fn capabilities(&self) -> BTreeSet<Capability> {
        [
            (self.can_set_state, Capability::SetState),
            (self.can_skip_previous, Capability::Previous),
            (self.can_skip_next, Capability::Next),
            (self.can_set_position, Capability::Seek),
            (self.can_set_volume, Capability::Volume),
            (self.can_set_rating, Capability::Rating),
            (self.can_set_repeat, Capability::Repeat),
            (self.can_set_shuffle, Capability::Shuffle),
        ]
        .into_iter()
        .filter_map(|(on, c)| on.then_some(c))
        .collect()
    }

    pub fn to_media(&self) -> MediaState {
        let text = |s: &str| (!s.is_empty()).then(|| s.to_string());
        let has_timeline = self.duration > 0;
        MediaState {
            title: text(&self.title),
            artist: text(&self.artist),
            album: text(&self.album),
            cover: self.cover.clone(),
            playback: match self.state {
                WnpState::Playing => Playback::Playing,
                WnpState::Paused => Playback::Paused,
                WnpState::Stopped => Playback::NoMedia,
            },
            position_s: has_timeline.then_some(self.position.min(self.duration)),
            duration_s: has_timeline.then_some(self.duration),
            volume: Some(u8::try_from(self.volume.min(100)).unwrap_or(100)),
            capabilities: self.capabilities(),
            provider_updated_at_ms: (self.updated_at > 0).then_some(self.updated_at),
        }
    }

    pub fn source_info(&self, key: SourceKey, browser: Option<String>, origin_trusted: bool) -> SourceInfo {
        SourceInfo {
            key,
            provider: ProviderKind::Wnp,
            name: self.name.clone(),
            platform: Platform::Web,
            browser,
            origin_trusted,
        }
    }
}

/// Best-effort browser name from the handshake User-Agent. Shown as "inferred" in the UI.
pub fn browser_from_user_agent(ua: &str) -> Option<String> {
    let name = if ua.contains("Edg/") {
        "Edge"
    } else if ua.contains("OPR/") {
        "Opera"
    } else if ua.contains("Firefox/") {
        "Firefox"
    } else if ua.contains("Chrome/") {
        "Chrome"
    } else {
        return None;
    };
    Some(name.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn partial_updates_accumulate() {
        let mut p = WnpPlayer::default();
        p.apply(PlayerPatch {
            name: Some("Apple Music".into()),
            title: Some("A".into()),
            state: Some(WnpState::Playing),
            duration: Some(200),
            position: Some(10),
            can_set_state: Some(true),
            can_skip_next: Some(true),
            ..PlayerPatch::default()
        });
        p.apply(PlayerPatch { position: Some(11), ..PlayerPatch::default() });
        let m = p.to_media();
        assert_eq!(m.title.as_deref(), Some("A"));
        assert_eq!(m.position_s, Some(11));
        assert_eq!(m.playback, Playback::Playing);
        assert_eq!(m.capabilities, [Capability::SetState, Capability::Next].into());
    }

    #[test]
    fn no_timeline_without_duration() {
        let mut p = WnpPlayer::default();
        p.apply(PlayerPatch { position: Some(5), ..PlayerPatch::default() });
        let m = p.to_media();
        assert_eq!(m.position_s, None);
        assert_eq!(m.duration_s, None);
        assert_eq!(m.playback, Playback::NoMedia);
        assert_eq!(m.title, None);
    }

    #[test]
    fn user_agents() {
        let edge = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36 Edg/131.0.0.0";
        let chrome = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";
        assert_eq!(browser_from_user_agent(edge).as_deref(), Some("Edge"));
        assert_eq!(browser_from_user_agent(chrome).as_deref(), Some("Chrome"));
        assert_eq!(browser_from_user_agent("curl/8"), None);
    }
}
