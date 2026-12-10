//! End-to-end: simulated extension -> real WebSocket -> mi-wnp adapter -> mi-core engine.
//! These prove our own code paths. They do not prove real Apple Music / extension behaviour.

use std::sync::Arc;
use std::time::Duration;

use mi_core::command::{CommandStatus, FailReason, RejectReason};
use mi_core::engine::{AppSnapshot, CommandTarget, Engine};
use mi_core::model::{CommandKind, Connection, Playback, SourceKey};
use mi_core::runtime::{self, EngineHandle};
use mi_core::selection::{Selection, SelectionPolicy, SelectionRule};
use mi_devtools::{AckMode, FakeExtension, FakePlayer, CHROME_UA, EDGE_UA, EXTENSION_ORIGIN};
use mi_wnp::{AdapterConfig, Limits, StartError, WnpHandle};
use tokio::sync::mpsc;

const WAIT: Duration = Duration::from_secs(5);

async fn setup_with(limits: Limits) -> (WnpHandle, EngineHandle) {
    let (ev_tx, ev_rx) = mpsc::channel(1024);
    let mut cfg = AdapterConfig::new(0, []);
    cfg.limits = limits;
    let wnp = mi_wnp::start(cfg, ev_tx).await.expect("adapter starts");
    let (engine, _task) =
        runtime::spawn(Engine::new(SelectionRule::default(), SelectionPolicy::default()), ev_rx, Arc::new(wnp.clone()));
    (wnp, engine)
}

async fn setup() -> (WnpHandle, EngineHandle) {
    setup_with(Limits::default()).await
}

async fn connect(wnp: &WnpHandle) -> FakeExtension {
    FakeExtension::connect(wnp.local_addr(), Some(EXTENSION_ORIGIN), CHROME_UA).await.expect("fake extension connects")
}

async fn wait_for(engine: &EngineHandle, what: &str, pred: impl FnMut(&AppSnapshot) -> bool) -> AppSnapshot {
    let mut rx = engine.snapshots();
    let found = match tokio::time::timeout(WAIT, rx.wait_for(pred)).await {
        Ok(Ok(s)) => Some(s.clone()),
        _ => None,
    };
    found.unwrap_or_else(|| panic!("timed out waiting for: {what}\nlast snapshot: {:#?}", engine.snapshots().borrow()))
}

async fn with_apple_music() -> (WnpHandle, EngineHandle, FakeExtension) {
    let (wnp, engine) = setup().await;
    let ext = connect(&wnp).await;
    ext.add_player(1, FakePlayer::apple_music()).await;
    wait_for(&engine, "apple music selected", |s| s.current.is_some()).await;
    (wnp, engine, ext)
}

async fn cmd(engine: &EngineHandle, kind: CommandKind) -> mi_core::CommandRecord {
    engine.command_and_wait(CommandTarget::Current, kind, Duration::from_secs(5)).await.unwrap()
}

#[tokio::test]
async fn handshake_announces_rev3_and_connects() {
    let (wnp, engine) = setup().await;
    let s = wait_for(&engine, "listening", |s| s.connection.state == Connection::Connecting).await;
    assert_eq!(s.connection.reason.as_deref(), Some("waiting_for_extension"));

    let ext = connect(&wnp).await;
    assert!(ext.handshake.starts_with("ADAPTER_VERSION "), "{}", ext.handshake);
    assert!(ext.handshake.ends_with(";WNPLIB_REVISION 3"), "{}", ext.handshake);
    let s = wait_for(&engine, "connected", |s| s.connection.state == Connection::Connected).await;
    assert_eq!(s.connection.clients, 1);
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(wnp.diagnostics().use_desktop_players, Some(true));
}

