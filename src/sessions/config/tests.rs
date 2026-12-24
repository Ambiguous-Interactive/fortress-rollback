//! Tests for `sessions::config`.
//!
//! Moved out of `sessions/config.rs` as a behavior-preserving module
//! split (#593). The module path is unchanged.

use super::*;

// ========================================================================
// SaveMode Tests
// ========================================================================

#[test]
fn test_save_mode_default_is_every_frame() {
    let mode = SaveMode::default();
    assert_eq!(mode, SaveMode::EveryFrame);
}

#[test]
fn test_save_mode_equality() {
    assert_eq!(SaveMode::EveryFrame, SaveMode::EveryFrame);
    assert_eq!(SaveMode::Sparse, SaveMode::Sparse);
    assert_ne!(SaveMode::EveryFrame, SaveMode::Sparse);
}

#[test]
fn test_save_mode_debug_format() {
    let every_frame = SaveMode::EveryFrame;
    let sparse = SaveMode::Sparse;
    assert_eq!(format!("{:?}", every_frame), "EveryFrame");
    assert_eq!(format!("{:?}", sparse), "Sparse");
}

#[test]
fn test_save_mode_display() {
    assert_eq!(SaveMode::EveryFrame.to_string(), "EveryFrame");
    assert_eq!(SaveMode::Sparse.to_string(), "Sparse");
}

#[test]
#[allow(clippy::clone_on_copy)] // Verifying the Clone impl itself is the point.
fn test_save_mode_clone() {
    let mode = SaveMode::Sparse;
    // Intentionally using clone to verify Clone trait works
    let cloned = Clone::clone(&mode);
    assert_eq!(mode, cloned);
}

#[test]
fn test_save_mode_copy() {
    let mode = SaveMode::EveryFrame;
    let copied: SaveMode = mode; // Copy
    assert_eq!(mode, copied);
}

// ========================================================================
// InputQueueConfig Tests
// ========================================================================

#[test]
fn test_input_queue_config_presets() {
    let high_latency = InputQueueConfig::high_latency();
    assert_eq!(high_latency.queue_length, 256);

    let minimal = InputQueueConfig::minimal();
    assert_eq!(minimal.queue_length, 32);

    let standard = InputQueueConfig::standard();
    assert_eq!(standard, InputQueueConfig::default());
}

/// Test that standard() explicitly equals INPUT_QUEUE_LENGTH.
///
/// This test catches any accidental hardcoding of the queue length value.
/// Under Kani, INPUT_QUEUE_LENGTH is 7; in production it's 128.
/// The test should pass in both environments.
#[test]
fn test_standard_preset_uses_input_queue_length_constant() {
    let standard = InputQueueConfig::standard();
    assert_eq!(
        standard.queue_length, INPUT_QUEUE_LENGTH,
        "standard() should return INPUT_QUEUE_LENGTH ({}), but got {}. \
             This may indicate a hardcoded value that doesn't account for \
             different build configurations (e.g., Kani vs production).",
        INPUT_QUEUE_LENGTH, standard.queue_length
    );
}

/// Data-driven test: all presets should pass validation.
///
/// Uses a table-driven approach to test all presets consistently.
#[test]
fn test_all_presets_are_valid_configurations() {
    let presets: &[(&str, InputQueueConfig)] = &[
        ("standard", InputQueueConfig::standard()),
        ("high_latency", InputQueueConfig::high_latency()),
        ("minimal", InputQueueConfig::minimal()),
    ];

    for (name, config) in presets {
        assert!(
            config.validate().is_ok(),
            "Preset '{}' with queue_length={} should be valid, but validation failed: {:?}",
            name,
            config.queue_length,
            config.validate()
        );
    }
}

/// Data-driven test: all presets should have valid max_frame_delay.
#[test]
fn test_all_presets_max_frame_delay_is_valid() {
    let presets: &[(&str, InputQueueConfig)] = &[
        ("standard", InputQueueConfig::standard()),
        ("high_latency", InputQueueConfig::high_latency()),
        ("minimal", InputQueueConfig::minimal()),
    ];

    for (name, config) in presets {
        let max_delay = config.max_frame_delay();
        assert!(
            config.validate_frame_delay(max_delay).is_ok(),
            "Preset '{}': max_frame_delay() returned {}, but this is not a valid frame delay \
                 for queue_length={}",
            name,
            max_delay,
            config.queue_length
        );
    }
}

/// Test that hardcoded preset values match their documented values.
///
/// Note: This test uses hardcoded values intentionally for high_latency and minimal
/// because those presets ARE hardcoded in the implementation. This test documents
/// and verifies that contract.
#[test]
fn test_hardcoded_preset_values() {
    // high_latency() is hardcoded to 256 (documented: ~4.3 seconds at 60 FPS)
    assert_eq!(
        InputQueueConfig::high_latency().queue_length,
        256,
        "high_latency() is documented to return queue_length=256"
    );

    // minimal() is hardcoded to 32 (documented: ~0.5 seconds at 60 FPS)
    assert_eq!(
        InputQueueConfig::minimal().queue_length,
        32,
        "minimal() is documented to return queue_length=32"
    );
}

