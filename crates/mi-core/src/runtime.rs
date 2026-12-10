//! Async wrapper around `Engine`: one task owns the engine and serializes everything.
//! Snapshots are published through a `watch` channel, so a subscriber always starts from the
//! latest value and can never miss an update between "read snapshot" and "subscribe".

use std::sync::Arc;
use std::time::Duration;

use tokio::sync::{broadcast, mpsc, oneshot, watch};
use tokio::task::JoinHandle;
use tokio::time::{interval, Instant, MissedTickBehavior};

use crate::command::CommandRecord;
use crate::engine::{AppSnapshot, CommandTarget, Effect, Engine, SelectError};
use crate::model::{CommandKind, ProviderEvent, RequestId, SourceKey, WireCommand};
use crate::selection::SelectionRule;

pub const TICK: Duration = Duration::from_millis(100);

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct SendError(pub String);

/// Hands validated commands to a provider. Must not block.
pub trait CommandSink: Send + Sync + 'static {
    fn send(&self, source: &SourceKey, request_id: RequestId, wire: WireCommand) -> Result<(), SendError>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("engine task has stopped")]
pub struct EngineGone;

enum Request {
    Command { target: CommandTarget, kind: CommandKind, reply: oneshot::Sender<CommandRecord> },
    Select { key: SourceKey, reply: oneshot::Sender<Result<(), SelectError>> },
}

#[derive(Clone)]
pub struct EngineHandle {
    tx: mpsc::Sender<Request>,
    snapshots: watch::Receiver<AppSnapshot>,
    records: broadcast::Sender<CommandRecord>,
    rules: watch::Receiver<SelectionRule>,
}

impl EngineHandle {
    pub fn snapshots(&self) -> watch::Receiver<AppSnapshot> {
        self.snapshots.clone()
    }

    /// Every command record change (pending, accepted, final, late confirmation).
    pub fn records(&self) -> broadcast::Receiver<CommandRecord> {
        self.records.subscribe()
    }

    /// Selection rule changes that should be persisted.
    pub fn rules(&self) -> watch::Receiver<SelectionRule> {
        self.rules.clone()
    }

    /// Returns the initial record: `Pending` (dispatched) or `Rejected`.
    pub async fn command(&self, target: CommandTarget, kind: CommandKind) -> Result<CommandRecord, EngineGone> {
        let (reply, rx) = oneshot::channel();
        self.tx.send(Request::Command { target, kind, reply }).await.map_err(|_| EngineGone)?;
        rx.await.map_err(|_| EngineGone)
    }

    /// Sends a command and waits for its final record (or returns the last one seen after `max_wait`).
    pub async fn command_and_wait(
        &self,
        target: CommandTarget,
        kind: CommandKind,
        max_wait: Duration,
    ) -> Result<CommandRecord, EngineGone> {
        let mut records = self.records();
        let mut last = self.command(target, kind).await?;
        let deadline = Instant::now() + max_wait;
        while !last.status.is_final() {
            match tokio::time::timeout_at(deadline, records.recv()).await {
                Err(_) => break,
                Ok(Err(broadcast::error::RecvError::Lagged(_))) => continue,
                Ok(Err(broadcast::error::RecvError::Closed)) => return Err(EngineGone),
                Ok(Ok(r)) if r.request_id == last.request_id => last = r,
                Ok(Ok(_)) => {}
            }
        }
        Ok(last)
    }

    pub async fn select(&self, key: SourceKey) -> Result<Result<(), SelectError>, EngineGone> {
        let (reply, rx) = oneshot::channel();
        self.tx.send(Request::Select { key, reply }).await.map_err(|_| EngineGone)?;
        rx.await.map_err(|_| EngineGone)
    }
}