#[tokio::test]
async fn foreign_and_missing_origins_are_rejected() {
    let (wnp, engine) = setup().await;
    assert!(FakeExtension::connect(wnp.local_addr(), Some("https://evil.example"), CHROME_UA).await.is_err());
    assert!(FakeExtension::connect(wnp.local_addr(), None, CHROME_UA).await.is_err());
    assert!(FakeExtension::connect(wnp.local_addr(), Some("chrome-extension://someotherextensionid"), CHROME_UA)
        .await
        .is_err());
    let d = wnp.diagnostics();
    assert_eq!(d.rejected_origins.get("https://evil.example"), Some(&1));
    assert_eq!(d.rejected_origins.get("<none>"), Some(&1));
    assert_eq!(d.accepted_total, 0);
    let s = wait_for(&engine, "listening", |s| s.connection.state == Connection::Connecting).await;
    assert_eq!(s.connection.clients, 0);
}

#[tokio::test]
async fn player_state_flows_into_the_engine() {
    let (_wnp, engine, ext) = with_apple_music().await;
    let s = engine.snapshots().borrow().clone();
    let cur = s.current.unwrap();
    assert_eq!(cur.info.name, "Apple Music");
    assert_eq!(cur.info.browser.as_deref(), Some("Chrome"));
    assert!(cur.info.origin_trusted);
    assert_eq!(cur.media.title.as_deref(), Some("Track Two"));
    assert_eq!(cur.media.playback, Playback::Paused);
    assert_eq!(cur.media.duration_s, Some(187));

    // Partial update in the extension's format: only state and position present.
    let mut fields = vec![String::new(); 26];
    fields[6] = "0".into();
    fields[7] = "31".into();
    ext.send_text(format!("1 1 {}|", fields.join("|"))).await;
    let s = wait_for(&engine, "partial update", |s| {
        s.current.as_ref().is_some_and(|c| c.media.playback == Playback::Playing && c.media.position_s == Some(31))
    })
    .await;
    assert_eq!(s.current.unwrap().media.title.as_deref(), Some("Track Two"), "untouched fields kept");

    ext.remove_player(1).await;
    let s = wait_for(&engine, "removed", |s| s.current.is_none()).await;
    assert!(s.stale, "last known state is shown as stale");
}

#[tokio::test]
async fn toggle_play_is_confirmed_by_real_state() {
    let (_wnp, engine, ext) = with_apple_music().await;
    let r = cmd(&engine, CommandKind::TogglePlayPause).await;
    assert_eq!(r.status, CommandStatus::Confirmed { noop: false });
    assert!(r.accepted_at.is_some());
    // Toggle was resolved to an explicit PLAY (state 0).
    let sent = ext.received();
    assert_eq!(sent.len(), 1);
    let parts: Vec<&str> = sent[0].split(' ').collect();
    assert_eq!((parts[0], parts[2], parts[3]), ("1", "0", "0"));
    assert_eq!(ext.player(1).unwrap().state, 0);
}

#[tokio::test]
async fn next_and_previous_are_confirmed() {
    let (_wnp, engine, ext) = with_apple_music().await;
    let r = cmd(&engine, CommandKind::Next).await;
    assert_eq!(r.status, CommandStatus::Confirmed { noop: false });
    wait_for(&engine, "track three", |s| {
        s.current.as_ref().and_then(|c| c.media.title.as_deref()) == Some("Track Three")
    })
    .await;
    let r = cmd(&engine, CommandKind::Previous).await;
    assert_eq!(r.status, CommandStatus::Confirmed { noop: false });
    assert_eq!(ext.player(1).unwrap().index, 1);
}

#[tokio::test]
async fn play_when_already_playing_is_a_confirmed_noop() {
    let (_wnp, engine, ext) = with_apple_music().await;
    ext.update_player(1, |p| p.state = 0).await;
    wait_for(&engine, "playing", |s| s.current.as_ref().is_some_and(|c| c.media.playback == Playback::Playing)).await;
    let r = cmd(&engine, CommandKind::Play).await;
    assert_eq!(r.status, CommandStatus::Confirmed { noop: true });
}

