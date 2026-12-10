//! Command lifecycle (PRD §4.5):
//! `Pending -> Accepted (provider ack) -> Confirmed (correlated state change)`,
//! or `Failed` / `Timeout`. An ack alone never confirms a state-changing command.

use serde::Serialize;

use crate::model::{CommandKind, Millis, Playback, RequestId, SourceKey, SourceSnapshot, TargetState, WireCommand};
use crate::track::TrackId;

/// PRD §6: give clear feedback after 3s.
pub const COMMAND_TIMEOUT_MS: Millis = 3_000;
/// After a timeout we keep watching this long, only to flag "late confirmation" in diagnostics.
pub const LATE_CONFIRM_WINDOW_MS: Millis = 10_000;
/// "Back to the start of the track" threshold used by next/previous confirmation.
pub const RESTART_THRESHOLD_S: u32 = 3;
pub const SEEK_TOLERANCE_S: u32 = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RejectReason {
    NotConnected,
    ConnectionDegraded,
    NoSource,
    AmbiguousSource,
    StaleGeneration,
    SourceNotAllowed,
    Unsupported,
    Busy,
    StateUnknown,
    InvalidArgument,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FailReason {
    /// The provider/page reported the call failed.
    ProviderFailed,
    /// The source disappeared or the selection changed while the command was in flight.
    SourceChanged,
    /// Could not hand the command to the provider (e.g. connection already closed).
    SendFailed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case", tag = "status")]
pub enum CommandStatus {
    Rejected {
        reason: RejectReason,
    },
    Pending,
    Accepted,
    /// `noop`: the source was already in the requested state when the command was sent.
    Confirmed {
        noop: bool,
    },
    Failed {
        reason: FailReason,
    },
    /// Not confirmed in time. The outcome is unknown, not necessarily failed.
    Timeout,
}

impl CommandStatus {
    pub fn is_final(&self) -> bool {
        !matches!(self, CommandStatus::Pending | CommandStatus::Accepted)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CommandRecord {
    pub request_id: RequestId,
    pub kind: CommandKind,
    pub wire: Option<WireCommand>,
    pub source: Option<SourceKey>,
    pub generation: u64,
    pub status: CommandStatus,
    pub requested_at: Millis,
    pub accepted_at: Option<Millis>,
    pub finished_at: Option<Millis>,
    /// Set when a matching state change arrived after the command had already timed out.
    pub late_confirmed_at: Option<Millis>,
}

impl CommandRecord {
    pub fn rejected(
        request_id: RequestId,
        kind: CommandKind,
        generation: u64,
        reason: RejectReason,
        now: Millis,
    ) -> Self {
        CommandRecord {
            request_id,
            kind,
            wire: None,
            source: None,
            generation,
            status: CommandStatus::Rejected { reason },
            requested_at: now,
            accepted_at: None,
            finished_at: Some(now),
            late_confirmed_at: None,
        }
    }
}

/// State of the source when the command was dispatched.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Baseline {
    pub playback: Playback,
    pub track: Option<TrackId>,
    pub position_s: Option<u32>,
    pub observed_at: Millis,
}

impl Baseline {
    pub fn of(snap: &SourceSnapshot) -> Self {
        Baseline {
            playback: snap.media.playback,
            track: snap.track,
            position_s: snap.media.position_s,
            observed_at: snap.observed_at,
        }
    }
}

#[derive(Debug, Clone)]
struct InFlight {
    record: CommandRecord,
    baseline: Baseline,
}

fn target_playback(t: TargetState) -> Playback {
    match t {
        TargetState::Playing => Playback::Playing,
        TargetState::Paused => Playback::Paused,
    }
}

/// Whether the source state already matches what the command asks for (used for "noop").
fn already_satisfied(wire: WireCommand, baseline: &Baseline) -> bool {
    match wire {
        WireCommand::SetState { state } => baseline.playback == target_playback(state),
        WireCommand::SetPosition { position_s } => {
            baseline.position_s.is_some_and(|p| p.abs_diff(position_s) <= SEEK_TOLERANCE_S)
        }
        WireCommand::Next | WireCommand::Previous => false,
    }
}

/// Whether `snap` (observed after dispatch) shows the effect of `wire`.
fn shows_effect(wire: WireCommand, baseline: &Baseline, snap: &SourceSnapshot, dispatched_at: Millis) -> bool {
    match wire {
        WireCommand::SetState { state } => snap.media.playback == target_playback(state),
        WireCommand::Next | WireCommand::Previous => {
            let track_changed = snap.track.is_some() && snap.track != baseline.track;
            // Same track id but back at the start: the same song queued twice, or "previous"
            // restarting the first track (WNP seeks to 0 before skipping back).
            let restarted = snap.track == baseline.track
                && baseline.position_s.is_some_and(|p| p > RESTART_THRESHOLD_S)
                && snap.media.position_s.is_some_and(|p| p <= RESTART_THRESHOLD_S);
            track_changed || restarted
        }
        WireCommand::SetPosition { position_s } => {
            let Some(pos) = snap.media.position_s else { return false };
            let elapsed_s = if snap.media.playback == Playback::Playing {
                u32::try_from(snap.observed_at.saturating_sub(dispatched_at) / 1000).unwrap_or(u32::MAX)
            } else {
                0
            };
            pos.abs_diff(position_s.saturating_add(elapsed_s)) <= SEEK_TOLERANCE_S
        }
    }
}

#[derive(Debug, Default)]
pub struct CommandTracker {
    next_id: u64,
    in_flight: Option<InFlight>,
    timed_out: Vec<InFlight>,
}

impl CommandTracker {
    pub fn next_request_id(&mut self) -> RequestId {
        self.next_id += 1;
        RequestId(self.next_id)
    }

    pub fn in_flight(&self) -> Option<&CommandRecord> {
        self.in_flight.as_ref().map(|f| &f.record)
    }

    pub fn start(&mut self, record: CommandRecord, baseline: Baseline) {
        debug_assert!(self.in_flight.is_none(), "one command in flight at a time");
        self.in_flight = Some(InFlight { record, baseline });
    }

    fn finish(&mut self, status: CommandStatus, now: Millis) -> Option<CommandRecord> {
        let mut f = self.in_flight.take()?;
        f.record.status = status;
        f.record.finished_at = Some(now);
        let record = f.record.clone();
        if status == CommandStatus::Timeout {
            self.timed_out.push(f);
        }
        Some(record)
    }

    /// Provider acknowledgement. `current` is the latest snapshot of the command's source.
    pub fn on_ack(
        &mut self,
        request_id: RequestId,
        ok: bool,
        current: Option<&SourceSnapshot>,
        now: Millis,
    ) -> Option<CommandRecord> {
        let f = self.in_flight.as_mut().filter(|f| f.record.request_id == request_id)?;
        if !ok {
            return self.finish(CommandStatus::Failed { reason: FailReason::ProviderFailed }, now);
        }
        f.record.accepted_at = Some(now);
        f.record.status = CommandStatus::Accepted;
        let wire = f.record.wire?;
        if already_satisfied(wire, &f.baseline) {
            // The page executed the call and the state already matched: nothing to wait for.
            let still = current.is_none_or(|s| shows_effect(wire, &f.baseline, s, f.record.requested_at));
            if still {
                return self.finish(CommandStatus::Confirmed { noop: true }, now);
            }
        }
        Some(f.record.clone())
    }

    /// A new snapshot of `snap.info.key` arrived. Returns records that changed.
    pub fn on_source_update(&mut self, snap: &SourceSnapshot, now: Millis) -> Vec<CommandRecord> {
        let mut changed = Vec::new();

        if let Some(f) = self.in_flight.as_ref() {
            if f.record.source.as_ref() == Some(&snap.info.key) {
                if let Some(wire) = f.record.wire {
                    let noop = already_satisfied(wire, &f.baseline);
                    // A noop command is confirmed only through its ack (see `on_ack`).
                    if !noop && shows_effect(wire, &f.baseline, snap, f.record.requested_at) {
                        changed.extend(self.finish(CommandStatus::Confirmed { noop: false }, now));
                    }
                }
            }
        }

        let mut i = 0;
        while i < self.timed_out.len() {
            let f = &self.timed_out[i];
            let matches = f.record.source.as_ref() == Some(&snap.info.key)
                && f.record.wire.is_some_and(|w| shows_effect(w, &f.baseline, snap, f.record.requested_at));
            if matches {
                let mut f = self.timed_out.remove(i);
                f.record.late_confirmed_at = Some(now);
                changed.push(f.record);
            } else {
                i += 1;
            }
        }
        changed
    }

    /// The source disappeared or the selection/generation changed.
    pub fn on_source_changed(&mut self, now: Millis) -> Option<CommandRecord> {
        self.timed_out.clear();
        self.finish(CommandStatus::Failed { reason: FailReason::SourceChanged }, now)
    }

    pub fn on_send_failed(&mut self, request_id: RequestId, now: Millis) -> Option<CommandRecord> {
        if self.in_flight.as_ref()?.record.request_id != request_id {
            return None;
        }
        self.finish(CommandStatus::Failed { reason: FailReason::SendFailed }, now)
    }

    pub fn tick(&mut self, now: Millis) -> Option<CommandRecord> {
        self.timed_out.retain(|f| now.saturating_sub(f.record.finished_at.unwrap_or(now)) < LATE_CONFIRM_WINDOW_MS);
        let f = self.in_flight.as_ref()?;
        if now.saturating_sub(f.record.requested_at) >= COMMAND_TIMEOUT_MS {
            return self.finish(CommandStatus::Timeout, now);
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{MediaState, Platform, ProviderKind, SourceInfo};

    fn snap(title: &str, playback: Playback, pos: u32, at: Millis) -> SourceSnapshot {
        let media = MediaState {
            title: Some(title.into()),
            artist: Some("Artist".into()),
            playback,
            position_s: Some(pos),
            duration_s: Some(240),
            ..MediaState::default()
        };
        SourceSnapshot {
            track: TrackId::derive(&media),
            info: SourceInfo {
                key: SourceKey("s".into()),
                provider: ProviderKind::Wnp,
                name: "Apple Music".into(),
                platform: Platform::Web,
                browser: None,
                origin_trusted: true,
            },
            media,
            observed_at: at,
        }
    }

    fn start(
        t: &mut CommandTracker,
        kind: CommandKind,
        wire: WireCommand,
        base: &SourceSnapshot,
        now: Millis,
    ) -> RequestId {
        let id = t.next_request_id();
        t.start(
            CommandRecord {
                request_id: id,
                kind,
                wire: Some(wire),
                source: Some(base.info.key.clone()),
                generation: 1,
                status: CommandStatus::Pending,
                requested_at: now,
                accepted_at: None,
                finished_at: None,
                late_confirmed_at: None,
            },
            Baseline::of(base),
        );
        id
    }

    const PLAY: WireCommand = WireCommand::SetState { state: TargetState::Playing };
    const PAUSE: WireCommand = WireCommand::SetState { state: TargetState::Paused };

    #[test]
    fn ack_alone_does_not_confirm() {
        let mut t = CommandTracker::default();
        let base = snap("A", Playback::Paused, 10, 0);
        let id = start(&mut t, CommandKind::Play, PLAY, &base, 0);
        let r = t.on_ack(id, true, Some(&base), 50).unwrap();
        assert_eq!(r.status, CommandStatus::Accepted);
        assert!(t.in_flight().is_some());
        let r = t.on_source_update(&snap("A", Playback::Playing, 10, 120), 120);
        assert_eq!(r[0].status, CommandStatus::Confirmed { noop: false });
        assert_eq!(r[0].accepted_at, Some(50));
        assert!(t.in_flight().is_none());
    }

    #[test]
    fn state_change_before_ack_confirms() {
        let mut t = CommandTracker::default();
        let base = snap("A", Playback::Playing, 10, 0);
        let id = start(&mut t, CommandKind::Pause, PAUSE, &base, 0);
        let r = t.on_source_update(&snap("A", Playback::Paused, 10, 80), 80);
        assert_eq!(r[0].status, CommandStatus::Confirmed { noop: false });
        // A late ack for a finished command is ignored.
        assert!(t.on_ack(id, true, None, 100).is_none());
    }

    #[test]
    fn noop_requires_ack() {
        let mut t = CommandTracker::default();
        let base = snap("A", Playback::Playing, 10, 0);
        let id = start(&mut t, CommandKind::Play, PLAY, &base, 0);
        // Position updates while already playing do not confirm by themselves.
        assert!(t.on_source_update(&snap("A", Playback::Playing, 11, 900), 900).is_empty());
        let r = t.on_ack(id, true, Some(&snap("A", Playback::Playing, 11, 900)), 950).unwrap();
        assert_eq!(r.status, CommandStatus::Confirmed { noop: true });
    }

    #[test]
    fn failed_ack_fails() {
        let mut t = CommandTracker::default();
        let base = snap("A", Playback::Paused, 10, 0);
        let id = start(&mut t, CommandKind::Play, PLAY, &base, 0);
        let r = t.on_ack(id, false, Some(&base), 30).unwrap();
        assert_eq!(r.status, CommandStatus::Failed { reason: FailReason::ProviderFailed });
    }

    #[test]
    fn next_confirms_on_track_change() {
        let mut t = CommandTracker::default();
        let base = snap("A", Playback::Playing, 100, 0);
        let id = start(&mut t, CommandKind::Next, WireCommand::Next, &base, 0);
        t.on_ack(id, true, Some(&base), 20);
        assert!(t.on_source_update(&snap("A", Playback::Playing, 101, 500), 500).is_empty());
        let r = t.on_source_update(&snap("B", Playback::Playing, 0, 900), 900);
        assert_eq!(r[0].status, CommandStatus::Confirmed { noop: false });
    }

    #[test]
    fn next_on_same_song_confirms_on_restart() {
        let mut t = CommandTracker::default();
        let base = snap("A", Playback::Playing, 100, 0);
        start(&mut t, CommandKind::Next, WireCommand::Next, &base, 0);
        let r = t.on_source_update(&snap("A", Playback::Playing, 1, 700), 700);
        assert_eq!(r[0].status, CommandStatus::Confirmed { noop: false });
    }

    #[test]
    fn previous_at_track_start_waits_for_track_change() {
        let mut t = CommandTracker::default();
        let base = snap("B", Playback::Playing, 2, 0);
        start(&mut t, CommandKind::Previous, WireCommand::Previous, &base, 0);
        // Still near the start of the same track: not evidence of anything.
        assert!(t.on_source_update(&snap("B", Playback::Playing, 0, 300), 300).is_empty());
        let r = t.on_source_update(&snap("A", Playback::Playing, 0, 600), 600);
        assert_eq!(r[0].status, CommandStatus::Confirmed { noop: false });
    }

    #[test]
    fn seek_confirms_with_elapsed_compensation() {
        let mut t = CommandTracker::default();
        let base = snap("A", Playback::Playing, 10, 0);
        start(&mut t, CommandKind::Seek { position_s: 120 }, WireCommand::SetPosition { position_s: 120 }, &base, 0);
        // 2s later while playing: 122 is the expected position.
        assert!(t.on_source_update(&snap("A", Playback::Playing, 11, 1000), 1000).is_empty());
        let r = t.on_source_update(&snap("A", Playback::Playing, 122, 2000), 2000);
        assert_eq!(r[0].status, CommandStatus::Confirmed { noop: false });
    }

    #[test]
    fn timeout_then_late_confirmation_is_recorded() {
        let mut t = CommandTracker::default();
        let base = snap("A", Playback::Paused, 10, 0);
        start(&mut t, CommandKind::Play, PLAY, &base, 0);
        assert!(t.tick(2_999).is_none());
        let r = t.tick(3_000).unwrap();
        assert_eq!(r.status, CommandStatus::Timeout);
        let r = t.on_source_update(&snap("A", Playback::Playing, 10, 4_000), 4_000);
        assert_eq!(r[0].status, CommandStatus::Timeout, "status stays timeout");
        assert_eq!(r[0].late_confirmed_at, Some(4_000));
    }

    #[test]
    fn late_window_expires() {
        let mut t = CommandTracker::default();
        let base = snap("A", Playback::Paused, 10, 0);
        start(&mut t, CommandKind::Play, PLAY, &base, 0);
        t.tick(3_000);
        t.tick(3_000 + LATE_CONFIRM_WINDOW_MS);
        assert!(t.on_source_update(&snap("A", Playback::Playing, 10, 20_000), 20_000).is_empty());
    }

    #[test]
    fn source_change_fails_in_flight_command() {
        let mut t = CommandTracker::default();
        let base = snap("A", Playback::Paused, 10, 0);
        start(&mut t, CommandKind::Play, PLAY, &base, 0);
        let r = t.on_source_changed(100).unwrap();
        assert_eq!(r.status, CommandStatus::Failed { reason: FailReason::SourceChanged });
        assert!(t.in_flight().is_none());
    }

    #[test]
    fn updates_from_other_sources_are_ignored() {
        let mut t = CommandTracker::default();
        let base = snap("A", Playback::Paused, 10, 0);
        start(&mut t, CommandKind::Play, PLAY, &base, 0);
        let mut other = snap("A", Playback::Playing, 10, 100);
        other.info.key = SourceKey("other".into());
        assert!(t.on_source_update(&other, 100).is_empty());
    }
}