#[test]
fn test_input_queue_config_max_frame_delay() {
    let config = InputQueueConfig { queue_length: 64 };
    assert_eq!(config.max_frame_delay(), 63);

    let config = InputQueueConfig { queue_length: 128 };
    assert_eq!(config.max_frame_delay(), 127);
}

#[test]
fn test_input_queue_config_validate() {
    // Valid configs
    assert!(InputQueueConfig { queue_length: 2 }.validate().is_ok());
    assert!(InputQueueConfig { queue_length: 128 }.validate().is_ok());
    assert!(InputQueueConfig {
        queue_length: usize::MAX,
    }
    .validate()
    .is_ok());

    // Invalid configs
    assert!(InputQueueConfig { queue_length: 0 }.validate().is_err());
    assert!(InputQueueConfig { queue_length: 1 }.validate().is_err());
}

#[test]
fn test_input_queue_config_validate_frame_delay() {
    let config = InputQueueConfig { queue_length: 32 };

    // Valid delays
    assert!(config.validate_frame_delay(0).is_ok());
    assert!(config.validate_frame_delay(31).is_ok());

    // Invalid delays
    assert!(config.validate_frame_delay(32).is_err());
    assert!(config.validate_frame_delay(100).is_err());
}

#[test]
fn test_input_queue_config_display() {
    let config = InputQueueConfig { queue_length: 128 };
    assert_eq!(config.to_string(), "InputQueueConfig { queue_length: 128 }");

    let config = InputQueueConfig { queue_length: 256 };
    assert_eq!(config.to_string(), "InputQueueConfig { queue_length: 256 }");
}

// ========================================================================
// SyncConfig Tests
// ========================================================================

#[test]
fn sync_config_default_values() {
    let config = SyncConfig::default();
    assert_eq!(config.num_sync_packets, 5);
    assert_eq!(config.sync_retry_interval, Duration::from_millis(200));
    assert_eq!(config.sync_timeout, Some(Duration::from_secs(20)));
    assert_eq!(config.running_retry_interval, Duration::from_millis(200));
    assert_eq!(config.keepalive_interval, Duration::from_millis(200));
}

#[test]
fn sync_config_new_equals_default() {
    let new_config = SyncConfig::new();
    let default_config = SyncConfig::default();
    assert_eq!(new_config, default_config);
}

#[test]
fn sync_config_presets_and_maximum_intervals_validate() {
    for config in [
        SyncConfig::default(),
        SyncConfig::lan(),
        SyncConfig::high_latency(),
        SyncConfig::lossy(),
        SyncConfig::mobile(),
        SyncConfig::competitive(),
        SyncConfig::extreme(),
        SyncConfig::stress_test(),
        SyncConfig {
            sync_retry_interval: Duration::MAX,
            sync_timeout: Some(Duration::MAX),
            running_retry_interval: Duration::MAX,
            keepalive_interval: Duration::MAX,
            ..SyncConfig::default()
        },
    ] {
        assert_eq!(config.validate(), Ok(()));
    }
}

#[test]
fn disconnect_timing_accepts_equal_or_disabled_notification_windows() {
    assert_eq!(
        validate_disconnect_timing(Duration::from_secs(2), Duration::from_secs(2)),
        Ok(())
    );
    assert_eq!(
        validate_disconnect_timing(Duration::ZERO, Duration::ZERO),
        Ok(())
    );
}

#[test]
fn sync_config_high_latency_preset() {
    let config = SyncConfig::high_latency();
    assert_eq!(config.num_sync_packets, 5);
    assert_eq!(config.sync_retry_interval, Duration::from_millis(400));
    assert_eq!(config.sync_timeout, Some(Duration::from_secs(10)));
    assert_eq!(config.running_retry_interval, Duration::from_millis(400));
    assert_eq!(config.keepalive_interval, Duration::from_millis(400));
}

#[test]
fn sync_config_lossy_preset() {
    let config = SyncConfig::lossy();
    assert_eq!(config.num_sync_packets, 8);
    assert_eq!(config.sync_retry_interval, Duration::from_millis(200));
    assert_eq!(config.sync_timeout, Some(Duration::from_secs(10)));
    assert_eq!(config.running_retry_interval, Duration::from_millis(200));
    assert_eq!(config.keepalive_interval, Duration::from_millis(200));
}

#[test]
fn sync_config_lan_preset() {
    let config = SyncConfig::lan();
    assert_eq!(config.num_sync_packets, 3);
    assert_eq!(config.sync_retry_interval, Duration::from_millis(100));
    assert_eq!(config.sync_timeout, Some(Duration::from_secs(5)));
    assert_eq!(config.running_retry_interval, Duration::from_millis(100));
    assert_eq!(config.keepalive_interval, Duration::from_millis(100));
}

#[test]
fn sync_config_mobile_preset() {
    let config = SyncConfig::mobile();
    assert_eq!(config.num_sync_packets, 10);
    assert_eq!(config.sync_retry_interval, Duration::from_millis(350));
    assert_eq!(config.sync_timeout, Some(Duration::from_secs(15)));
    assert_eq!(config.running_retry_interval, Duration::from_millis(350));
    assert_eq!(config.keepalive_interval, Duration::from_millis(300));
}

