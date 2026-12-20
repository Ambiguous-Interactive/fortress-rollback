use super::*;
use crate::{Config, FortressEvent, Frame, PlayerHandle};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};

struct TestConfig;
impl Config for TestConfig {
    type Input = u8;
    type State = u8;
    type Address = SocketAddr;
}

fn addr() -> SocketAddr {
    SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 1)
}

#[test]
fn event_kind_all_len_matches_count() {
    assert_eq!(EventKind::ALL.len(), EventKind::COUNT);
}

#[test]
fn event_kind_index_is_bijective_over_all() {
    for (i, kind) in EventKind::ALL.into_iter().enumerate() {
        assert_eq!(kind.index(), i, "index of {kind:?}");
    }
}

#[test]
fn event_kind_as_str_labels_are_unique_and_nonempty() {
    let mut seen = std::collections::BTreeSet::new();
    for kind in EventKind::ALL {
        assert!(
            !kind.as_str().is_empty(),
            "kind.as_str() is expected to be non-empty"
        );
        assert!(
            seen.insert(kind.as_str()),
            "duplicate label {}",
            kind.as_str()
        );
    }
    assert_eq!(seen.len(), EventKind::COUNT);
}

#[test]
fn event_kind_counts_default_is_zero_and_records_saturate() {
    let mut counts = EventKindCounts::default();
    for kind in EventKind::ALL {
        assert_eq!(counts.get(kind), 0);
    }
    counts.record(EventKind::Disconnected);
    counts.record(EventKind::Disconnected);
    assert_eq!(counts.get(EventKind::Disconnected), 2);
    assert_eq!(counts.get(EventKind::Synchronized), 0);
}

#[test]
fn session_metrics_record_event_discard_bumps_total_and_kind() {
    let mut metrics = SessionMetrics::new();
    assert_eq!(metrics.events_discarded_total, 0);
    metrics.record_event_discard(EventKind::DesyncDetected);
    metrics.record_event_discard(EventKind::Disconnected);
    metrics.record_event_discard(EventKind::Disconnected);
    assert_eq!(metrics.events_discarded_total, 3);
    assert_eq!(
        metrics
            .events_discarded_by_kind
            .get(EventKind::DesyncDetected),
        1
    );
    assert_eq!(
        metrics
            .events_discarded_by_kind
            .get(EventKind::Disconnected),
        2
    );
    assert_eq!(
        metrics
            .events_discarded_by_kind
            .get(EventKind::Synchronized),
        0
    );
}

#[test]
fn session_metrics_unknown_source_counter_saturates() {
    let mut metrics = SessionMetrics::new();
    metrics.record_unknown_source_packet();
    assert_eq!(metrics.unknown_source_packets, 1);

    metrics.unknown_source_packets = u64::MAX;
    metrics.record_unknown_source_packet();
    assert_eq!(metrics.unknown_source_packets, u64::MAX);
}

