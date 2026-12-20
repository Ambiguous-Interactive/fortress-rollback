use super::*;

#[test]
fn test_network_stats_default() {
    let stats = NetworkStats::default();
    assert_eq!(stats.send_queue_len, 0);
    assert_eq!(stats.ping, 0);
    assert_eq!(stats.kbps_sent, 0);
    assert_eq!(stats.local_frames_behind, 0);
    assert_eq!(stats.remote_frames_behind, 0);
    assert_eq!(stats.last_compared_frame, None);
    assert_eq!(stats.local_checksum, None);
    assert_eq!(stats.remote_checksum, None);
    assert_eq!(stats.checksums_match, None);
}

#[test]
fn test_network_stats_new() {
    let stats = NetworkStats::new();
    assert_eq!(stats.send_queue_len, 0);
    assert_eq!(stats.ping, 0);
    assert_eq!(stats.kbps_sent, 0);
    assert_eq!(stats.local_frames_behind, 0);
    assert_eq!(stats.remote_frames_behind, 0);
    assert_eq!(stats.last_compared_frame, None);
    assert_eq!(stats.local_checksum, None);
    assert_eq!(stats.remote_checksum, None);
    assert_eq!(stats.checksums_match, None);
}

#[test]
fn test_network_stats_debug() {
    let stats = NetworkStats {
        send_queue_len: 5,
        ping: 100,
        kbps_sent: 50,
        local_frames_behind: 2,
        remote_frames_behind: -1,
        last_compared_frame: None,
        local_checksum: None,
        remote_checksum: None,
        checksums_match: None,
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
        last_compared_frame: Some(Frame::new(42)),
        local_checksum: Some(12345),
        remote_checksum: Some(12345),
        checksums_match: Some(true),
    };
    let cloned = stats;
    assert_eq!(cloned.send_queue_len, 10);
    assert_eq!(cloned.ping, 50);
    assert_eq!(cloned.kbps_sent, 100);
    assert_eq!(cloned.local_frames_behind, 3);
    assert_eq!(cloned.remote_frames_behind, -2);
    assert_eq!(cloned.last_compared_frame, Some(Frame::new(42)));
    assert_eq!(cloned.local_checksum, Some(12345));
    assert_eq!(cloned.remote_checksum, Some(12345));
    assert_eq!(cloned.checksums_match, Some(true));
}

#[test]
fn test_network_stats_negative_frames_behind() {
    let stats = NetworkStats {
        send_queue_len: 0,
        ping: 0,
        kbps_sent: 0,
        local_frames_behind: -5,
        remote_frames_behind: 5,
        last_compared_frame: None,
        local_checksum: None,
        remote_checksum: None,
        checksums_match: None,
    };
    assert_eq!(stats.local_frames_behind, -5);
    assert_eq!(stats.remote_frames_behind, 5);
}

#[test]
fn test_network_stats_checksum_fields() {
    let stats = NetworkStats {
        send_queue_len: 0,
        ping: 0,
        kbps_sent: 0,
        local_frames_behind: 0,
        remote_frames_behind: 0,
        last_compared_frame: Some(Frame::new(100)),
        local_checksum: Some(0xDEAD_BEEF),
        remote_checksum: Some(0xCAFE_BABE),
        checksums_match: Some(false),
    };
    assert_eq!(stats.last_compared_frame, Some(Frame::new(100)));
    assert_eq!(stats.local_checksum, Some(0xDEAD_BEEF));
    assert_eq!(stats.remote_checksum, Some(0xCAFE_BABE));
    assert_eq!(stats.checksums_match, Some(false));
}

// ==========================================================================
// Display Tests
// ==========================================================================

#[test]
fn test_network_stats_display_without_checksum() {
    let stats = NetworkStats {
        send_queue_len: 5,
        ping: 100,
        kbps_sent: 50,
        local_frames_behind: 2,
        remote_frames_behind: -1,
        last_compared_frame: None,
        local_checksum: None,
        remote_checksum: None,
        checksums_match: None,
    };
    let display = format!("{}", stats);
    assert!(display.starts_with("NetworkStats {"));
    assert!(display.contains("ping: 100ms"));
    assert!(display.contains("queue: 5"));
    assert!(display.contains("kbps: 50"));
    assert!(display.contains("local_behind: 2"));
    assert!(display.contains("remote_behind: -1"));
    // Should not include checksum fields when all are None
    assert!(!display.contains("local_checksum"));
}

#[test]
fn test_network_stats_display_with_checksum() {
    let stats = NetworkStats {
        send_queue_len: 3,
        ping: 50,
        kbps_sent: 100,
        local_frames_behind: 0,
        remote_frames_behind: 0,
        last_compared_frame: Some(Frame::new(42)),
        local_checksum: Some(0xDEAD_BEEF_CAFE_BABE),
        remote_checksum: Some(0x1234_5678_9ABC_DEF0),
        checksums_match: Some(true),
    };
    let display = format!("{}", stats);
    assert!(display.contains("ping: 50ms"));
    assert!(display.contains("last_compared_frame: 42"));
    assert!(display.contains("local_checksum: 0xdeadbeefcafebabe"));
    assert!(display.contains("remote_checksum: 0x123456789abcdef0"));
    assert!(display.contains("checksums_match: true"));
}

#[test]
fn test_network_stats_display_checksum_mismatch() {
    let stats = NetworkStats {
        send_queue_len: 0,
        ping: 0,
        kbps_sent: 0,
        local_frames_behind: 0,
        remote_frames_behind: 0,
        last_compared_frame: Some(Frame::new(100)),
        local_checksum: Some(0xAAAA),
        remote_checksum: Some(0xBBBB),
        checksums_match: Some(false),
    };
    let display = format!("{}", stats);
    assert!(display.contains("checksums_match: false"));
}

#[test]
fn test_network_stats_display_partial_checksum() {
    // Test when only some checksum fields are set
    let stats = NetworkStats {
        send_queue_len: 0,
        ping: 0,
        kbps_sent: 0,
        local_frames_behind: 0,
        remote_frames_behind: 0,
        last_compared_frame: Some(Frame::new(50)),
        local_checksum: None,
        remote_checksum: None,
        checksums_match: None,
    };
    let display = format!("{}", stats);
    // Should still include checksum section because last_compared_frame is Some
    assert!(display.contains("last_compared_frame: 50"));
    assert!(display.contains("local_checksum: None"));
}