#[test]
fn sync_config_competitive_preset() {
    let config = SyncConfig::competitive();
    assert_eq!(config.num_sync_packets, 4);
    assert_eq!(config.sync_retry_interval, Duration::from_millis(100));
    assert_eq!(config.sync_timeout, Some(Duration::from_secs(3)));
    assert_eq!(config.running_retry_interval, Duration::from_millis(100));
    assert_eq!(config.keepalive_interval, Duration::from_millis(100));
}

#[test]
fn sync_config_extreme_preset() {
    let config = SyncConfig::extreme();
    assert_eq!(config.num_sync_packets, 20);
    assert_eq!(config.sync_retry_interval, Duration::from_millis(250));
    assert_eq!(config.sync_timeout, Some(Duration::from_secs(30)));
    assert_eq!(config.running_retry_interval, Duration::from_millis(250));
    assert_eq!(config.keepalive_interval, Duration::from_millis(200));
}

#[test]
fn sync_config_stress_test_preset() {
    let config = SyncConfig::stress_test();
    assert_eq!(config.num_sync_packets, 40);
    assert_eq!(config.sync_retry_interval, Duration::from_millis(150));
    assert_eq!(config.sync_timeout, Some(Duration::from_secs(60)));
    assert_eq!(config.running_retry_interval, Duration::from_millis(150));
    assert_eq!(config.keepalive_interval, Duration::from_millis(150));
}

#[test]
fn sync_config_equality() {
    let config1 = SyncConfig::default();
    let config2 = SyncConfig::default();
    let config3 = SyncConfig::lan();
    assert_eq!(config1, config2);
    assert_ne!(config1, config3);
}

#[test]
#[allow(clippy::clone_on_copy)] // Testing Clone trait implementation explicitly
fn sync_config_clone() {
    let config = SyncConfig::high_latency();
    let cloned = config.clone();
    assert_eq!(config, cloned);
}

#[test]
fn sync_config_copy() {
    let config = SyncConfig::lossy();
    let copied: SyncConfig = config; // Copy trait
    assert_eq!(config, copied);
}

#[test]
fn sync_config_debug_format() {
    let config = SyncConfig::default();
    let debug_str = format!("{:?}", config);
    assert!(debug_str.contains("SyncConfig"));
    assert!(debug_str.contains("num_sync_packets"));
    assert!(debug_str.contains("sync_retry_interval"));
}

#[test]
fn sync_config_display() {
    // Test the default timeout.
    let config = SyncConfig::default();
    let display_str = config.to_string();
    assert!(display_str.contains("SyncConfig"));
    assert!(display_str.contains("num_sync_packets: 5"));
    assert!(display_str.contains("timeout: 20s"));

    // Test a preset timeout.
    let config = SyncConfig::lan();
    let display_str = config.to_string();
    assert!(display_str.contains("SyncConfig"));
    assert!(display_str.contains("num_sync_packets: 3"));
    assert!(display_str.contains("5s")); // timeout: 5s
}

#[test]
fn sync_config_presets_differ() {
    // Ensure all presets are distinct configurations
    let presets = [
        SyncConfig::default(),
        SyncConfig::high_latency(),
        SyncConfig::lossy(),
        SyncConfig::lan(),
        SyncConfig::mobile(),
        SyncConfig::competitive(),
    ];

    // Check that no two presets are equal (except default and new)
    for (i, preset_a) in presets.iter().enumerate() {
        for (j, preset_b) in presets.iter().enumerate() {
            if i != j {
                assert_ne!(
                    preset_a, preset_b,
                    "Presets at index {} and {} should differ",
                    i, j
                );
            }
        }
    }
}

// ========================================================================
// ProtocolConfig Tests
// ========================================================================

#[test]
fn protocol_config_default_values() {
    let config = ProtocolConfig::default();
    assert_eq!(config.quality_report_interval, Duration::from_millis(200));
    assert_eq!(config.shutdown_delay, Duration::from_secs(5));
    assert_eq!(config.max_checksum_history, 32);
    assert_eq!(config.pending_output_limit, 256);
    assert_eq!(config.sync_retry_warning_threshold, 10);
    assert_eq!(config.sync_duration_warning_ms, 3000);
}

#[test]
fn protocol_config_new_equals_default() {
    let new_config = ProtocolConfig::new();
    let default_config = ProtocolConfig::default();
    assert_eq!(new_config, default_config);
}

#[test]
fn protocol_config_competitive_preset() {
    let config = ProtocolConfig::competitive();
    assert_eq!(config.quality_report_interval, Duration::from_millis(100));
    assert_eq!(config.shutdown_delay, Duration::from_secs(3));
    assert_eq!(config.max_checksum_history, 32);
    assert_eq!(config.pending_output_limit, 256);
    assert_eq!(config.sync_retry_warning_threshold, 10);
    assert_eq!(config.sync_duration_warning_ms, 2000);
}

