use super::*;

#[test]
fn sync_health_in_sync_equality() {
    let a = SyncHealth::InSync;
    let b = SyncHealth::InSync;
    assert_eq!(a, b);
}

#[test]
fn sync_health_pending_equality() {
    let a = SyncHealth::Pending;
    let b = SyncHealth::Pending;
    assert_eq!(a, b);
}

#[test]
fn sync_health_desync_equality() {
    let a = SyncHealth::DesyncDetected {
        frame: Frame::new(10),
        local_checksum: 0x1234,
        remote_checksum: 0x5678,
    };
    let b = SyncHealth::DesyncDetected {
        frame: Frame::new(10),
        local_checksum: 0x1234,
        remote_checksum: 0x5678,
    };
    assert_eq!(a, b);
}

#[test]
fn sync_health_desync_inequality() {
    let a = SyncHealth::DesyncDetected {
        frame: Frame::new(10),
        local_checksum: 0x1234,
        remote_checksum: 0x5678,
    };
    let b = SyncHealth::DesyncDetected {
        frame: Frame::new(10),
        local_checksum: 0x1234,
        remote_checksum: 0x9999, // Different checksum
    };
    assert_ne!(a, b);
}

#[test]
fn sync_health_different_variants_not_equal() {
    let in_sync = SyncHealth::InSync;
    let pending = SyncHealth::Pending;
    let desync = SyncHealth::DesyncDetected {
        frame: Frame::new(10),
        local_checksum: 0x1234,
        remote_checksum: 0x5678,
    };

    assert_ne!(in_sync, pending);
    assert_ne!(in_sync, desync);
    assert_ne!(pending, desync);
}

#[test]
fn sync_health_copy() {
    let original = SyncHealth::DesyncDetected {
        frame: Frame::new(10),
        local_checksum: 0x1234,
        remote_checksum: 0x5678,
    };
    let copied = original;
    assert_eq!(original, copied);
}

#[test]
fn sync_health_debug_format() {
    let in_sync = SyncHealth::InSync;
    let debug_str = format!("{:?}", in_sync);
    assert!(debug_str.contains("InSync"));

    let pending = SyncHealth::Pending;
    let debug_str = format!("{:?}", pending);
    assert!(debug_str.contains("Pending"));

    let desync = SyncHealth::DesyncDetected {
        frame: Frame::new(42),
        local_checksum: 0x1234,
        remote_checksum: 0x5678,
    };
    let debug_str = format!("{:?}", desync);
    assert!(debug_str.contains("DesyncDetected"));
    assert!(debug_str.contains("42"));
}

// ==========================================
// SyncHealth Display Tests
// ==========================================

#[test]
fn sync_health_display_in_sync() {
    assert_eq!(SyncHealth::InSync.to_string(), "InSync");
}

#[test]
fn sync_health_display_pending() {
    assert_eq!(SyncHealth::Pending.to_string(), "Pending");
}

#[test]
fn sync_health_display_desync_detected() {
    let desync = SyncHealth::DesyncDetected {
        frame: Frame::new(42),
        local_checksum: 0x1234,
        remote_checksum: 0x5678,
    };
    let display = desync.to_string();
    assert!(display.starts_with("DesyncDetected("));
    assert!(display.contains("frame=42"));
    assert!(display.contains("local=0x1234"));
    assert!(display.contains("remote=0x5678"));
}
