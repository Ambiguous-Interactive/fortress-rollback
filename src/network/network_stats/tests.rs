use super::*;

#[test]
fn test_network_stats_default() {
    let stats = NetworkStats::default();
    assert_eq!(stats.send_queue_len, 0);
    assert_eq!(stats.ping, 0);
    assert_eq!(stats.kbps_sent, 0);
    assert_eq!(stats.local_frames_behind, 0);
    assert_eq!(stats.remote_frames_behind, 0);
}

#[test]
fn test_network_stats_new() {
    let stats = NetworkStats::new();
    assert_eq!(stats.send_queue_len, 0);
    assert_eq!(stats.ping, 0);
    assert_eq!(stats.kbps_sent, 0);
    assert_eq!(stats.local_frames_behind, 0);
    assert_eq!(stats.remote_frames_behind, 0);
}

#[test]
fn test_network_stats_debug() {
    let stats = NetworkStats {
        send_queue_len: 5,
        ping: 100,
        kbps_sent: 50,
        local_frames_behind: 2,
        remote_frames_behind: -1,
    };
    let debug = format!("{:?}", stats);
    assert!(debug.contains("NetworkStats"));
    assert!(debug.contains('5'));
    assert!(debug.contains("100"));
    assert!(debug.contains("50"));
}

#[test]
fn test_network_stats_clone() {
    let stats = NetworkStats {
        send_queue_len: 10,
        ping: 50,
        kbps_sent: 100,
        local_frames_behind: 3,
        remote_frames_behind: -2,
    };
    let cloned = stats;
    assert_eq!(cloned.send_queue_len, 10);
    assert_eq!(cloned.ping, 50);
    assert_eq!(cloned.kbps_sent, 100);
    assert_eq!(cloned.local_frames_behind, 3);
    assert_eq!(cloned.remote_frames_behind, -2);
}

#[test]
fn test_network_stats_negative_frames_behind() {
    let stats = NetworkStats {
        send_queue_len: 0,
        ping: 0,
        kbps_sent: 0,
        local_frames_behind: -5,
        remote_frames_behind: 5,
    };
    assert_eq!(stats.local_frames_behind, -5);
    assert_eq!(stats.remote_frames_behind, 5);
}

// ==========================================================================
// Display Tests
// ==========================================================================

#[test]
fn test_network_stats_display() {
    let stats = NetworkStats {
        send_queue_len: 5,
        ping: 100,
        kbps_sent: 50,
        local_frames_behind: 2,
        remote_frames_behind: -1,
    };
    let display = format!("{}", stats);
    assert_eq!(
        display,
        "NetworkStats { ping: 100ms, queue: 5, kbps: 50, local_behind: 2, remote_behind: -1 }"
    );
}