#[test]
fn protocol_config_high_latency_preset() {
    let config = ProtocolConfig::high_latency();
    assert_eq!(config.quality_report_interval, Duration::from_millis(400));
    assert_eq!(config.shutdown_delay, Duration::from_secs(10));
    assert_eq!(config.max_checksum_history, 64);
    assert_eq!(config.pending_output_limit, 256);
    assert_eq!(config.sync_retry_warning_threshold, 20);
    assert_eq!(config.sync_duration_warning_ms, 10000);
}

#[test]
fn protocol_config_debug_preset() {
    let config = ProtocolConfig::debug();
    assert_eq!(config.quality_report_interval, Duration::from_millis(500));
    assert_eq!(config.shutdown_delay, Duration::from_secs(30));
    assert_eq!(config.max_checksum_history, 128);
    assert_eq!(config.pending_output_limit, 256);
    assert_eq!(config.sync_retry_warning_threshold, 5);
    assert_eq!(config.sync_duration_warning_ms, 1000);
}

#[test]
fn protocol_config_mobile_preset() {
    let config = ProtocolConfig::mobile();
    assert_eq!(config.quality_report_interval, Duration::from_millis(350));
    assert_eq!(config.shutdown_delay, Duration::from_secs(15));
    assert_eq!(config.max_checksum_history, 64);
    assert_eq!(config.pending_output_limit, 256);
    assert_eq!(config.sync_retry_warning_threshold, 25);
    assert_eq!(config.sync_duration_warning_ms, 12000);
}

#[test]
fn protocol_config_equality() {
    let config1 = ProtocolConfig::default();
    let config2 = ProtocolConfig::default();
    let config3 = ProtocolConfig::competitive();
    assert_eq!(config1, config2);
    assert_ne!(config1, config3);
}

#[test]
fn protocol_config_clone() {
    let config = ProtocolConfig::high_latency();
    let cloned = config.clone();
    assert_eq!(config, cloned);
}

#[test]
fn protocol_config_default_has_no_clock() {
    let config = ProtocolConfig::default();
    assert!(config.clock.is_none());
}

#[test]
fn protocol_config_with_clock() {
    let config = ProtocolConfig {
        clock: Some(Arc::new(Instant::now)),
        ..ProtocolConfig::default()
    };
    assert!(config.clock.is_some());
}

#[test]
fn protocol_config_debug_format() {
    let config = ProtocolConfig::default();
    let debug_str = format!("{:?}", config);
    assert!(debug_str.contains("ProtocolConfig"));
    assert!(debug_str.contains("quality_report_interval"));
    assert!(debug_str.contains("shutdown_delay"));
}

#[test]
fn protocol_config_display() {
    // Test default (no seed, system clock)
    let config = ProtocolConfig::default();
    let display_str = config.to_string();
    assert!(display_str.contains("ProtocolConfig"));
    assert!(display_str.contains("checksum_history: 32"));
    assert!(display_str.contains("pending_limit: 256"));
    assert!(display_str.contains("seed: None"));
    assert!(display_str.contains("clock: system"));

    // Test with seed
    let config = ProtocolConfig::deterministic(42);
    let display_str = config.to_string();
    assert!(display_str.contains("ProtocolConfig"));
    assert!(display_str.contains("seed: 42"));
    assert!(display_str.contains("clock: system"));

    // Test with custom clock
    let config = ProtocolConfig {
        clock: Some(Arc::new(Instant::now)),
        ..ProtocolConfig::default()
    };
    let display_str = config.to_string();
    assert!(display_str.contains("clock: custom"));
}

#[test]
fn protocol_config_presets_differ() {
    // Ensure all presets are distinct configurations
    let presets = [
        ProtocolConfig::default(),
        ProtocolConfig::competitive(),
        ProtocolConfig::high_latency(),
        ProtocolConfig::debug(),
        ProtocolConfig::mobile(),
    ];

    for (i, preset_a) in presets.iter().enumerate() {
        for (j, preset_b) in presets.iter().enumerate() {
            if i != j {
                assert_ne!(
                    preset_a, preset_b,
                    "ProtocolConfig presets at index {} and {} should differ",
                    i, j
                );
            }
        }
    }
}

// ========================================================================
// ProtocolConfig Validation Tests
// ========================================================================

#[test]
fn test_protocol_config_validate_default_is_valid() {
    let config = ProtocolConfig::default();
    config.validate().unwrap();
}

#[test]
fn test_protocol_config_validate_all_presets_are_valid() {
    let presets: &[(&str, ProtocolConfig)] = &[
        ("default", ProtocolConfig::default()),
        ("competitive", ProtocolConfig::competitive()),
        ("high_latency", ProtocolConfig::high_latency()),
        ("debug", ProtocolConfig::debug()),
        ("mobile", ProtocolConfig::mobile()),
    ];

    for (name, config) in presets {
        assert!(
            config.validate().is_ok(),
            "Preset '{}' should be valid, but validation failed: {:?}",
            name,
            config.validate()
        );
    }
}

