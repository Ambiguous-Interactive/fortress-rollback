//! The [`SessionTelemetry`] callbacks of a real session (#1246).

#![allow(
    clippy::panic,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing
)]

use crate::common::sim_net::LinkPolicy;
use crate::common::stubs::{GameStub, StubConfig, StubInput};
use crate::common::{SimNet, TestClock};
use fortress_rollback::telemetry::{CollectingTelemetry, TelemetryEvent};
use fortress_rollback::{
    FortressError, FortressRequest, Frame, Message, P2PSession, PlayerHandle, PlayerType,
    ProtocolConfig, SessionBuilder, SessionState,
};
use std::collections::BTreeSet;
use std::net::SocketAddr;
use std::sync::Arc;
use web_time::Duration;

const PLAYERS: usize = 3;
const TICK: Duration = Duration::from_millis(16);

/// Three sessions play over 40 ms links with inputs that change, so every callback fires. Each
/// callback must report what the session really did: the requests it returned and its metrics.
#[test]
fn every_telemetry_callback_reports_what_a_real_session_did() -> Result<(), FortressError> {
    let clock = TestClock::new();
    let net: SimNet<Message> = SimNet::new(1246, clock.as_protocol_clock());
    net.set_default_policy(LinkPolicy {
        base_delay: Duration::from_millis(40),
        ..LinkPolicy::clean()
    });
    let addr = |slot: usize| {
        let octet = u8::try_from(slot + 1).expect("small slot");
        SocketAddr::from(([127, 0, 12, octet], 32_000))
    };
    let telemetry: Vec<_> = (0..PLAYERS)
        .map(|_| Arc::new(CollectingTelemetry::new()))
        .collect();
    let mut sessions: Vec<P2PSession<StubConfig>> = Vec::new();
    for (local, telemetry) in telemetry.iter().enumerate() {
        let mut builder = SessionBuilder::<StubConfig>::new()
            .with_num_players(PLAYERS)?
            .with_protocol_config(ProtocolConfig {
                clock: Some(clock.as_protocol_clock()),
                protocol_rng_seed: Some(7 + local as u64),
                ..ProtocolConfig::default()
            })
            .with_telemetry(telemetry.clone());
        for slot in 0..PLAYERS {
            let player = if slot == local {
                PlayerType::Local
            } else {
                PlayerType::Remote(addr(slot))
            };
            builder = builder.add_player(player, PlayerHandle::new(slot))?;
        }
        sessions.push(builder.start_p2p_session(net.attach(addr(local)))?);
    }

    let mut games: Vec<GameStub> = (0..PLAYERS).map(|_| GameStub::new()).collect();
    // What the requests of each session say, in the callback's own terms.
    let mut rollbacks = vec![Vec::new(); PLAYERS];
    let mut advances = vec![Vec::new(); PLAYERS];
    for tick in 0..400_u32 {
        clock.advance(TICK);
        for (local, session) in sessions.iter_mut().enumerate() {
            session.poll_remote_clients();
            if session.current_state() != SessionState::Running {
                continue;
            }
            // Each input is held for 8 ticks.
            let inp = tick / 8 + u32::try_from(local).expect("small slot");
            session.add_local_input(PlayerHandle::new(local), StubInput { inp })?;
            let before = session.current_frame();
            let requests = session.advance_frame()?;
            if let Some(loaded) = requests.iter().find_map(|request| match request {
                FortressRequest::LoadGameState { frame, .. } => Some(*frame),
                _ => None,
            }) {
                let depth = usize::try_from(before - loaded).expect("a rollback goes back");
                rollbacks[local].push(TelemetryEvent::Rollback {
                    depth,
                    frame: loaded,
                });
            }
            if session.current_frame() > before {
                advances[local].push(TelemetryEvent::FrameAdvance {
                    frame: session.current_frame(),
                });
            }
            games[local].handle_requests(requests);
        }
    }

    for (local, session) in sessions.iter().enumerate() {
        let seen = &telemetry[local];
        let metrics = session.metrics();
        assert!(rollbacks[local].len() > 20, "staging: player {local}");
        assert!(advances[local].len() > 200, "staging: player {local}");
        assert_eq!(seen.rollbacks(), rollbacks[local], "player {local}");
        assert_eq!(seen.frame_advances(), advances[local], "player {local}");
        assert_eq!(metrics.rollback_count, rollbacks[local].len() as u64);

        let misses = seen.prediction_misses();
        assert_eq!(misses.len() as u64, metrics.prediction_miss_count);
        let remotes: BTreeSet<_> = (0..PLAYERS)
            .filter(|slot| *slot != local)
            .map(PlayerHandle::new)
            .collect();
        let mut missed = BTreeSet::new();
        for miss in misses {
            let TelemetryEvent::PredictionMiss { player, frame } = miss else {
                panic!("not a prediction miss: {miss:?}");
            };
            assert!(frame >= Frame::new(0) && frame < session.current_frame());
            missed.insert(player);
        }
        assert_eq!(
            missed, remotes,
            "player {local} predicts every other player"
        );

        let mut measured = BTreeSet::new();
        for update in seen.network_stats_updates() {
            let TelemetryEvent::NetworkStatsUpdate { player, stats } = update else {
                panic!("not a network update: {update:?}");
            };
            if stats.ping >= 80 {
                measured.insert(player);
            }
        }
        assert_eq!(measured, remotes, "player {local} measures the 80 ms trip");
    }
    Ok(())
}