#[test]
fn fortress_event_kind_maps_every_variant() {
    let a = addr();
    let cases: [(FortressEvent<TestConfig>, EventKind); 13] = [
        (
            FortressEvent::Synchronizing {
                addr: a,
                total: 1,
                count: 0,
                total_requests_sent: 0,
                elapsed_ms: 0,
            },
            EventKind::Synchronizing,
        ),
        (
            FortressEvent::Synchronized { addr: a },
            EventKind::Synchronized,
        ),
        (
            FortressEvent::Disconnected { addr: a },
            EventKind::Disconnected,
        ),
        (
            FortressEvent::NetworkInterrupted {
                addr: a,
                disconnect_timeout: 0,
            },
            EventKind::NetworkInterrupted,
        ),
        (
            FortressEvent::NetworkResumed { addr: a },
            EventKind::NetworkResumed,
        ),
        (
            FortressEvent::WaitRecommendation { skip_frames: 0 },
            EventKind::WaitRecommendation,
        ),
        (
            FortressEvent::DesyncDetected {
                frame: Frame::new(1),
                local_checksum: 0,
                remote_checksum: 0,
                addr: a,
            },
            EventKind::DesyncDetected,
        ),
        (
            FortressEvent::SyncTimeout {
                addr: a,
                elapsed_ms: 0,
            },
            EventKind::SyncTimeout,
        ),
        (
            FortressEvent::IncompatibleSession {
                addr: a,
                reason: crate::IncompatibleSessionReason::NumPlayers { ours: 2, theirs: 3 },
            },
            EventKind::IncompatibleSession,
        ),
        (
            FortressEvent::ReplayDesync {
                frame: Frame::new(1),
                expected_checksum: 0,
                actual_checksum: 0,
            },
            EventKind::ReplayDesync,
        ),
        (
            FortressEvent::SpectatorDivergence {
                frame: Frame::new(1),
                player: PlayerHandle::new(0),
                primary_addr: a,
                conflicting_addr: a,
            },
            EventKind::SpectatorDivergence,
        ),
        (
            FortressEvent::InputDelayRecommendation {
                player_handle: PlayerHandle::new(0),
                current_delay: 0,
                suggested_delay: 0,
            },
            EventKind::InputDelayRecommendation,
        ),
        (
            FortressEvent::PeerDropped {
                handle: PlayerHandle::new(0),
                addr: a,
            },
            EventKind::PeerDropped,
        ),
    ];
    for (event, expected) in cases {
        assert_eq!(event.kind(), expected, "expected kind {expected:?}");
    }

    #[cfg(feature = "hot-join")]
    {
        assert_eq!(
            FortressEvent::<TestConfig>::JoinRequested {
                handle: PlayerHandle::new(0),
                addr: a,
            }
            .kind(),
            EventKind::JoinRequested
        );
        assert_eq!(
            FortressEvent::<TestConfig>::PeerJoined {
                handle: PlayerHandle::new(0),
                addr: a,
            }
            .kind(),
            EventKind::PeerJoined
        );
    }
}

#[test]
fn rollback_histogram_buckets_depths_and_saturates_overflow() {
    let mut hist = RollbackDepthHistogram::default();
    assert_eq!(hist.total(), 0);
    // depth 0 is not a real rollback and is ignored
    hist.record(0);
    assert_eq!(hist.total(), 0);
    // depth d (1..=16) lands in slot d-1
    for depth in 1..=16usize {
        hist.record(depth);
        assert_eq!(hist.bucket(depth - 1), 1, "depth {depth}");
    }
    // every depth > 16 saturates into the final "17_plus" bucket (index 16)
    hist.record(17);
    hist.record(100);
    hist.record(usize::MAX);
    assert_eq!(hist.bucket(16), 3);
    assert_eq!(hist.total(), 16 + 3);
    // out-of-range index reads as zero, never panics
    assert_eq!(hist.bucket(RollbackDepthHistogram::BUCKETS), 0);
    assert_eq!(hist.bucket(999), 0);
}

#[test]
fn record_rollback_keeps_frames_advanced_identity_and_max_depth() {
    let mut m = SessionMetrics::new();
    // Two forward advances and two rollbacks (depths 3 and 5).
    m.record_forward_advance(1);
    m.record_forward_advance(2);
    m.record_rollback(3);
    m.record_rollback(5);
    assert_eq!(m.visual_frames, 2);
    assert_eq!(m.resimulated_frames, 8);
    // The core invariant: total simulation work = visual + resimulated.
    assert_eq!(m.frames_advanced, m.visual_frames + m.resimulated_frames);
    assert_eq!(m.frames_advanced, 10);
    assert_eq!(m.rollback_count, 2);
    assert_eq!(m.rollback_depth_histogram.total(), m.rollback_count);
    assert_eq!(m.max_rollback_depth, 5);
    assert_eq!(m.rollback_depth_histogram.bucket(2), 1); // depth 3
    assert_eq!(m.rollback_depth_histogram.bucket(4), 1); // depth 5
}

#[test]
fn record_forward_advance_tracks_confirmation_lag_gauge_max_and_sum() {
    let mut m = SessionMetrics::new();
    m.record_forward_advance(5);
    m.record_forward_advance(2);
    m.record_forward_advance(9);
    assert_eq!(m.confirmation_lag_current, 9); // gauge: last sample
    assert_eq!(m.confirmation_lag_max, 9);
    assert_eq!(m.confirmation_lag_sum, 16);
    assert_eq!(m.visual_frames, 3);
}