#[test]
fn test_protocol_config_validate_quality_report_interval_valid() {
    // Valid: minimum boundary (1ms)
    let config = ProtocolConfig {
        quality_report_interval: Duration::from_millis(1),
        ..ProtocolConfig::default()
    };
    config.validate().unwrap();

    // Valid: larger user-configured value
    let config = ProtocolConfig {
        quality_report_interval: Duration::from_secs(10),
        ..ProtocolConfig::default()
    };
    config.validate().unwrap();

    // Valid: middle value
    let config = ProtocolConfig {
        quality_report_interval: Duration::from_millis(500),
        ..ProtocolConfig::default()
    };
    config.validate().unwrap();
}

#[test]
fn test_protocol_config_validate_quality_report_interval_too_low() {
    // Invalid: 0ms (below minimum)
    let config = ProtocolConfig {
        quality_report_interval: Duration::from_millis(0),
        ..ProtocolConfig::default()
    };
    let result = config.validate();
    assert!(result.is_err());
    let err = result.unwrap_err();
    assert!(matches!(
        err,
        FortressError::InvalidRequestStructured {
            kind: InvalidRequestKind::DurationConfigOutOfRange {
                field: "quality_report_interval",
                min_ms: 1,
                max_ms: u64::MAX,
                ..
            }
        }
    ));
}

#[test]
fn test_protocol_config_validate_quality_report_interval_accepts_large_values() {
    let config = ProtocolConfig {
        quality_report_interval: Duration::from_millis(10001),
        ..ProtocolConfig::default()
    };
    config.validate().unwrap();
}

#[test]
fn test_protocol_config_validate_shutdown_delay_valid() {
    // Valid: minimum boundary (1ms)
    let config = ProtocolConfig {
        shutdown_delay: Duration::from_millis(1),
        ..ProtocolConfig::default()
    };
    config.validate().unwrap();

    // Valid: larger user-configured value
    let config = ProtocolConfig {
        shutdown_delay: Duration::from_secs(300),
        ..ProtocolConfig::default()
    };
    config.validate().unwrap();

    // Valid: middle value
    let config = ProtocolConfig {
        shutdown_delay: Duration::from_secs(10),
        ..ProtocolConfig::default()
    };
    config.validate().unwrap();
}

#[test]
fn test_protocol_config_validate_shutdown_delay_too_low() {
    // Invalid: 0ms (below minimum)
    let config = ProtocolConfig {
        shutdown_delay: Duration::from_millis(0),
        ..ProtocolConfig::default()
    };
    let result = config.validate();
    assert!(result.is_err());
    let err = result.unwrap_err();
    assert!(matches!(
        err,
        FortressError::InvalidRequestStructured {
            kind: InvalidRequestKind::DurationConfigOutOfRange {
                field: "shutdown_delay",
                min_ms: 1,
                max_ms: u64::MAX,
                ..
            }
        }
    ));
}

#[test]
fn test_protocol_config_validate_shutdown_delay_accepts_large_values() {
    let config = ProtocolConfig {
        shutdown_delay: Duration::from_millis(300001),
        ..ProtocolConfig::default()
    };
    config.validate().unwrap();
}

#[test]
fn test_protocol_config_validate_max_checksum_history_valid() {
    // Valid: minimum boundary (1)
    let config = ProtocolConfig {
        max_checksum_history: 1,
        ..ProtocolConfig::default()
    };
    config.validate().unwrap();

    // Valid: larger user-configured value
    let config = ProtocolConfig {
        max_checksum_history: 1024,
        ..ProtocolConfig::default()
    };
    config.validate().unwrap();

    // Valid: middle value
    let config = ProtocolConfig {
        max_checksum_history: 64,
        ..ProtocolConfig::default()
    };
    config.validate().unwrap();
}

#[test]
fn test_protocol_config_validate_max_checksum_history_too_low() {
    // Invalid: 0 (below minimum)
    let config = ProtocolConfig {
        max_checksum_history: 0,
        ..ProtocolConfig::default()
    };
    let result = config.validate();
    assert!(result.is_err());
    let err = result.unwrap_err();
    assert!(matches!(
        err,
        FortressError::InvalidRequestStructured {
            kind: InvalidRequestKind::ConfigValueOutOfRange {
                field: "max_checksum_history",
                min: 1,
                max: u64::MAX,
                ..
            }
        }
    ));
}

#[test]
fn test_protocol_config_validate_max_checksum_history_accepts_large_values() {
    let config = ProtocolConfig {
        max_checksum_history: usize::MAX,
        ..ProtocolConfig::default()
    };
    config.validate().unwrap();
}

#[test]
fn test_protocol_config_validate_pending_output_limit_valid() {
    // Valid: minimum boundary (1)
    let config = ProtocolConfig {
        pending_output_limit: 1,
        ..ProtocolConfig::default()
    };
    config.validate().unwrap();

    // Valid: maximum user-configured value
    let config = ProtocolConfig {
        pending_output_limit: ProtocolConfig::MAX_PENDING_OUTPUT_LIMIT,
        ..ProtocolConfig::default()
    };
    config.validate().unwrap();

    // Valid: middle value
    let config = ProtocolConfig {
        pending_output_limit: 256,
        ..ProtocolConfig::default()
    };
    config.validate().unwrap();
}