pub fn spawn(
    mut engine: Engine,
    mut events: mpsc::Receiver<ProviderEvent>,
    sink: Arc<dyn CommandSink>,
) -> (EngineHandle, JoinHandle<()>) {
    let (tx, mut requests) = mpsc::channel::<Request>(64);
    let (snap_tx, snap_rx) = watch::channel(engine.snapshot());
    let (rule_tx, rule_rx) = watch::channel(engine.rule().clone());
    let (rec_tx, _) = broadcast::channel::<CommandRecord>(256);
    let handle = EngineHandle { tx, snapshots: snap_rx, records: rec_tx.clone(), rules: rule_rx };

    let task = tokio::spawn(async move {
        let start = Instant::now();
        let now = move || u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX);
        let mut ticker = interval(TICK);
        ticker.set_missed_tick_behavior(MissedTickBehavior::Skip);
        let mut published = engine.revision();

        let handle_effects = |fx: Vec<Effect>| {
            for e in fx {
                match e {
                    Effect::Command(r) => {
                        let _ = rec_tx.send(r);
                    }
                    Effect::RuleChanged(rule) => {
                        let _ = rule_tx.send(rule);
                    }
                }
            }
        };

        loop {
            tokio::select! {
                ev = events.recv() => match ev {
                    Some(ev) => handle_effects(engine.apply(ev, now())),
                    None => break,
                },
                req = requests.recv() => match req {
                    Some(Request::Command { target, kind, reply }) => {
                        let t = now();
                        match engine.request(target, kind, t) {
                            Ok(d) => {
                                let initial = engine.last_command().cloned();
                                if let Some(r) = &initial {
                                    let _ = rec_tx.send(r.clone());
                                }
                                let fx = match sink.send(&d.source, d.request_id, d.wire) {
                                    Ok(()) => Vec::new(),
                                    Err(_) => engine.dispatch_failed(d.request_id, now()),
                                };
                                // Reply with the newest state of this command (may already be failed).
                                let latest = fx.iter().rev().find_map(|e| match e {
                                    Effect::Command(r) if r.request_id == d.request_id => Some(r.clone()),
                                    _ => None,
                                });
                                handle_effects(fx);
                                if let Some(r) = latest.or(initial) {
                                    let _ = reply.send(r);
                                }
                            }
                            Err(rejected) => {
                                let _ = rec_tx.send(rejected.clone());
                                let _ = reply.send(rejected);
                            }
                        }
                    }
                    Some(Request::Select { key, reply }) => {
                        let res = engine.select(&key, now()).map(handle_effects);
                        let _ = reply.send(res);
                    }
                    None => break,
                },
                _ = ticker.tick() => handle_effects(engine.tick(now())),
            }
            if engine.revision() != published {
                published = engine.revision();
                let _ = snap_tx.send(engine.snapshot());
            }
        }
    });
    (handle, task)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command::CommandStatus;
    use crate::model::{
        Capability, Connection, ConnectionStatus, MediaState, Platform, Playback, ProviderKind, SourceInfo,
        APPLE_MUSIC_NAME,
    };
    use crate::selection::{SelectionPolicy, SelectionRule};
    use std::sync::Mutex;

    #[derive(Default)]
    struct RecordingSink(Mutex<Vec<(SourceKey, RequestId, WireCommand)>>, bool);

    impl CommandSink for RecordingSink {
        fn send(&self, source: &SourceKey, request_id: RequestId, wire: WireCommand) -> Result<(), SendError> {
            if self.1 {
                return Err(SendError("closed".into()));
            }
            self.0.lock().unwrap().push((source.clone(), request_id, wire));
            Ok(())
        }
    }

    fn apple(playback: Playback) -> ProviderEvent {
        ProviderEvent::SourceUpserted {
            info: SourceInfo {
                key: SourceKey("am".into()),
                provider: ProviderKind::Wnp,
                name: APPLE_MUSIC_NAME.into(),
                platform: Platform::Web,
                browser: None,
                origin_trusted: true,
            },
            media: MediaState {
                title: Some("T".into()),
                playback,
                capabilities: [Capability::SetState].into(),
                ..MediaState::default()
            },
        }
    }

    async fn setup(sink: Arc<RecordingSink>) -> (EngineHandle, mpsc::Sender<ProviderEvent>) {
        let (ev_tx, ev_rx) = mpsc::channel(16);
        let (h, _task) = spawn(Engine::new(SelectionRule::default(), SelectionPolicy::default()), ev_rx, sink);
        ev_tx
            .send(ProviderEvent::Connection(ConnectionStatus {
                state: Connection::Connected,
                reason: None,
                clients: 1,
            }))
            .await
            .unwrap();
        ev_tx.send(apple(Playback::Paused)).await.unwrap();
        let mut snaps = h.snapshots();
        snaps.wait_for(|s| s.current.is_some()).await.unwrap();
        (h, ev_tx)
    }

    #[tokio::test]
    async fn late_subscriber_sees_latest_state() {
        let (h, _ev) = setup(Arc::new(RecordingSink::default())).await;
        // A window opened after the events: watch gives it the current value immediately.
        let snaps = h.snapshots();
        assert_eq!(snaps.borrow().current.as_ref().unwrap().media.playback, Playback::Paused);
    }

    #[tokio::test]
    async fn command_round_trip_is_confirmed_by_state() {
        let sink = Arc::new(RecordingSink::default());
        let (h, ev) = setup(sink.clone()).await;
        let h2 = h.clone();
        let waiter = tokio::spawn(async move {
            h2.command_and_wait(CommandTarget::Current, CommandKind::TogglePlayPause, Duration::from_secs(5)).await
        });
        // Wait until the sink received the command, then emulate the page.
        let id = loop {
            if let Some((_, id, wire)) = sink.0.lock().unwrap().first().cloned() {
                assert_eq!(wire, WireCommand::SetState { state: crate::model::TargetState::Playing });
                break id;
            }
            tokio::task::yield_now().await;
        };
        ev.send(ProviderEvent::CommandAck { request_id: id, ok: true }).await.unwrap();
        ev.send(apple(Playback::Playing)).await.unwrap();
        let r = waiter.await.unwrap().unwrap();
        assert_eq!(r.status, CommandStatus::Confirmed { noop: false });
    }

    #[tokio::test]
    async fn send_failure_is_reported() {
        let sink = Arc::new(RecordingSink(Mutex::default(), true));
        let (h, _ev) = setup(sink).await;
        let r = h.command(CommandTarget::Current, CommandKind::Play).await.unwrap();
        assert_eq!(r.status, CommandStatus::Failed { reason: crate::command::FailReason::SendFailed });
    }
}