#[test]
fn record_checksum_comparison_splits_matches_and_mismatches() {
    let mut m = SessionMetrics::new();
    m.record_checksum_comparison(true);
    m.record_checksum_comparison(false);
    m.record_checksum_comparison(true);
    assert_eq!(m.checksums_compared, 3);
    assert_eq!(m.checksums_matched, 2);
    assert_eq!(m.checksums_mismatched, 1);
    assert_eq!(
        m.checksums_compared,
        m.checksums_matched + m.checksums_mismatched
    );
}

#[test]
fn high_water_marks_track_the_maximum_observed_length() {
    let mut m = SessionMetrics::new();
    m.observe_event_queue_len(3);
    m.observe_event_queue_len(7);
    m.observe_event_queue_len(4); // shrinking does not lower the mark
    assert_eq!(m.event_queue_high_water, 7);
    m.observe_checksum_history_len(10);
    m.observe_checksum_history_len(2);
    assert_eq!(m.checksum_history_high_water, 10);
}

#[test]
fn stall_prediction_miss_and_wait_recommendation_counters_saturate_up() {
    let mut m = SessionMetrics::new();
    m.record_stall();
    m.record_stall();
    m.record_prediction_misses(4);
    m.record_prediction_misses(1);
    m.record_wait_recommendation();
    assert_eq!(m.stall_count, 2);
    assert_eq!(m.prediction_miss_count, 5);
    assert_eq!(m.wait_recommendations, 1);
}