#[tokio::test]
async fn failed_ack_is_reported_as_failed() {
    let (_wnp, engine, ext) = with_apple_music().await;
    ext.update_player(1, |p| p.ack = AckMode::Fail).await;
    tokio::time::sleep(Duration::from_millis(50)).await;
    let r = cmd(&engine, CommandKind::Next).await;
    assert_eq!(r.status, CommandStatus::Failed { reason: FailReason::ProviderFailed });
}

#[tokio::test]
async fn ack_without_state_change_times_out_instead_of_faking_success() {
    let (_wnp, engine, ext) = with_apple_music().await;
    ext.update_player(1, |p| p.apply_events = false).await;
    tokio::time::sleep(Duration::from_millis(50)).await;
    let r = cmd(&engine, CommandKind::Next).await;
    assert_eq!(r.status, CommandStatus::Timeout);
    assert!(r.accepted_at.is_some(), "the page acknowledged, but nothing changed");
}

#[tokio::test]
async fn unsupported_capability_is_rejected_without_sending() {
    let (_wnp, engine, ext) = with_apple_music().await;
    ext.update_player(1, |p| p.can_skip_next = false).await;
    wait_for(&engine, "caps updated", |s| {
        s.current.as_ref().is_some_and(|c| !c.media.capabilities.contains(&mi_core::Capability::Next))
    })
    .await;
    let r = cmd(&engine, CommandKind::Next).await;
    assert_eq!(r.status, CommandStatus::Rejected { reason: RejectReason::Unsupported });
    assert!(ext.received().is_empty());
}

#[tokio::test]
async fn other_sites_are_never_controlled() {
    let (wnp, engine) = setup().await;
    let ext = connect(&wnp).await;
    ext.add_player(1, FakePlayer::named("YouTube")).await;
    let s = wait_for(&engine, "youtube visible", |s| s.sources.len() == 1).await;
    assert_eq!(s.selection, Selection::None);
    assert!(!s.sources[0].controllable);
    for kind in [CommandKind::Pause, CommandKind::Next, CommandKind::TogglePlayPause] {
        let r = cmd(&engine, kind).await;
        assert_eq!(r.status, CommandStatus::Rejected { reason: RejectReason::NoSource });
    }
    assert!(
        engine.select(s.sources[0].key.clone()).await.unwrap().is_err(),
        "non-Apple source cannot be selected by default"
    );
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(ext.received().is_empty(), "zero commands reached the other site");
}

#[tokio::test]
async fn apple_music_next_to_another_site_only_controls_apple_music() {
    let (wnp, engine) = setup().await;
    let ext = connect(&wnp).await;
    ext.add_player(1, FakePlayer::named("YouTube")).await;
    ext.add_player(2, FakePlayer::apple_music()).await;
    wait_for(&engine, "apple selected", |s| s.current.is_some()).await;
    for _ in 0..5 {
        let r = cmd(&engine, CommandKind::TogglePlayPause).await;
        assert_eq!(r.status, CommandStatus::Confirmed { noop: false });
    }
    assert!(ext.received().iter().all(|m| m.starts_with("2 ")), "{:?}", ext.received());
    assert_eq!(ext.player(1).unwrap().state, 1, "YouTube untouched");
}

#[tokio::test]
async fn two_apple_music_tabs_need_an_explicit_choice() {
    let (wnp, engine) = setup().await;
    let chrome = connect(&wnp).await;
    let edge = FakeExtension::connect(wnp.local_addr(), Some(EXTENSION_ORIGIN), EDGE_UA).await.unwrap();
    chrome.add_player(1, FakePlayer::apple_music()).await;
    edge.add_player(1, FakePlayer::apple_music()).await;
    let s = wait_for(&engine, "ambiguous", |s| matches!(s.selection, Selection::Ambiguous { .. })).await;
    let r = cmd(&engine, CommandKind::Play).await;
    assert_eq!(r.status, CommandStatus::Rejected { reason: RejectReason::AmbiguousSource });

    let edge_key = s.sources.iter().find(|x| x.browser.as_deref() == Some("Edge")).unwrap().key.clone();
    engine.select(edge_key.clone()).await.unwrap().unwrap();
    assert_eq!(engine.rules().borrow().preferred_browser.as_deref(), Some("Edge"), "rule persisted for US-05");
    let r = cmd(&engine, CommandKind::Play).await;
    assert_eq!(r.status, CommandStatus::Confirmed { noop: false });
    assert!(chrome.received().is_empty());
    assert_eq!(edge.received().len(), 1);
}

