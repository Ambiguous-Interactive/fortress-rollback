//! Benchmarks for P2P session operations
//!
//! Run with: cargo bench --bench p2p_session
//!
//! These benchmarks measure the performance of key session operations that run
//! every frame (60+ times/second in typical games).

// Allow benchmark-specific patterns
#![allow(
    clippy::panic,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::needless_pass_by_ref_mut,
    clippy::use_self
)]

use criterion::{criterion_group, criterion_main, BatchSize, BenchmarkId, Criterion};
use fortress_rollback::{
    Config, FortressRequest, Frame, Message, NonBlockingSocket, PlayerHandle, PlayerType,
    ProtocolConfig, SessionBuilder, SyncTestSession,
};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::hint::black_box;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Simple test input type for benchmarking
#[derive(Copy, Clone, PartialEq, Eq, Default, Serialize, Deserialize, Debug)]
struct BenchInput {
    buttons: u8,
    stick_x: i8,
    stick_y: i8,
}

/// Simple test state type for benchmarking
#[derive(Clone, Debug, Default)]
#[cfg_attr(feature = "hot-join", derive(Serialize, Deserialize))]
struct BenchState {
    frame: i32,
    // Additional state fields would be here in a real game
    #[allow(dead_code)]
    player_positions: [(i32, i32); 2],
}

/// Config type for benchmarks
struct BenchConfig;

impl Config for BenchConfig {
    type Input = BenchInput;
    type State = BenchState;
    type Address = SocketAddr;
}

/// Socket used by accessor-only benchmarks that never poll or exchange data.
struct BenchSocket;

impl NonBlockingSocket<SocketAddr> for BenchSocket {
    fn send_to(&mut self, _msg: &Message, _addr: &SocketAddr) {}

    fn receive_all_messages(&mut self) -> Vec<(SocketAddr, Message)> {
        Vec::new()
    }
}

/// Benchmark the SyncTestSession advance_frame without rollback
///
/// This measures the baseline performance of frame advancement
fn bench_advance_frame_no_rollback(c: &mut Criterion) {
    let mut group = c.benchmark_group("SyncTestSession");

    for num_players in [2, 4].iter() {
        group.bench_with_input(
            BenchmarkId::new("advance_frame_no_rollback", num_players),
            num_players,
            |b, &num_players| {
                // Create session with check_distance=0 (no rollback)
                let mut session: SyncTestSession<BenchConfig> = SessionBuilder::new()
                    .with_num_players(num_players)
                    .unwrap()
                    .with_check_distance(0)
                    .start_synctest_session()
                    .expect("Failed to create session");

                b.iter(|| {
                    // Add inputs for all players
                    for player in 0..num_players {
                        session
                            .add_local_input(
                                PlayerHandle::new(player),
                                BenchInput {
                                    buttons: player as u8,
                                    stick_x: 0,
                                    stick_y: 0,
                                },
                            )
                            .expect("Failed to add input");
                    }

                    // Advance frame and process requests
                    let requests = session.advance_frame().expect("Failed to advance frame");
                    black_box(&requests);

                    // Process requests (minimal work)
                    for request in requests {
                        match request {
                            FortressRequest::AdvanceFrame { inputs } => {
                                black_box(inputs);
                            },
                            FortressRequest::SaveGameState { cell, frame } => {
                                cell.save(frame, Some(BenchState::default()), None);
                            },
                            FortressRequest::LoadGameState { cell, .. } => {
                                black_box(cell.load());
                            },
                        }
                    }
                });
            },
        );
    }

    group.finish();
}