#[test]
fn test_protocol_config_validate_pending_output_limit_too_low() {
    // Invalid: 0 (below minimum)
    let config = ProtocolConfig {
        pending_output_limit: 0,
        ..ProtocolConfig::default()
    };
    let result = config.validate();
    assert!(result.is_err());
    let err = result.unwrap_err();
    assert!(matches!(
        err,
        FortressError::InvalidRequestStructured {
            kind: InvalidRequestKind::ConfigValueOutOfRange {
                field: "pending_output_limit",
                min: 1,
                max,
                ..
            }
        } if max == ProtocolConfig::MAX_PENDING_OUTPUT_LIMIT as u64
    ));
}

#[test]
fn test_protocol_config_validate_pending_output_limit_too_high() {
    let config = ProtocolConfig {
        pending_output_limit: ProtocolConfig::MAX_PENDING_OUTPUT_LIMIT + 1,
        ..ProtocolConfig::default()
    };
    let result = config.validate();
    assert!(result.is_err());
    assert!(matches!(
        result,
        Err(FortressError::InvalidRequestStructured {
            kind: InvalidRequestKind::ConfigValueOutOfRange {
                field: "pending_output_limit",
                min: 1,
                max,
                actual,
            }
        }) if max == ProtocolConfig::MAX_PENDING_OUTPUT_LIMIT as u64
            && actual == (ProtocolConfig::MAX_PENDING_OUTPUT_LIMIT + 1) as u64
    ));

    let config = ProtocolConfig {
        pending_output_limit: usize::MAX,
        ..ProtocolConfig::default()
    };
    assert!(config.validate().is_err());
}

#[test]
fn test_protocol_config_validate_sync_retry_warning_threshold_valid() {
    // Valid: minimum boundary (1)
    let config = ProtocolConfig {
        sync_retry_warning_threshold: 1,
        ..ProtocolConfig::default()
    };
    config.validate().unwrap();

    // Valid: larger user-configured value
    let config = ProtocolConfig {
        sync_retry_warning_threshold: 1000,
        ..ProtocolConfig::default()
    };
    config.validate().unwrap();

    // Valid: middle value
    let config = ProtocolConfig {
        sync_retry_warning_threshold: 25,
        ..ProtocolConfig::default()
    };
    config.validate().unwrap();
}

#[test]
fn test_protocol_config_validate_sync_retry_warning_threshold_too_low() {
    // Invalid: 0 (below minimum)
    let config = ProtocolConfig {
        sync_retry_warning_threshold: 0,
        ..ProtocolConfig::default()
    };
    let result = config.validate();
    assert!(result.is_err());
    let err = result.unwrap_err();
    assert!(matches!(
        err,
        FortressError::InvalidRequestStructured {
            kind: InvalidRequestKind::ConfigValueOutOfRange {
                field: "sync_retry_warning_threshold",
                min: 1,
                max: u64::MAX,
                ..
            }
        }
    ));
}

#[test]
fn test_protocol_config_validate_sync_retry_warning_threshold_accepts_large_values() {
    let config = ProtocolConfig {
        sync_retry_warning_threshold: u32::MAX,
        ..ProtocolConfig::default()
    };
    config.validate().unwrap();
}

#[test]
fn test_protocol_config_validate_sync_duration_warning_ms_valid() {
    // Valid: minimum boundary (1)
    let config = ProtocolConfig {
        sync_duration_warning_ms: 1,
        ..ProtocolConfig::default()
    };
    config.validate().unwrap();

    // Valid: larger user-configured value
    let config = ProtocolConfig {
        sync_duration_warning_ms: 300000,
        ..ProtocolConfig::default()
    };
    config.validate().unwrap();

    // Valid: middle value
    let config = ProtocolConfig {
        sync_duration_warning_ms: 5000,
        ..ProtocolConfig::default()
    };
    config.validate().unwrap();
}

#[test]
fn test_protocol_config_validate_sync_duration_warning_ms_too_low() {
    // Invalid: 0 (below minimum)
    let config = ProtocolConfig {
        sync_duration_warning_ms: 0,
        ..ProtocolConfig::default()
    };
    let result = config.validate();
    assert!(result.is_err());
    let err = result.unwrap_err();
    assert!(matches!(
        err,
        FortressError::InvalidRequestStructured {
            kind: InvalidRequestKind::ConfigValueOutOfRange {
                field: "sync_duration_warning_ms",
                min: 1,
                max: u64::MAX,
                ..
            }
        }
    ));
}

#[test]
fn test_protocol_config_validate_sync_duration_warning_ms_accepts_large_values() {
    let config = ProtocolConfig {
        sync_duration_warning_ms: u128::MAX,
        ..ProtocolConfig::default()
    };
    config.validate().unwrap();
}

#[test]
fn test_protocol_config_validate_input_history_multiplier_valid() {
    // Valid: minimum boundary (1)
    let config = ProtocolConfig {
        input_history_multiplier: 1,
        ..ProtocolConfig::default()
    };
    config.validate().unwrap();

    // Valid: larger user-configured value
    let config = ProtocolConfig {
        input_history_multiplier: 16,
        ..ProtocolConfig::default()
    };
    config.validate().unwrap();

    // Valid: middle value
    let config = ProtocolConfig {
        input_history_multiplier: 4,
        ..ProtocolConfig::default()
    };
    config.validate().unwrap();
}