#[cfg(feature = "json")]
#[test]
fn rollback_histogram_serializes_as_labeled_depth_map() {
    let mut m = SessionMetrics::new();
    m.record_rollback(1);
    m.record_rollback(17);
    let json = m.try_to_json().expect("json serialization succeeds");
    assert_eq!(m.to_json().as_deref(), Some(json.as_str()));
    assert!(json.contains(r#""1":1"#), "{json}");
    assert!(json.contains(r#""17_plus":1"#), "{json}");
    assert!(json.contains(r#""frames_advanced":18"#), "{json}");
}

#[test]
fn socket_metrics_record_send_and_failure_counters() {
    let mut metrics = SocketMetrics::default();
    metrics.record_datagram_sent(7);
    assert_eq!(metrics.datagrams_sent, 1);
    assert_eq!(metrics.bytes_sent, 7);
    assert_eq!(metrics.send_failures, 0);

    metrics.record_send_failure();
    assert_eq!(metrics.send_failures, 1);
    assert_eq!(
        metrics.datagrams_sent, 1,
        "a failure is not a sent datagram"
    );
    assert_eq!(metrics.bytes_sent, 7, "a failure adds no accepted bytes");
}

#[cfg(feature = "json")]
#[test]
fn session_metrics_serializes_kind_breakdown_as_labeled_map() {
    let mut metrics = SessionMetrics::new();
    metrics.record_event_discard(EventKind::Disconnected);
    metrics.record_unknown_source_packet();
    let json = metrics.try_to_json().expect("json serialization succeeds");
    assert_eq!(metrics.to_json().as_deref(), Some(json.as_str()));
    assert!(json.contains(r#""events_discarded_total":1"#), "{json}");
    assert!(json.contains(r#""unknown_source_packets":1"#), "{json}");
    // The per-kind breakdown is a self-describing, snake_case-keyed map.
    assert!(json.contains(r#""disconnected":1"#), "{json}");
    assert!(json.contains(r#""synchronized":0"#), "{json}");

    let expected_pretty =
        serde_json::to_string_pretty(&metrics).expect("reference serialization succeeds");
    assert_eq!(
        metrics
            .try_to_json_pretty()
            .expect("pretty json serialization succeeds"),
        expected_pretty
    );
    assert_eq!(
        metrics.to_json_pretty().as_deref(),
        Some(expected_pretty.as_str())
    );
}

#[test]
fn message_kind_all_len_matches_count() {
    assert_eq!(MessageKind::ALL.len(), MessageKind::COUNT);
}

#[test]
fn message_kind_index_is_bijective_over_all() {
    for (i, kind) in MessageKind::ALL.into_iter().enumerate() {
        assert_eq!(kind.index(), i, "index of {kind:?}");
    }
}

#[test]
fn message_kind_as_str_labels_are_unique_and_nonempty() {
    let mut seen = std::collections::BTreeSet::new();
    for kind in MessageKind::ALL {
        assert!(
            !kind.as_str().is_empty(),
            "kind.as_str() is expected to be non-empty"
        );
        assert!(
            seen.insert(kind.as_str()),
            "duplicate label {}",
            kind.as_str()
        );
    }
    assert_eq!(seen.len(), MessageKind::COUNT);
}

#[test]
fn message_kind_counts_record_get_and_total_saturate() {
    let mut counts = MessageKindCounts::default();
    assert_eq!(counts.total(), 0);
    for kind in MessageKind::ALL {
        assert_eq!(counts.get(kind), 0);
    }
    counts.record(MessageKind::Input);
    counts.record(MessageKind::Input);
    counts.record(MessageKind::KeepAlive);
    assert_eq!(counts.get(MessageKind::Input), 2);
    assert_eq!(counts.get(MessageKind::KeepAlive), 1);
    assert_eq!(counts.get(MessageKind::SyncRequest), 0);
    // The total is the sum across every category.
    assert_eq!(counts.total(), 3);
}

#[test]
fn peer_metrics_default_is_zero() {
    let m = PeerMetrics::default();
    assert_eq!(m.bytes_sent, 0);
    assert_eq!(m.bytes_received, 0);
    assert_eq!(m.packets_sent, 0);
    assert_eq!(m.packets_received, 0);
    assert_eq!(m.messages_sent_by_kind.total(), 0);
    assert_eq!(m.messages_received_by_kind.total(), 0);
    assert_eq!(m.input_bytes_pre_compression, 0);
    assert_eq!(m.input_bytes_post_compression, 0);
    assert_eq!(m.portability_risk_messages_sent, 0);
    assert_eq!(m.fragmentation_risk_messages_sent, 0);
    assert_eq!(m.pending_output_len, 0);
    assert_eq!(m.pending_checksums_len, 0);
    assert_eq!(m.ping_ms, 0);
    assert_eq!(m.remote_frame_advantage, 0);
    assert_eq!(m.average_frame_advantage, 0);
}

#[cfg(feature = "json")]
#[test]
fn peer_metrics_serializes_kind_breakdown_as_labeled_map() {
    let mut m = PeerMetrics {
        packets_sent: 1,
        portability_risk_messages_sent: 3,
        fragmentation_risk_messages_sent: 2,
        average_frame_advantage: 7,
        ..Default::default()
    };
    m.messages_sent_by_kind.record(MessageKind::Input);
    let json = m.try_to_json().expect("json serialization succeeds");
    assert_eq!(m.to_json().as_deref(), Some(json.as_str()));
    assert!(json.contains(r#""packets_sent":1"#), "{json}");
    assert!(
        json.contains(r#""portability_risk_messages_sent":3"#),
        "{json}"
    );
    assert!(
        json.contains(r#""fragmentation_risk_messages_sent":2"#),
        "{json}"
    );
    assert!(json.contains(r#""average_frame_advantage":7"#), "{json}");
    // The per-kind breakdown is a self-describing, snake_case-keyed map.
    assert!(json.contains(r#""input":1"#), "{json}");
    assert!(json.contains(r#""keep_alive":0"#), "{json}");

    let expected_pretty =
        serde_json::to_string_pretty(&m).expect("reference serialization succeeds");
    assert_eq!(
        m.try_to_json_pretty()
            .expect("pretty json serialization succeeds"),
        expected_pretty
    );
    assert_eq!(
        m.to_json_pretty().as_deref(),
        Some(expected_pretty.as_str())
    );
}

#[cfg(all(feature = "hot-join", feature = "json"))]
#[test]
fn hot_join_metrics_fallible_and_compatibility_json_match() {
    let metrics = HotJoinMetrics {
        completed: true,
        polls_to_running: 3,
        millis_to_running: 12,
    };
    let expected_compact =
        serde_json::to_string(&metrics).expect("reference serialization succeeds");
    let expected_pretty =
        serde_json::to_string_pretty(&metrics).expect("reference serialization succeeds");
    assert_eq!(
        metrics.try_to_json().expect("hot-join metrics serialize"),
        expected_compact
    );
    assert_eq!(
        metrics.to_json().as_deref(),
        Some(expected_compact.as_str())
    );
    assert_eq!(
        metrics
            .try_to_json_pretty()
            .expect("hot-join metrics serialize prettily"),
        expected_pretty
    );
    assert_eq!(
        metrics.to_json_pretty().as_deref(),
        Some(expected_pretty.as_str())
    );
}