/// Benchmark the SyncTestSession advance_frame with rollback
///
/// This measures performance when rollback/resimulation occurs
fn bench_advance_frame_with_rollback(c: &mut Criterion) {
    let mut group = c.benchmark_group("SyncTestSession");

    // check_distance must be < max_prediction (default 8), so test 2, 4, 7
    for check_distance in [2, 4, 7].iter() {
        group.bench_with_input(
            BenchmarkId::new("advance_frame_with_rollback", check_distance),
            check_distance,
            |b, &check_distance| {
                let num_players = 2;

                // Create session with rollback enabled
                let mut session: SyncTestSession<BenchConfig> = SessionBuilder::new()
                    .with_num_players(num_players)
                    .unwrap()
                    .with_check_distance(check_distance)
                    .start_synctest_session()
                    .expect("Failed to create session");

                // State storage for rollback
                let mut states: HashMap<Frame, BenchState> = HashMap::new();
                let mut current_state = BenchState::default();

                // Warm up: advance past check_distance so rollbacks start happening
                for _ in 0..=(check_distance + 2) {
                    for player in 0..num_players {
                        session
                            .add_local_input(
                                PlayerHandle::new(player),
                                BenchInput {
                                    buttons: player as u8,
                                    stick_x: 0,
                                    stick_y: 0,
                                },
                            )
                            .expect("Failed to add input");
                    }

                    let requests = session.advance_frame().expect("Failed to advance frame");
                    for request in requests {
                        match request {
                            FortressRequest::AdvanceFrame { .. } => {
                                current_state.frame += 1;
                            },
                            FortressRequest::SaveGameState { cell, frame } => {
                                states.insert(frame, current_state.clone());
                                cell.save(frame, Some(current_state.clone()), None);
                            },
                            FortressRequest::LoadGameState { cell, frame } => {
                                if let Some(state) = cell.load() {
                                    current_state = state;
                                } else if let Some(state) = states.get(&frame) {
                                    current_state = state.clone();
                                }
                            },
                        }
                    }
                }

                b.iter(|| {
                    // Add inputs for all players
                    for player in 0..num_players {
                        session
                            .add_local_input(
                                PlayerHandle::new(player),
                                BenchInput {
                                    buttons: player as u8,
                                    stick_x: 0,
                                    stick_y: 0,
                                },
                            )
                            .expect("Failed to add input");
                    }

                    // Advance frame (will trigger rollback checks)
                    let requests = session.advance_frame().expect("Failed to advance frame");
                    black_box(&requests);

                    // Process all requests
                    for request in requests {
                        match request {
                            FortressRequest::AdvanceFrame { .. } => {
                                current_state.frame += 1;
                            },
                            FortressRequest::SaveGameState { cell, frame } => {
                                states.insert(frame, current_state.clone());
                                cell.save(frame, Some(current_state.clone()), None);
                            },
                            FortressRequest::LoadGameState { cell, frame } => {
                                if let Some(state) = cell.load() {
                                    current_state = state;
                                } else if let Some(state) = states.get(&frame) {
                                    current_state = state.clone();
                                }
                            },
                        }
                    }
                });
            },
        );
    }

    group.finish();
}

/// Number of iterations for sub-microsecond benchmarks.
///
/// Sub-10ns operations have high variance due to timer resolution, CPU frequency
/// scaling, and scheduler jitter. By iterating many times within each benchmark
/// sample, we move into the microsecond range where measurements are more stable.
const FAST_BENCH_ITERATIONS: usize = 1000;

/// Benchmark message serialization round trip
///
/// Note: These benchmarks iterate [`FAST_BENCH_ITERATIONS`] times internally to
/// get into microsecond range where measurements are more stable.
fn bench_message_serialization(c: &mut Criterion) {
    use fortress_rollback::codec;

    let mut group = c.benchmark_group("Message serialization");

    // Create a sample message with inputs
    let sample_input_bytes = vec![0u8; 12]; // Typical input size

    group.bench_function("round_trip_input_msg", |b| {
        b.iter(|| {
            for _ in 0..FAST_BENCH_ITERATIONS {
                // Serialize
                let bytes = codec::encode(&sample_input_bytes).expect("serialize");
                black_box(&bytes);

                // Deserialize
                let _decoded: Vec<u8> = codec::decode_value(&bytes).expect("deserialize");
            }
        });
    });

    // Benchmark BenchInput serialization (what actually gets sent)
    group.bench_function("input_serialize", |b| {
        let input = BenchInput {
            buttons: 0xFF,
            stick_x: 127,
            stick_y: -128,
        };
        b.iter(|| {
            for _ in 0..FAST_BENCH_ITERATIONS {
                let bytes = codec::encode(black_box(&input)).expect("serialize");
                black_box(bytes);
            }
        });
    });

    group.bench_function("input_deserialize", |b| {
        let input = BenchInput {
            buttons: 0xFF,
            stick_x: 127,
            stick_y: -128,
        };
        let bytes = codec::encode(&input).expect("serialize");
        b.iter(|| {
            for _ in 0..FAST_BENCH_ITERATIONS {
                let decoded: BenchInput =
                    codec::decode_value(black_box(&bytes)).expect("deserialize");
                black_box(decoded);
            }
        });
    });

    // Benchmark encode_into vs encode (allocation comparison)
    group.bench_function("input_encode_into_buffer", |b| {
        let input = BenchInput {
            buttons: 0xFF,
            stick_x: 127,
            stick_y: -128,
        };
        let mut buffer = [0u8; 64];
        b.iter(|| {
            for _ in 0..FAST_BENCH_ITERATIONS {
                let len = codec::encode_into(black_box(&input), &mut buffer).expect("serialize");
                black_box(len);
            }
        });
    });

    group.finish();
}