#[test]
fn test_protocol_config_validate_input_history_multiplier_too_low() {
    // Invalid: 0 (below minimum)
    let config = ProtocolConfig {
        input_history_multiplier: 0,
        ..ProtocolConfig::default()
    };
    let result = config.validate();
    assert!(result.is_err());
    let err = result.unwrap_err();
    assert!(matches!(
        err,
        FortressError::InvalidRequestStructured {
            kind: InvalidRequestKind::ConfigValueOutOfRange {
                field: "input_history_multiplier",
                min: 1,
                max: u64::MAX,
                ..
            }
        }
    ));
}

#[test]
fn test_protocol_config_validate_input_history_multiplier_accepts_large_values() {
    let config = ProtocolConfig {
        input_history_multiplier: usize::MAX,
        ..ProtocolConfig::default()
    };
    config.validate().unwrap();
}

#[test]
fn test_protocol_config_validate_multiple_invalid_fields() {
    // Test that validation stops at the first invalid field
    // (quality_report_interval is checked first)
    let config = ProtocolConfig {
        quality_report_interval: Duration::from_millis(0), // Invalid
        shutdown_delay: Duration::from_millis(0),          // Also invalid
        max_checksum_history: 0,                           // Also invalid
        ..ProtocolConfig::default()
    };
    let result = config.validate();
    assert!(result.is_err());
    let err = result.unwrap_err();
    // Should report the first field that failed (quality_report_interval)
    assert!(matches!(
        err,
        FortressError::InvalidRequestStructured {
            kind: InvalidRequestKind::DurationConfigOutOfRange {
                field: "quality_report_interval",
                ..
            }
        }
    ));
}

#[test]
fn test_protocol_config_validate_all_fields_at_boundaries() {
    // Test a config with all fields at their minimum valid values
    let config = ProtocolConfig {
        quality_report_interval: Duration::from_millis(1),
        shutdown_delay: Duration::from_millis(1),
        max_checksum_history: 1,
        pending_output_limit: 1,
        sync_retry_warning_threshold: 1,
        sync_duration_warning_ms: 1,
        input_history_multiplier: 1,
        protocol_rng_seed: None,
        clock: None,
    };
    config.validate().unwrap();

    // Test a config with large user-configured values
    let config = ProtocolConfig {
        quality_report_interval: Duration::from_secs(u64::MAX),
        shutdown_delay: Duration::from_secs(u64::MAX),
        max_checksum_history: usize::MAX,
        pending_output_limit: ProtocolConfig::MAX_PENDING_OUTPUT_LIMIT,
        sync_retry_warning_threshold: u32::MAX,
        sync_duration_warning_ms: u128::MAX,
        input_history_multiplier: usize::MAX,
        protocol_rng_seed: None,
        clock: None,
    };
    config.validate().unwrap();
}

// ========================================================================
// ProtocolConfig Deterministic RNG Seed Tests
// ========================================================================

#[test]
fn test_protocol_config_deterministic_preset() {
    let config = ProtocolConfig::deterministic(12345);
    assert_eq!(config.protocol_rng_seed, Some(12345));
    // Other fields should be default
    assert_eq!(
        config.quality_report_interval,
        ProtocolConfig::default().quality_report_interval
    );
}

#[test]
fn test_protocol_config_deterministic_different_seeds() {
    let config1 = ProtocolConfig::deterministic(1);
    let config2 = ProtocolConfig::deterministic(2);
    assert_ne!(config1.protocol_rng_seed, config2.protocol_rng_seed);
}

#[test]
fn test_protocol_config_default_has_no_seed() {
    let config = ProtocolConfig::default();
    assert_eq!(config.protocol_rng_seed, None);
}

#[test]
fn test_protocol_config_all_presets_have_no_seed() {
    // All presets except deterministic() should have no seed
    assert_eq!(ProtocolConfig::competitive().protocol_rng_seed, None);
    assert_eq!(ProtocolConfig::high_latency().protocol_rng_seed, None);
    assert_eq!(ProtocolConfig::debug().protocol_rng_seed, None);
    assert_eq!(ProtocolConfig::mobile().protocol_rng_seed, None);
}

#[test]
fn test_protocol_config_seed_validates_ok() {
    // Config with seed should validate successfully
    let config = ProtocolConfig::deterministic(42);
    config.validate().unwrap();
}

// ========================================================================
// SpectatorConfig Tests
// ========================================================================

#[test]
fn spectator_config_default_values() {
    let config = SpectatorConfig::default();
    assert_eq!(config.buffer_size, 60);
    assert_eq!(config.catchup_speed, 1);
    assert_eq!(config.max_frames_behind, 10);
    assert_eq!(config.stream_delay, 0);
    assert!(!config.enable_rewind);
}

#[test]
fn spectator_config_presets_have_default_stream_and_rewind() {
    // All presets keep the additive fields at their defaults so existing
    // behavior is unchanged when opting into a preset.
    for config in [
        SpectatorConfig::fast_paced(),
        SpectatorConfig::slow_connection(),
        SpectatorConfig::local(),
        SpectatorConfig::broadcast(),
        SpectatorConfig::mobile(),
    ] {
        assert_eq!(config.stream_delay, 0);
        assert!(!config.enable_rewind);
    }
}