#[tokio::test]
async fn disconnect_and_reconnect_bumps_generation_and_never_replays() {
    let (wnp, engine, ext) = with_apple_music().await;
    let g1 = engine.snapshots().borrow().generation;
    ext.update_player(1, |p| p.ack = AckMode::Never).await;
    tokio::time::sleep(Duration::from_millis(50)).await;
    let pending = engine.command(CommandTarget::Current, CommandKind::Next).await.unwrap();
    assert_eq!(pending.status, CommandStatus::Pending);
    let mut records = engine.records();

    ext.close().await;
    let s = wait_for(&engine, "disconnected", |s| s.connection.state == Connection::Connecting).await;
    assert!(s.current.is_none());
    let failed = loop {
        let r = tokio::time::timeout(WAIT, records.recv()).await.unwrap().unwrap();
        if r.request_id == pending.request_id && r.status.is_final() {
            break r;
        }
    };
    assert_eq!(failed.status, CommandStatus::Failed { reason: FailReason::SourceChanged });

    let ext2 = connect(&wnp).await;
    ext2.add_player(1, FakePlayer::apple_music()).await;
    let s = wait_for(&engine, "reselected", |s| s.current.is_some()).await;
    assert!(s.generation > g1);
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(ext2.received().is_empty(), "old command not replayed on the new connection");
}

#[tokio::test]
async fn stale_generation_from_ui_is_rejected() {
    let (_wnp, engine, ext) = with_apple_music().await;
    let s = engine.snapshots().borrow().clone();
    let key = s.current.as_ref().unwrap().info.key.clone();
    ext.remove_player(1).await;
    ext.add_player(2, FakePlayer::apple_music()).await;
    wait_for(&engine, "new source", |x| x.generation > s.generation && x.current.is_some()).await;
    let r = engine
        .command_and_wait(CommandTarget::Exact { source: key, generation: s.generation }, CommandKind::Play, WAIT)
        .await
        .unwrap();
    assert_eq!(r.status, CommandStatus::Rejected { reason: RejectReason::StaleGeneration });
}

#[tokio::test]
async fn covers_are_validated_and_may_arrive_first() {
    let (wnp, engine) = setup().await;
    let ext = connect(&wnp).await;
    let mut cover = 1u32.to_le_bytes().to_vec();
    cover.extend_from_slice(&mi_wnp::protocol::PNG_SIGNATURE);
    cover.extend_from_slice(b"fake-png-body");
    ext.send_binary(cover).await;
    ext.add_player(1, FakePlayer::apple_music()).await;
    let s =
        wait_for(&engine, "player with cover", |s| s.current.as_ref().is_some_and(|c| c.media.cover.is_some())).await;
    assert_eq!(s.current.unwrap().media.cover.unwrap().len, 8 + 13);

    let mut gif = 1u32.to_le_bytes().to_vec();
    gif.extend_from_slice(b"GIF89a....");
    ext.send_binary(gif).await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(wnp.diagnostics().invalid_covers, 1);
}