/// Benchmarks the pull-based metrics snapshot and packet-hot-path wire-length
/// arithmetic added by M2. Both accessor calls are allocation-free; this does
/// not measure the separate always-on counter-update overhead.
fn bench_metrics_and_wire_length(c: &mut Criterion) {
    use fortress_rollback::codec;

    let remote_addr: SocketAddr = ([127, 0, 0, 1], 7_001).into();
    let session = SessionBuilder::<BenchConfig>::new()
        .add_player(PlayerType::Local, PlayerHandle::new(0))
        .expect("add local player")
        .add_player(PlayerType::Remote(remote_addr), PlayerHandle::new(1))
        .expect("add remote player")
        .start_p2p_session(BenchSocket)
        .expect("create P2P session");

    let mut metrics_group = c.benchmark_group("P2PSession");
    metrics_group.bench_function("metrics", |b| {
        b.iter(|| black_box(black_box(&session).metrics()));
    });
    metrics_group.finish();

    // Decode one representative 2-player Input packet outside the timed loop.
    // This keeps the benchmark on the variable-length arithmetic hot path
    // without exposing protocol internals solely for Criterion.
    let mut wire = Vec::new();
    wire.extend_from_slice(&[0xF5, 0x52]); // header sentinel
    wire.push(fortress_rollback::PROTOCOL_VERSION);
    wire.push(0); // header flags
    wire.extend_from_slice(&1_u32.to_le_bytes()); // header connection ID
    wire.push(2); // MessageBody::Input
    wire.extend_from_slice(&0_i32.to_le_bytes()); // start_frame
    wire.extend_from_slice(&(-1_i32).to_le_bytes()); // ack_frame
    wire.push(1); // flags, blank_reference: a first batch is a delta from the blank (#1074)
    wire.push(2); // peer_connect_status.len()
    wire.extend_from_slice(&[31; 2]); // each connected, with frame -1, one below the start frame
    wire.push(96); // compressed input bytes
    wire.extend(0_u8..96);
    let (input_message, consumed) = codec::decode_message(&wire).expect("decode benchmark Input");
    assert_eq!(consumed, wire.len());

    let mut wire_group = c.benchmark_group("Message");
    wire_group.bench_function("encoded_len", |b| {
        b.iter(|| {
            black_box(fortress_rollback::__internal::message_metadata(black_box(&input_message)).0)
        });
    });
    wire_group.finish();
}

/// An in-memory socket whose outbound side can be switched off, so a peer
/// keeps receiving while its acks are lost (#898).
struct AckDroppingSocket {
    peer_addr: SocketAddr,
    sender: mpsc::Sender<(SocketAddr, Message)>,
    receiver: Mutex<mpsc::Receiver<(SocketAddr, Message)>>,
    local_addr: SocketAddr,
    drop_outbound: Arc<AtomicBool>,
}

impl NonBlockingSocket<SocketAddr> for AckDroppingSocket {
    fn send_to(&mut self, msg: &Message, addr: &SocketAddr) {
        if *addr == self.peer_addr && !self.drop_outbound.load(Ordering::Relaxed) {
            let _ = self.sender.send((self.local_addr, msg.clone()));
        }
    }

    fn receive_all_messages(&mut self) -> Vec<(SocketAddr, Message)> {
        self.receiver.lock().unwrap().try_iter().collect()
    }
}

fn save_states(requests: impl IntoIterator<Item = FortressRequest<BenchConfig>>) {
    for request in requests {
        if let FortressRequest::SaveGameState { cell, frame } = request {
            cell.save(frame, Some(BenchState::default()), None);
        }
    }
}

