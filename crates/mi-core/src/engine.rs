//! The single source of truth: merges provider events, selects the source, validates and
//! tracks commands, and produces `AppSnapshot`s. Pure and synchronous; time is passed in.

use std::collections::BTreeMap;

use serde::Serialize;

use crate::command::{Baseline, CommandRecord, CommandStatus, CommandTracker, RejectReason};
use crate::model::{
    CommandKind, Connection, ConnectionStatus, Millis, Platform, Playback, ProviderEvent, RequestId, SourceInfo,
    SourceKey, SourceSnapshot, TargetState, WireCommand,
};
use crate::selection::{auto_select, rule_for_manual_choice, Candidate, Selection, SelectionPolicy, SelectionRule};
use crate::track::TrackId;

/// PRD §4.4: a vanished source's last state may be shown, clearly marked stale, for a short time.
pub const LAST_KNOWN_RETENTION_MS: Millis = 30_000;
/// After an automatic selection, keep re-evaluating for this long. The extension reports its
/// players one message at a time on connect, so the first one to arrive must not win by default.
pub const SELECTION_SETTLE_MS: Millis = 1_500;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SourceSummary {
    pub key: SourceKey,
    pub name: String,
    pub browser: Option<String>,
    pub platform: Platform,
    pub origin_trusted: bool,
    pub target: bool,
    pub controllable: bool,
    pub playback: Playback,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AppSnapshot {
    pub generation: u64,
    pub revision: u64,
    pub connection: ConnectionStatus,
    pub selection: Selection,
    pub current: Option<SourceSnapshot>,
    /// Last state of the previously selected source after it vanished. Always stale.
    pub last_known: Option<SourceSnapshot>,
    /// The data on screen may not reflect the page right now.
    pub stale: bool,
    pub sources: Vec<SourceSummary>,
    pub last_command: Option<CommandRecord>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Effect {
    /// Persist this rule (the user chose a source manually).
    RuleChanged(SelectionRule),
    Command(CommandRecord),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommandTarget {
    /// Whatever is selected now (hotkeys).
    Current,
    /// What the UI rendered; rejected if the selection moved on since.
    Exact { source: SourceKey, generation: u64 },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dispatch {
    pub request_id: RequestId,
    pub source: SourceKey,
    pub wire: WireCommand,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum SelectError {
    #[error("unknown source")]
    UnknownSource,
    #[error("source is not allowed to be controlled")]
    NotAllowed,
}

pub struct Engine {
    rule: SelectionRule,
    policy: SelectionPolicy,
    sources: BTreeMap<SourceKey, SourceSnapshot>,
    selection: Selection,
    connection: ConnectionStatus,
    generation: u64,
    revision: u64,
    last_known: Option<(SourceSnapshot, Millis)>,
    /// When the current automatic selection was made (None for manual selections).
    auto_selected_at: Option<Millis>,
    /// Rule-matching sources when the current automatic selection was made. During the settle
    /// window we only re-evaluate if this set changes, so playback changes (including the user's
    /// own play/pause) cannot flip a fresh selection.
    auto_selected_among: Vec<SourceKey>,
    tracker: CommandTracker,
    last_command: Option<CommandRecord>,
}

impl Engine {
    pub fn new(rule: SelectionRule, policy: SelectionPolicy) -> Self {
        Engine {
            rule,
            policy,
            sources: BTreeMap::new(),
            selection: Selection::None,
            connection: ConnectionStatus::new(Connection::Disconnected),
            generation: 0,
            revision: 0,
            last_known: None,
            auto_selected_at: None,
            auto_selected_among: Vec::new(),
            tracker: CommandTracker::default(),
            last_command: None,
        }
    }

    pub fn rule(&self) -> &SelectionRule {
        &self.rule
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn last_command(&self) -> Option<&CommandRecord> {
        self.last_command.as_ref()
    }

    pub fn snapshot(&self) -> AppSnapshot {
        let current = self.selection.selected_key().and_then(|k| self.sources.get(k)).cloned();
        let last_known = self.last_known.as_ref().map(|(s, _)| s.clone());
        let stale = match &current {
            Some(_) => self.connection.state != Connection::Connected,
            None => last_known.is_some(),
        };
        AppSnapshot {
            generation: self.generation,
            revision: self.revision,
            connection: self.connection.clone(),
            selection: self.selection.clone(),
            current,
            last_known,
            stale,
            sources: self
                .sources
                .values()
                .map(|s| SourceSummary {
                    key: s.info.key.clone(),
                    name: s.info.name.clone(),
                    browser: s.info.browser.clone(),
                    platform: s.info.platform,
                    origin_trusted: s.info.origin_trusted,
                    target: s.info.is_target(),
                    controllable: self.policy.is_controllable(&s.info),
                    playback: s.media.playback,
                })
                .collect(),
            last_command: self.last_command.clone(),
        }
    }

    fn bump(&mut self) {
        self.revision += 1;
    }

    fn record(&mut self, r: CommandRecord, effects: &mut Vec<Effect>) {
        self.last_command = Some(r.clone());
        effects.push(Effect::Command(r));
    }

    pub fn apply(&mut self, event: ProviderEvent, now: Millis) -> Vec<Effect> {
        let mut effects = Vec::new();
        match event {
            ProviderEvent::Connection(status) => {
                let lost = !matches!(status.state, Connection::Connected | Connection::Degraded);
                self.connection = status;
                if lost {
                    // Providers send removals themselves; this is a safety net so nothing lingers.
                    let keys: Vec<SourceKey> = self.sources.keys().cloned().collect();
                    for key in keys {
                        self.remove_source(&key, now);
                    }
                }
            }
            ProviderEvent::SourceUpserted { info, media } => {
                let key = info.key.clone();
                let snap = SourceSnapshot { track: TrackId::derive(&media), info, media, observed_at: now };
                if self.selection.selected_key() == Some(&key) {
                    for r in self.tracker.on_source_update(&snap, now) {
                        self.record(r, &mut effects);
                    }
                }
                self.sources.insert(key, snap);
            }
            ProviderEvent::SourceRemoved(key) => self.remove_source(&key, now),
            ProviderEvent::CommandAck { request_id, ok } => {
                let current = self.selection.selected_key().and_then(|k| self.sources.get(k)).cloned();
                if let Some(r) = self.tracker.on_ack(request_id, ok, current.as_ref(), now) {
                    self.record(r, &mut effects);
                }
            }
        }
        self.reselect(now, &mut effects);
        self.bump();
        effects
    }

    fn remove_source(&mut self, key: &SourceKey, now: Millis) {
        if let Some(snap) = self.sources.remove(key) {
            if self.selection.selected_key() == Some(key) {
                self.last_known = Some((snap, now));
            }
        }
    }

    /// Keep the current selection while it exists and is controllable (and, for an automatic
    /// selection, once it has settled); otherwise apply the rule.
    fn reselect(&mut self, now: Millis, effects: &mut Vec<Effect>) {
        if let Some(key) = self.selection.selected_key() {
            let valid = self.sources.get(key).is_some_and(|s| self.policy.is_controllable(&s.info));
            let settling = self.auto_selected_at.is_some_and(|at| now.saturating_sub(at) < SELECTION_SETTLE_MS);
            if valid && !(settling && self.candidate_keys() != self.auto_selected_among) {
                return;
            }
        }
        let next = auto_select(
            &self.rule,
            &self.policy,
            self.sources.values().map(|s| Candidate { info: &s.info, playing: s.media.playback == Playback::Playing }),
        );
        if next == self.selection {
            // Same outcome with the current candidates: remember them, so only a further
            // change of the candidate set re-opens the question during the settle window.
            if matches!(next, Selection::Selected { manual: false, .. }) {
                self.auto_selected_among = self.candidate_keys();
            }
            return;
        }
        self.set_selection(next, now, effects);
    }

    /// Sources that match the rule and may be controlled, in key order.
    fn candidate_keys(&self) -> Vec<SourceKey> {
        self.sources
            .values()
            .filter(|s| {
                s.info.provider == self.rule.provider
                    && s.info.name == self.rule.name
                    && self.policy.is_controllable(&s.info)
            })
            .map(|s| s.info.key.clone())
            .collect()
    }

    fn set_selection(&mut self, next: Selection, now: Millis, effects: &mut Vec<Effect>) {
        let changed_key = self.selection.selected_key() != next.selected_key();
        self.auto_selected_at = match &next {
            Selection::Selected { manual: false, .. } if changed_key => Some(now),
            Selection::Selected { manual: false, .. } => self.auto_selected_at,
            _ => None,
        };
        if matches!(next, Selection::Selected { manual: false, .. }) {
            self.auto_selected_among = self.candidate_keys();
        }
        self.selection = next;
        if changed_key {
            self.generation += 1;
            if let Some(r) = self.tracker.on_source_changed(now) {
                self.record(r, effects);
            }
            if self.selection.selected_key().is_some() {
                self.last_known = None;
            }
        }
    }

    /// Explicit user choice (F02). Persists a rule for the next session (US-05).
    pub fn select(&mut self, key: &SourceKey, now: Millis) -> Result<Vec<Effect>, SelectError> {
        let info = self.sources.get(key).map(|s| s.info.clone()).ok_or(SelectError::UnknownSource)?;
        if !self.policy.is_controllable(&info) {
            return Err(SelectError::NotAllowed);
        }
        let mut effects = Vec::new();
        self.set_selection(Selection::Selected { key: key.clone(), manual: true }, now, &mut effects);
        let rule = rule_for_manual_choice(&info);
        if rule != self.rule {
            self.rule = rule.clone();
            effects.push(Effect::RuleChanged(rule));
        }
        self.bump();
        Ok(effects)
    }

    /// Validate and register a command. On success the caller must hand `Dispatch` to the provider
    /// and call `dispatch_failed` if that fails.
    pub fn request(
        &mut self,
        target: CommandTarget,
        kind: CommandKind,
        now: Millis,
    ) -> Result<Dispatch, CommandRecord> {
        let request_id = self.tracker.next_request_id();
        match self.validate(&target, kind) {
            Err(reason) => {
                let r = CommandRecord::rejected(request_id, kind, self.generation, reason, now);
                self.last_command = Some(r.clone());
                self.bump();
                Err(r)
            }
            Ok((source, wire, baseline)) => {
                let record = CommandRecord {
                    request_id,
                    kind,
                    wire: Some(wire),
                    source: Some(source.clone()),
                    generation: self.generation,
                    status: CommandStatus::Pending,
                    requested_at: now,
                    accepted_at: None,
                    finished_at: None,
                    late_confirmed_at: None,
                };
                self.last_command = Some(record.clone());
                self.tracker.start(record, baseline);
                self.bump();
                Ok(Dispatch { request_id, source, wire })
            }
        }
    }

    fn validate(
        &self,
        target: &CommandTarget,
        kind: CommandKind,
    ) -> Result<(SourceKey, WireCommand, Baseline), RejectReason> {
        match self.connection.state {
            Connection::Connected => {}
            Connection::Degraded => return Err(RejectReason::ConnectionDegraded),
            _ => return Err(RejectReason::NotConnected),
        }
        let key = match &self.selection {
            Selection::Selected { key, .. } => key.clone(),
            Selection::Ambiguous { .. } => return Err(RejectReason::AmbiguousSource),
            Selection::None => return Err(RejectReason::NoSource),
        };
        if let CommandTarget::Exact { source, generation } = target {
            if *source != key || *generation != self.generation {
                return Err(RejectReason::StaleGeneration);
            }
        }
        let snap = self.sources.get(&key).ok_or(RejectReason::NoSource)?;
        if !self.policy.is_controllable(&snap.info) {
            return Err(RejectReason::SourceNotAllowed);
        }
        let wire = match kind {
            CommandKind::Play => WireCommand::SetState { state: TargetState::Playing },
            CommandKind::Pause => WireCommand::SetState { state: TargetState::Paused },
            // Never send a blind toggle: resolve it against fresh, known state.
            // NoMedia is WNP's STOPPED (e.g. the queue ended): resume, as the official library does.
            CommandKind::TogglePlayPause => match snap.media.playback {
                Playback::Playing => WireCommand::SetState { state: TargetState::Paused },
                Playback::Paused | Playback::NoMedia => WireCommand::SetState { state: TargetState::Playing },
                Playback::Buffering | Playback::Unknown => return Err(RejectReason::StateUnknown),
            },
            CommandKind::Next => WireCommand::Next,
            CommandKind::Previous => WireCommand::Previous,
            CommandKind::Seek { position_s } => match snap.media.duration_s {
                Some(d) if d > 0 && position_s <= d => WireCommand::SetPosition { position_s },
                _ => return Err(RejectReason::InvalidArgument),
            },
        };
        if !snap.media.capabilities.contains(&wire.required_capability()) {
            return Err(RejectReason::Unsupported);
        }
        if self.tracker.in_flight().is_some() {
            return Err(RejectReason::Busy);
        }
        Ok((key, wire, Baseline::of(snap)))
    }

    pub fn dispatch_failed(&mut self, request_id: RequestId, now: Millis) -> Vec<Effect> {
        let mut effects = Vec::new();
        if let Some(r) = self.tracker.on_send_failed(request_id, now) {
            self.record(r, &mut effects);
            self.bump();
        }
        effects
    }

    /// Timeouts and expiry of the stale cache. Call periodically (e.g. every 100 ms).
    pub fn tick(&mut self, now: Millis) -> Vec<Effect> {
        let mut effects = Vec::new();
        let mut changed = false;
        if let Some(r) = self.tracker.tick(now) {
            self.record(r, &mut effects);
            changed = true;
        }
        if self.last_known.as_ref().is_some_and(|(_, at)| now.saturating_sub(*at) >= LAST_KNOWN_RETENTION_MS) {
            self.last_known = None;
            changed = true;
        }
        if changed {
            self.bump();
        }
        effects
    }

    pub fn source_info(&self, key: &SourceKey) -> Option<&SourceInfo> {
        self.sources.get(key).map(|s| &s.info)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command::FailReason;
    use crate::model::{Capability, MediaState, ProviderKind, APPLE_MUSIC_NAME};

    fn info(key: &str, name: &str, browser: Option<&str>) -> SourceInfo {
        SourceInfo {
            key: SourceKey(key.into()),
            provider: ProviderKind::Wnp,
            name: name.into(),
            platform: Platform::Web,
            browser: browser.map(Into::into),
            origin_trusted: true,
        }
    }

    fn media(title: &str, playback: Playback) -> MediaState {
        MediaState {
            title: Some(title.into()),
            artist: Some("Artist".into()),
            playback,
            position_s: Some(30),
            duration_s: Some(200),
            capabilities: [Capability::SetState, Capability::Next, Capability::Previous, Capability::Seek].into(),
            ..MediaState::default()
        }
    }

    fn connected() -> ProviderEvent {
        ProviderEvent::Connection(ConnectionStatus { state: Connection::Connected, reason: None, clients: 1 })
    }

    fn up(key: &str, name: &str, title: &str, playback: Playback) -> ProviderEvent {
        ProviderEvent::SourceUpserted { info: info(key, name, None), media: media(title, playback) }
    }

    fn engine_with_apple() -> Engine {
        let mut e = Engine::new(SelectionRule::default(), SelectionPolicy::default());
        e.apply(connected(), 0);
        e.apply(up("am", APPLE_MUSIC_NAME, "Song A", Playback::Paused), 0);
        e
    }

    #[test]
    fn auto_selects_apple_music_and_bumps_generation() {
        let e = engine_with_apple();
        let s = e.snapshot();
        assert_eq!(s.selection, Selection::Selected { key: SourceKey("am".into()), manual: false });
        assert_eq!(s.generation, 1);
        assert!(!s.stale);
        assert_eq!(s.current.unwrap().media.title.as_deref(), Some("Song A"));
    }

    #[test]
    fn revision_is_monotonic() {
        let mut e = engine_with_apple();
        let r1 = e.revision();
        e.apply(up("am", APPLE_MUSIC_NAME, "Song A", Playback::Playing), 10);
        assert!(e.revision() > r1);
    }

    #[test]
    fn toggle_is_resolved_to_explicit_play() {
        let mut e = engine_with_apple();
        let d = e.request(CommandTarget::Current, CommandKind::TogglePlayPause, 5).unwrap();
        assert_eq!(d.wire, WireCommand::SetState { state: TargetState::Playing });
    }

    #[test]
    fn toggle_with_unknown_state_is_rejected() {
        let mut e = engine_with_apple();
        e.apply(up("am", APPLE_MUSIC_NAME, "Song A", Playback::Unknown), 1);
        let r = e.request(CommandTarget::Current, CommandKind::TogglePlayPause, 5).unwrap_err();
        assert_eq!(r.status, CommandStatus::Rejected { reason: RejectReason::StateUnknown });
    }

    #[test]
    fn commands_need_a_connection() {
        let mut e = Engine::new(SelectionRule::default(), SelectionPolicy::default());
        let r = e.request(CommandTarget::Current, CommandKind::Play, 0).unwrap_err();
        assert_eq!(r.status, CommandStatus::Rejected { reason: RejectReason::NotConnected });
    }

    #[test]
    fn degraded_connection_rejects_and_marks_stale() {
        let mut e = engine_with_apple();
        e.apply(
            ProviderEvent::Connection(ConnectionStatus {
                state: Connection::Degraded,
                reason: Some("heartbeat_timeout".into()),
                clients: 1,
            }),
            10,
        );
        assert!(e.snapshot().stale);
        assert!(e.snapshot().current.is_some(), "sources kept while degraded");
        let r = e.request(CommandTarget::Current, CommandKind::Play, 11).unwrap_err();
        assert_eq!(r.status, CommandStatus::Rejected { reason: RejectReason::ConnectionDegraded });
    }

    #[test]
    fn unsupported_capability_is_rejected() {
        let mut e = Engine::new(SelectionRule::default(), SelectionPolicy::default());
        e.apply(connected(), 0);
        let mut m = media("Song", Playback::Playing);
        m.capabilities.remove(&Capability::Next);
        e.apply(ProviderEvent::SourceUpserted { info: info("am", APPLE_MUSIC_NAME, None), media: m }, 0);
        let r = e.request(CommandTarget::Current, CommandKind::Next, 1).unwrap_err();
        assert_eq!(r.status, CommandStatus::Rejected { reason: RejectReason::Unsupported });
    }

    #[test]
    fn second_command_while_in_flight_is_busy() {
        let mut e = engine_with_apple();
        e.request(CommandTarget::Current, CommandKind::Next, 1).unwrap();
        let r = e.request(CommandTarget::Current, CommandKind::Next, 2).unwrap_err();
        assert_eq!(r.status, CommandStatus::Rejected { reason: RejectReason::Busy });
    }

    #[test]
    fn stale_generation_is_rejected() {
        let mut e = engine_with_apple();
        let g = e.snapshot().generation;
        let r = e
            .request(CommandTarget::Exact { source: SourceKey("am".into()), generation: g + 1 }, CommandKind::Play, 1)
            .unwrap_err();
        assert_eq!(r.status, CommandStatus::Rejected { reason: RejectReason::StaleGeneration });
        assert!(e
            .request(CommandTarget::Exact { source: SourceKey("am".into()), generation: g }, CommandKind::Play, 2)
            .is_ok());
    }

    #[test]
    fn full_lifecycle_play_confirmed_by_state() {
        let mut e = engine_with_apple();
        let d = e.request(CommandTarget::Current, CommandKind::Play, 100).unwrap();
        let fx = e.apply(ProviderEvent::CommandAck { request_id: d.request_id, ok: true }, 150);
        assert!(matches!(&fx[..], [Effect::Command(r)] if r.status == CommandStatus::Accepted));
        let fx = e.apply(up("am", APPLE_MUSIC_NAME, "Song A", Playback::Playing), 400);
        assert!(matches!(&fx[..], [Effect::Command(r)] if r.status == CommandStatus::Confirmed { noop: false }));
        assert_eq!(e.snapshot().last_command.unwrap().status, CommandStatus::Confirmed { noop: false });
    }

    #[test]
    fn command_times_out() {
        let mut e = engine_with_apple();
        e.request(CommandTarget::Current, CommandKind::Play, 100).unwrap();
        assert!(e.tick(3_099).is_empty());
        let fx = e.tick(3_100);
        assert!(matches!(&fx[..], [Effect::Command(r)] if r.status == CommandStatus::Timeout));
    }

    #[test]
    fn page_reload_reselects_and_fails_in_flight() {
        let mut e = engine_with_apple();
        e.request(CommandTarget::Current, CommandKind::Play, 1).unwrap();
        let g = e.snapshot().generation;
        let fx = e.apply(ProviderEvent::SourceRemoved(SourceKey("am".into())), 10);
        assert!(
            matches!(&fx[..], [Effect::Command(r)] if r.status == CommandStatus::Failed { reason: FailReason::SourceChanged })
        );
        let s = e.snapshot();
        assert_eq!(s.selection, Selection::None);
        assert!(s.stale);
        assert_eq!(s.last_known.unwrap().media.title.as_deref(), Some("Song A"));
        // Page comes back with a new player id.
        e.apply(up("am2", APPLE_MUSIC_NAME, "Song A", Playback::Paused), 20);
        let s = e.snapshot();
        assert_eq!(s.selection.selected_key(), Some(&SourceKey("am2".into())));
        assert!(s.generation > g);
        assert!(s.last_known.is_none());
        assert!(!s.stale);
    }

    #[test]
    fn last_known_expires() {
        let mut e = engine_with_apple();
        e.apply(ProviderEvent::SourceRemoved(SourceKey("am".into())), 10);
        e.tick(10 + LAST_KNOWN_RETENTION_MS);
        let s = e.snapshot();
        assert!(s.last_known.is_none());
        assert!(!s.stale);
    }

    #[test]
    fn new_source_does_not_steal_selection() {
        let mut e = engine_with_apple();
        // Once settled, a newly opened Apple Music tab (even a playing one) does not take over.
        e.apply(up("am-b", APPLE_MUSIC_NAME, "Other", Playback::Playing), SELECTION_SETTLE_MS + 5);
        assert_eq!(e.snapshot().selection.selected_key(), Some(&SourceKey("am".into())));
    }

    #[test]
    fn two_tabs_at_start_are_ambiguous_until_user_chooses() {
        let mut e = Engine::new(SelectionRule::default(), SelectionPolicy::default());
        e.apply(connected(), 0);
        e.apply(
            ProviderEvent::SourceUpserted {
                info: info("a", APPLE_MUSIC_NAME, Some("Chrome")),
                media: media("X", Playback::Paused),
            },
            0,
        );
        e.apply(
            ProviderEvent::SourceUpserted {
                info: info("b", APPLE_MUSIC_NAME, Some("Edge")),
                media: media("Y", Playback::Paused),
            },
            0,
        );
        assert!(matches!(e.snapshot().selection, Selection::Ambiguous { .. }));
        let r = e.request(CommandTarget::Current, CommandKind::Play, 1).unwrap_err();
        assert_eq!(r.status, CommandStatus::Rejected { reason: RejectReason::AmbiguousSource });

        let fx = e.select(&SourceKey("b".into()), 2).unwrap();
        assert!(fx
            .iter()
            .any(|f| matches!(f, Effect::RuleChanged(r) if r.preferred_browser.as_deref() == Some("Edge"))));
        assert_eq!(e.snapshot().selection, Selection::Selected { key: SourceKey("b".into()), manual: true });
    }

    #[test]
    fn startup_burst_prefers_the_playing_tab() {
        let mut e = Engine::new(SelectionRule::default(), SelectionPolicy::default());
        e.apply(connected(), 0);
        e.apply(up("a", APPLE_MUSIC_NAME, "X", Playback::Paused), 10);
        assert_eq!(e.snapshot().selection.selected_key(), Some(&SourceKey("a".into())));
        e.apply(up("b", APPLE_MUSIC_NAME, "Y", Playback::Playing), 20);
        assert_eq!(e.snapshot().selection.selected_key(), Some(&SourceKey("b".into())));
    }

    #[test]
    fn toggle_when_stopped_resumes() {
        let mut e = engine_with_apple();
        e.apply(up("am", APPLE_MUSIC_NAME, "Song A", Playback::NoMedia), 1);
        let d = e.request(CommandTarget::Current, CommandKind::TogglePlayPause, 5).unwrap();
        assert_eq!(d.wire, WireCommand::SetState { state: TargetState::Playing });
    }

    #[test]
    fn own_pause_during_settle_does_not_drop_the_selection() {
        let mut e = Engine::new(SelectionRule::default(), SelectionPolicy::default());
        e.apply(connected(), 0);
        e.apply(up("a", APPLE_MUSIC_NAME, "X", Playback::Playing), 10);
        e.apply(up("b", APPLE_MUSIC_NAME, "Y", Playback::Paused), 20);
        assert_eq!(e.snapshot().selection.selected_key(), Some(&SourceKey("a".into())));
        let generation = e.snapshot().generation;
        // The user pauses "a" right away: no tab is playing now, but the candidates did not change.
        e.apply(up("a", APPLE_MUSIC_NAME, "X", Playback::Paused), 30);
        let s = e.snapshot();
        assert_eq!(s.selection, Selection::Selected { key: SourceKey("a".into()), manual: false });
        assert_eq!(s.generation, generation);
    }

    #[test]
    fn new_tab_during_settle_is_still_considered() {
        let mut e = Engine::new(SelectionRule::default(), SelectionPolicy::default());
        e.apply(connected(), 0);
        e.apply(up("a", APPLE_MUSIC_NAME, "X", Playback::Playing), 10);
        e.apply(up("a", APPLE_MUSIC_NAME, "X", Playback::Paused), 20);
        e.apply(up("b", APPLE_MUSIC_NAME, "Y", Playback::Playing), 30);
        assert_eq!(e.snapshot().selection.selected_key(), Some(&SourceKey("b".into())));
    }

    #[test]
    fn manual_selection_is_never_overridden_by_settling() {
        let mut e = Engine::new(SelectionRule::default(), SelectionPolicy::default());
        e.apply(connected(), 0);
        e.apply(up("a", APPLE_MUSIC_NAME, "X", Playback::Paused), 0);
        e.apply(up("b", APPLE_MUSIC_NAME, "Y", Playback::Paused), 0);
        e.select(&SourceKey("a".into()), 1).unwrap();
        e.apply(up("b", APPLE_MUSIC_NAME, "Y", Playback::Playing), 2);
        assert_eq!(e.snapshot().selection, Selection::Selected { key: SourceKey("a".into()), manual: true });
    }

    #[test]
    fn non_apple_source_cannot_be_selected_or_controlled() {
        let mut e = Engine::new(SelectionRule::default(), SelectionPolicy::default());
        e.apply(connected(), 0);
        e.apply(up("yt", "YouTube", "Video", Playback::Playing), 0);
        assert_eq!(e.snapshot().selection, Selection::None);
        assert_eq!(e.select(&SourceKey("yt".into()), 1), Err(SelectError::NotAllowed));
        let r = e.request(CommandTarget::Current, CommandKind::Pause, 2).unwrap_err();
        assert_eq!(r.status, CommandStatus::Rejected { reason: RejectReason::NoSource });
        let s = e.snapshot();
        assert_eq!(s.sources.len(), 1);
        assert!(!s.sources[0].controllable);
    }

    #[test]
    fn disconnect_drops_all_sources() {
        let mut e = engine_with_apple();
        e.apply(ProviderEvent::Connection(ConnectionStatus::new(Connection::Connecting)), 50);
        let s = e.snapshot();
        assert!(s.sources.is_empty());
        assert!(s.current.is_none());
        assert!(s.stale, "last known shown as stale");
    }

    #[test]
    fn seek_beyond_duration_is_invalid() {
        let mut e = engine_with_apple();
        let r = e.request(CommandTarget::Current, CommandKind::Seek { position_s: 9999 }, 1).unwrap_err();
        assert_eq!(r.status, CommandStatus::Rejected { reason: RejectReason::InvalidArgument });
    }
}