#[tokio::test]
async fn oversized_cover_is_dropped_without_closing_the_connection() {
    // Real device (R11): YouTube covers converted to PNG exceed the cover limit. Closing the
    // connection made the extension reconnect and resend the same cover once per second.
    let (wnp, engine) = setup().await;
    let ext = connect(&wnp).await;
    ext.add_player(1, FakePlayer::apple_music()).await;
    wait_for(&engine, "apple music selected", |s| s.current.is_some()).await;
    let mut huge = 2u32.to_le_bytes().to_vec();
    huge.extend_from_slice(&mi_wnp::protocol::PNG_SIGNATURE);
    huge.resize(4 + 3 * 1024 * 1024, 0);
    ext.send_binary(huge).await;
    // A normal cover afterwards still arrives on the same connection.
    let mut cover = 1u32.to_le_bytes().to_vec();
    cover.extend_from_slice(&mi_wnp::protocol::PNG_SIGNATURE);
    cover.extend_from_slice(b"small");
    ext.send_binary(cover).await;
    wait_for(&engine, "cover on the same connection", |s| s.current.as_ref().is_some_and(|c| c.media.cover.is_some()))
        .await;
    let d = wnp.diagnostics();
    assert_eq!(d.accepted_total, 1, "the connection must not be recycled");
    assert_eq!(d.oversized_covers, 1);
    assert_eq!(d.accepted_covers, 1);
    assert_eq!(d.oversized_messages, 0);
    assert_eq!(engine.snapshots().borrow().connection.state, Connection::Connected);
}

#[tokio::test]
async fn oversized_text_closes_the_connection() {
    let (wnp, engine) = setup().await;
    let ext = connect(&wnp).await;
    wait_for(&engine, "connected", |s| s.connection.state == Connection::Connected).await;
    ext.send_text(format!("1 1 {}", "x".repeat(70 * 1024))).await;
    wait_for(&engine, "closed", |s| s.connection.state == Connection::Connecting).await;
    assert_eq!(wnp.diagnostics().oversized_messages, 1);
}

#[tokio::test]
async fn garbage_degrades_then_recovers() {
    let (wnp, engine) = setup().await;
    let ext = connect(&wnp).await;
    for _ in 0..20 {
        ext.send_text("nonsense message").await;
    }
    let s = wait_for(&engine, "degraded", |s| s.connection.state == Connection::Degraded).await;
    assert_eq!(s.connection.reason.as_deref(), Some("protocol_mismatch"));
    ext.add_player(1, FakePlayer::apple_music()).await;
    wait_for(&engine, "recovered", |s| s.connection.state == Connection::Connected && s.current.is_some()).await;
    assert_eq!(wnp.diagnostics().parse_errors, 20);
}

#[tokio::test]
async fn flooding_is_rate_limited() {
    let (wnp, engine) = setup().await;
    let ext = connect(&wnp).await;
    wait_for(&engine, "connected", |s| s.connection.state == Connection::Connected).await;
    for _ in 0..400 {
        ext.send_text("4 1").await;
    }
    wait_for(&engine, "closed", |s| s.connection.state == Connection::Connecting).await;
    assert_eq!(wnp.diagnostics().rate_limited, 1);
}

#[tokio::test]
async fn silent_peer_is_degraded_then_dropped() {
    let limits = Limits {
        ping_interval: Duration::from_millis(50),
        pong_degraded_after: Duration::from_millis(200),
        pong_close_after: Duration::from_millis(500),
        ..Limits::default()
    };
    let (wnp, engine) = setup_with(limits).await;
    // A client that completes the handshake and then never reads (so never answers pings).
    let mut req = tokio_tungstenite::tungstenite::client::IntoClientRequest::into_client_request(format!(
        "ws://{}",
        wnp.local_addr()
    ))
    .unwrap();
    req.headers_mut().insert("Origin", EXTENSION_ORIGIN.parse().unwrap());
    let (_ws, _) = tokio_tungstenite::connect_async(req).await.unwrap();
    let s = wait_for(&engine, "degraded", |s| s.connection.state == Connection::Degraded).await;
    assert_eq!(s.connection.reason.as_deref(), Some("heartbeat_timeout"));
    wait_for(&engine, "dropped", |s| s.connection.state == Connection::Connecting).await;
}