/// Builds a running 2-player pair and stages one B -> A Input packet that
/// carries `stale` frames A already holds ahead of the new one: A's acks are
/// dropped while B advances, so B keeps resending every unacked frame. That
/// is the redundant batch a link whose RTT spans `stale` frames delivers.
fn stale_batch_receiver(stale: usize) -> fortress_rollback::P2PSession<BenchConfig> {
    let addr_a: SocketAddr = ([127, 0, 0, 1], 7_101).into();
    let addr_b: SocketAddr = ([127, 0, 0, 1], 7_102).into();
    let (to_a, from_b) = mpsc::channel();
    let (to_b, from_a) = mpsc::channel();
    let drop_a = Arc::new(AtomicBool::new(false));
    let socket_a = AckDroppingSocket {
        peer_addr: addr_b,
        sender: to_b,
        receiver: Mutex::new(from_b),
        local_addr: addr_a,
        drop_outbound: Arc::clone(&drop_a),
    };
    let socket_b = AckDroppingSocket {
        peer_addr: addr_a,
        sender: to_a,
        receiver: Mutex::new(from_a),
        local_addr: addr_b,
        drop_outbound: Arc::new(AtomicBool::new(false)),
    };
    // The handshake repeats lost messages by time, so the time must pass between two polls.
    let start = Instant::now();
    let millis = Arc::new(AtomicU64::new(0));
    let clock_millis = Arc::clone(&millis);
    let protocol_config = ProtocolConfig {
        clock: Some(Arc::new(move || {
            start + Duration::from_millis(clock_millis.load(Ordering::Relaxed))
        })),
        ..ProtocolConfig::default()
    };
    let mut a = SessionBuilder::<BenchConfig>::new()
        .with_protocol_config(protocol_config.clone())
        .with_desync_detection_mode(fortress_rollback::DesyncDetection::Off)
        .add_player(PlayerType::Local, PlayerHandle::new(0))
        .unwrap()
        .add_player(PlayerType::Remote(addr_b), PlayerHandle::new(1))
        .unwrap()
        .start_p2p_session(socket_a)
        .unwrap();
    let mut b = SessionBuilder::<BenchConfig>::new()
        .with_protocol_config(protocol_config)
        .with_desync_detection_mode(fortress_rollback::DesyncDetection::Off)
        .add_player(PlayerType::Remote(addr_a), PlayerHandle::new(0))
        .unwrap()
        .add_player(PlayerType::Local, PlayerHandle::new(1))
        .unwrap()
        .start_p2p_session(socket_b)
        .unwrap();
    for _ in 0..64 {
        a.poll_remote_clients();
        b.poll_remote_clients();
        millis.fetch_add(10, Ordering::Relaxed);
    }
    assert_eq!(a.current_state(), fortress_rollback::SessionState::Running);
    assert_eq!(b.current_state(), fortress_rollback::SessionState::Running);
    for _ in 0..4 {
        a.add_local_input(PlayerHandle::new(0), BenchInput::default())
            .unwrap();
        b.add_local_input(PlayerHandle::new(1), BenchInput::default())
            .unwrap();
        save_states(a.advance_frame().unwrap());
        save_states(b.advance_frame().unwrap());
        for _ in 0..4 {
            a.poll_remote_clients();
            b.poll_remote_clients();
        }
    }
    drop_a.store(stale > 0, Ordering::Relaxed);
    for _ in 0..stale {
        b.add_local_input(PlayerHandle::new(1), BenchInput::default())
            .unwrap();
        save_states(b.advance_frame().unwrap());
        a.poll_remote_clients();
    }
    b.add_local_input(PlayerHandle::new(1), BenchInput::default())
        .unwrap();
    save_states(b.advance_frame().unwrap());
    a
}

/// One receive poll that consumes an Input packet carrying `stale` frames the
/// receiver already holds ahead of one new frame (#898). Setup is excluded
/// from the timing.
fn bench_stale_batch_receive(c: &mut Criterion) {
    let mut group = c.benchmark_group("P2PSession");
    for stale in [0_usize, 5] {
        group.bench_with_input(
            BenchmarkId::new("receive_input_with_stale_frames", stale),
            &stale,
            |b, &stale| {
                b.iter_batched(
                    || stale_batch_receiver(stale),
                    |mut session| {
                        session.poll_remote_clients();
                        session
                    },
                    BatchSize::PerIteration,
                );
            },
        );
    }
    group.finish();
}

criterion_group!(
    benches,
    bench_advance_frame_no_rollback,
    bench_advance_frame_with_rollback,
    bench_message_serialization,
    bench_metrics_and_wire_length,
    bench_stale_batch_receive,
);
criterion_main!(benches);