#[test]
fn spectator_config_new_fields_settable() {
    let config = SpectatorConfig {
        stream_delay: 8,
        enable_rewind: true,
        ..SpectatorConfig::default()
    };
    assert_eq!(config.stream_delay, 8);
    assert!(config.enable_rewind);
    // Differs from default because of the new fields.
    assert_ne!(config, SpectatorConfig::default());
}

#[test]
fn spectator_config_validate_accepts_large_user_configured_values() {
    let config = SpectatorConfig {
        buffer_size: usize::MAX,
        stream_delay: usize::MAX - 1,
        catchup_speed: usize::MAX,
        max_frames_behind: usize::MAX,
        ..SpectatorConfig::default()
    };

    config.validate().unwrap();
}

#[test]
fn spectator_config_validate_accepts_zero_catchup_speed() {
    // catchup_speed == 0 is documented compat and must remain valid.
    let config = SpectatorConfig {
        catchup_speed: 0,
        ..SpectatorConfig::default()
    };

    config.validate().unwrap();
}

#[test]
fn spectator_config_validate_accepts_all_presets() {
    // None of the shipped presets may be rejected by the new range checks.
    for config in [
        SpectatorConfig::default(),
        SpectatorConfig::new(),
        SpectatorConfig::fast_paced(),
        SpectatorConfig::slow_connection(),
        SpectatorConfig::local(),
        SpectatorConfig::broadcast(),
    ] {
        config
            .validate()
            .unwrap_or_else(|e| panic!("preset {:?} should validate: {:?}", config, e));
    }
}

#[test]
fn spectator_config_new_equals_default() {
    let new_config = SpectatorConfig::new();
    let default_config = SpectatorConfig::default();
    assert_eq!(new_config, default_config);
}

#[test]
fn spectator_config_fast_paced_preset() {
    let config = SpectatorConfig::fast_paced();
    assert_eq!(config.buffer_size, 90);
    assert_eq!(config.catchup_speed, 2);
    assert_eq!(config.max_frames_behind, 15);
}

#[test]
fn spectator_config_slow_connection_preset() {
    let config = SpectatorConfig::slow_connection();
    assert_eq!(config.buffer_size, 120);
    assert_eq!(config.catchup_speed, 1);
    assert_eq!(config.max_frames_behind, 20);
}

#[test]
fn spectator_config_local_preset() {
    let config = SpectatorConfig::local();
    assert_eq!(config.buffer_size, 30);
    assert_eq!(config.catchup_speed, 2);
    assert_eq!(config.max_frames_behind, 5);
}

#[test]
fn spectator_config_broadcast_preset() {
    let config = SpectatorConfig::broadcast();
    assert_eq!(config.buffer_size, 180);
    assert_eq!(config.catchup_speed, 1);
    assert_eq!(config.max_frames_behind, 30);
}

#[test]
fn spectator_config_mobile_preset() {
    let config = SpectatorConfig::mobile();
    assert_eq!(config.buffer_size, 120);
    assert_eq!(config.catchup_speed, 1);
    assert_eq!(config.max_frames_behind, 25);
}

#[test]
fn spectator_config_display() {
    let config = SpectatorConfig::default();
    let display_str = config.to_string();
    assert!(display_str.contains("SpectatorConfig"));
    assert!(display_str.contains("buffer: 60"));
    assert!(display_str.contains("catchup_speed: 1"));
    assert!(display_str.contains("max_behind: 10"));
    assert!(display_str.contains("stream_delay: 0"));
    assert!(display_str.contains("enable_rewind: false"));

    let config = SpectatorConfig::broadcast();
    let display_str = config.to_string();
    assert!(display_str.contains("buffer: 180"));
    assert!(display_str.contains("max_behind: 30"));

    let config = SpectatorConfig {
        stream_delay: 7,
        enable_rewind: true,
        ..SpectatorConfig::default()
    };
    let display_str = config.to_string();
    assert!(display_str.contains("stream_delay: 7"));
    assert!(display_str.contains("enable_rewind: true"));
}

#[test]
fn spectator_config_equality() {
    let config1 = SpectatorConfig::default();
    let config2 = SpectatorConfig::default();
    let config3 = SpectatorConfig::broadcast();
    assert_eq!(config1, config2);
    assert_ne!(config1, config3);
}

#[test]
#[allow(clippy::clone_on_copy)]
fn spectator_config_clone() {
    let config = SpectatorConfig::fast_paced();
    let cloned = config.clone();
    assert_eq!(config, cloned);
}

#[test]
fn spectator_config_copy() {
    let config = SpectatorConfig::local();
    let copied: SpectatorConfig = config;
    assert_eq!(config, copied);
}

#[test]
fn spectator_config_debug_format() {
    let config = SpectatorConfig::default();
    let debug_str = format!("{:?}", config);
    assert!(debug_str.contains("SpectatorConfig"));
    assert!(debug_str.contains("buffer_size"));
    assert!(debug_str.contains("catchup_speed"));
}