#[tokio::test]
async fn responsive_peer_stays_connected() {
    let limits = Limits {
        ping_interval: Duration::from_millis(50),
        pong_degraded_after: Duration::from_millis(200),
        pong_close_after: Duration::from_millis(500),
        ..Limits::default()
    };
    let (wnp, engine) = setup_with(limits).await;
    let _ext = connect(&wnp).await;
    tokio::time::sleep(Duration::from_millis(800)).await;
    assert_eq!(engine.snapshots().borrow().connection.state, Connection::Connected);
}

#[tokio::test]
async fn port_in_use_is_reported() {
    let (wnp, _engine) = setup().await;
    let (tx, mut rx) = mpsc::channel(8);
    let err = mi_wnp::start(AdapterConfig::new(wnp.local_addr().port(), []), tx).await.err().unwrap();
    assert!(matches!(err, StartError::PortInUse(_)));
    match rx.recv().await.unwrap() {
        mi_core::ProviderEvent::Connection(s) => {
            assert_eq!(s.state, Connection::Error);
            assert_eq!(s.reason.as_deref(), Some("port_in_use"));
        }
        other => panic!("unexpected {other:?}"),
    }
}

#[tokio::test]
async fn shutdown_disconnects_everything() {
    let (wnp, engine, _ext) = with_apple_music().await;
    wnp.shutdown().await;
    let s = wait_for(&engine, "disconnected", |s| s.connection.state == Connection::Disconnected).await;
    assert!(s.current.is_none());
    assert!(s.sources.is_empty());
    let _ = SourceKey("unused".into());
}

#[tokio::test]
async fn half_open_connections_count_against_the_limit() {
    let limits = Limits { max_connections: 2, handshake_timeout: Duration::from_millis(300), ..Limits::default() };
    let (wnp, _engine) = setup_with(limits).await;
    // Plain TCP connections that never start the WebSocket handshake.
    let _a = tokio::net::TcpStream::connect(wnp.local_addr()).await.unwrap();
    let _b = tokio::net::TcpStream::connect(wnp.local_addr()).await.unwrap();
    tokio::time::sleep(Duration::from_millis(50)).await;
    let _c = tokio::net::TcpStream::connect(wnp.local_addr()).await.unwrap();
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(wnp.diagnostics().refused_over_capacity >= 1);
    // Once they time out, a real extension gets in.
    tokio::time::sleep(Duration::from_millis(400)).await;
    let _ext = connect(&wnp).await;
}

#[tokio::test]
async fn commands_to_a_closing_connection_fail_immediately() {
    use mi_core::model::{ProviderEvent, RequestId, WireCommand};
    use mi_core::runtime::CommandSink;
    // Events channel of size 1 that the test drains by hand, so the connection task can be held
    // at the point where it reports removed players.
    let (ev_tx, mut ev_rx) = mpsc::channel(1);
    let wnp = mi_wnp::start(AdapterConfig::new(0, []), ev_tx).await.unwrap();
    let drain = tokio::spawn(async move {
        while let Some(ev) = ev_rx.recv().await {
            if let ProviderEvent::SourceUpserted { info, .. } = ev {
                return (info.key, ev_rx);
            }
        }
        panic!("events closed");
    });
    let ext = connect(&wnp).await;
    ext.add_player(1, FakePlayer::apple_music()).await;
    let (key, _ev_rx) = tokio::time::timeout(WAIT, drain).await.unwrap().unwrap();
    // Nobody reads events any more: the next one fills the channel, the one after blocks.
    ext.update_player(1, |p| p.position += 1).await;
    ext.close().await;
    // Let the connection task notice the close and get stuck reporting the removal. A single
    // send (retrying would just fill the outbound queue) must then fail instead of queueing.
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(
        wnp.send(&key, RequestId(1), WireCommand::Next).is_err(),
        "send still queues to a connection that has closed"
    );
}
