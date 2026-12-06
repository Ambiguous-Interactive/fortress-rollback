#![cfg(test)]

//! Tests for `telemetry`.
//!
//! Moved out of `telemetry.rs` as a behavior-preserving module split (#593).
//! The module keeps the same `telemetry::tests` path.

use super::*;

#[test]
fn test_violation_severity_ordering() {
    assert!(ViolationSeverity::Warning < ViolationSeverity::Error);
    assert!(ViolationSeverity::Error < ViolationSeverity::Critical);
}

#[test]
fn test_violation_severity_as_str() {
    assert_eq!(ViolationSeverity::Warning.as_str(), "warning");
    assert_eq!(ViolationSeverity::Error.as_str(), "error");
    assert_eq!(ViolationSeverity::Critical.as_str(), "critical");
}

#[test]
fn test_violation_kind_as_str() {
    assert_eq!(ViolationKind::FrameSync.as_str(), "frame_sync");
    assert_eq!(ViolationKind::InputQueue.as_str(), "input_queue");
    assert_eq!(ViolationKind::StateManagement.as_str(), "state_management");
    assert_eq!(ViolationKind::NetworkProtocol.as_str(), "network_protocol");
    assert_eq!(
        ViolationKind::ChecksumMismatch.as_str(),
        "checksum_mismatch"
    );
    assert_eq!(ViolationKind::Configuration.as_str(), "configuration");
    assert_eq!(ViolationKind::InternalError.as_str(), "internal_error");
}

#[test]
fn test_spec_violation_builder() {
    let violation = SpecViolation::new(
        ViolationSeverity::Warning,
        ViolationKind::FrameSync,
        "test message",
        "test.rs:42",
    )
    .with_frame(Frame::new(100))
    .with_context("expected", "10")
    .with_context("actual", "15");

    assert_eq!(violation.severity, ViolationSeverity::Warning);
    assert_eq!(violation.kind, ViolationKind::FrameSync);
    assert_eq!(violation.message, "test message");
    assert_eq!(violation.location, "test.rs:42");
    assert_eq!(violation.frame, Some(Frame::new(100)));
    assert_eq!(violation.context.get("expected"), Some(&"10".to_string()));
    assert_eq!(violation.context.get("actual"), Some(&"15".to_string()));
}

#[test]
fn test_spec_violation_display() {
    let violation = SpecViolation::new(
        ViolationSeverity::Error,
        ViolationKind::InputQueue,
        "missing input",
        "test.rs:10",
    )
    .with_frame(Frame::new(50));

    let display = violation.to_string();
    assert!(display.contains("error"));
    assert!(display.contains("input_queue"));
    assert!(display.contains("missing input"));
    assert!(display.contains("test.rs:10"));
    assert!(display.contains("frame=50"));
}

#[test]
fn test_collecting_observer() {
    let observer = CollectingObserver::new();
    assert!(observer.is_empty(), "observer is expected to be empty");
    assert_eq!(observer.len(), 0);

    let violation1 = SpecViolation::new(
        ViolationSeverity::Warning,
        ViolationKind::FrameSync,
        "first",
        "test.rs:1",
    );
    let violation2 = SpecViolation::new(
        ViolationSeverity::Error,
        ViolationKind::InputQueue,
        "second",
        "test.rs:2",
    );

    observer.on_violation(&violation1);
    observer.on_violation(&violation2);

    assert!(!observer.is_empty(), "observer is expected to be non-empty");
    assert_eq!(observer.len(), 2);
    assert!(observer.has_violation(ViolationKind::FrameSync));
    assert!(observer.has_violation(ViolationKind::InputQueue));
    assert!(!observer.has_violation(ViolationKind::NetworkProtocol));

    assert!(observer.has_severity(ViolationSeverity::Warning));
    assert!(observer.has_severity(ViolationSeverity::Error));
    assert!(!observer.has_severity(ViolationSeverity::Critical));
}

#[test]
fn test_collecting_observer_filter_by_kind() {
    let observer = CollectingObserver::new();

    observer.on_violation(&SpecViolation::new(
        ViolationSeverity::Warning,
        ViolationKind::FrameSync,
        "frame1",
        "test.rs:1",
    ));
    observer.on_violation(&SpecViolation::new(
        ViolationSeverity::Error,
        ViolationKind::InputQueue,
        "input1",
        "test.rs:2",
    ));
    observer.on_violation(&SpecViolation::new(
        ViolationSeverity::Warning,
        ViolationKind::FrameSync,
        "frame2",
        "test.rs:3",
    ));

    let frame_violations = observer.violations_of_kind(ViolationKind::FrameSync);
    assert_eq!(frame_violations.len(), 2);
    assert!(frame_violations
        .iter()
        .all(|v| v.kind == ViolationKind::FrameSync));
}

#[test]
fn test_collecting_observer_filter_by_severity() {
    let observer = CollectingObserver::new();

    observer.on_violation(&SpecViolation::new(
        ViolationSeverity::Warning,
        ViolationKind::FrameSync,
        "warning",
        "test.rs:1",
    ));
    observer.on_violation(&SpecViolation::new(
        ViolationSeverity::Error,
        ViolationKind::InputQueue,
        "error",
        "test.rs:2",
    ));
    observer.on_violation(&SpecViolation::new(
        ViolationSeverity::Critical,
        ViolationKind::InternalError,
        "critical",
        "test.rs:3",
    ));

    let errors_and_above = observer.violations_at_severity(ViolationSeverity::Error);
    assert_eq!(errors_and_above.len(), 2);
    assert!(errors_and_above
        .iter()
        .all(|v| v.severity >= ViolationSeverity::Error));
}

#[test]
fn test_collecting_observer_clear() {
    let observer = CollectingObserver::new();

    observer.on_violation(&SpecViolation::new(
        ViolationSeverity::Warning,
        ViolationKind::FrameSync,
        "test",
        "test.rs:1",
    ));
    assert!(!observer.is_empty(), "observer is expected to be non-empty");

    observer.clear();
    assert!(observer.is_empty(), "observer is expected to be empty");
}

// ==========================================
// CollectingObserver Concurrent Access Tests
// ==========================================

/// Tests that CollectingObserver handles concurrent writes correctly.
/// With parking_lot::Mutex, this should never deadlock or panic.
#[test]
fn test_collecting_observer_concurrent_writes() {
    use std::thread;

    let observer = Arc::new(CollectingObserver::new());
    let mut handles = vec![];

    // Spawn 10 threads, each adding 100 violations
    for thread_id in 0..10 {
        let observer_clone = observer.clone();
        let handle = thread::spawn(move || {
            for i in 0..100 {
                let violation = SpecViolation::new(
                    ViolationSeverity::Warning,
                    ViolationKind::FrameSync,
                    format!("thread {} violation {}", thread_id, i),
                    "concurrent_test.rs:1",
                );
                observer_clone.on_violation(&violation);
            }
        });
        handles.push(handle);
    }

    // Wait for all threads to complete
    for handle in handles {
        handle.join().expect("Thread should not panic");
    }

    // Should have exactly 1000 violations (10 threads * 100 violations)
    assert_eq!(observer.len(), 1000);
}

/// Tests that CollectingObserver handles concurrent reads correctly.
#[test]
fn test_collecting_observer_concurrent_reads() {
    use std::thread;

    let observer = Arc::new(CollectingObserver::new());

    // Add some violations first
    for i in 0..100 {
        observer.on_violation(&SpecViolation::new(
            ViolationSeverity::Warning,
            ViolationKind::FrameSync,
            format!("violation {}", i),
            "test.rs:1",
        ));
    }

    let mut handles = vec![];

    // Spawn 10 threads, each reading violations multiple times
    for _ in 0..10 {
        let observer_clone = observer.clone();
        let handle = thread::spawn(move || {
            for _ in 0..100 {
                let len = observer_clone.len();
                assert_eq!(len, 100);

                let is_empty = observer_clone.is_empty();
                assert!(!is_empty);

                let has_frame_sync = observer_clone.has_violation(ViolationKind::FrameSync);
                assert!(has_frame_sync);

                let violations = observer_clone.violations();
                assert_eq!(violations.len(), 100);
            }
        });
        handles.push(handle);
    }

    // Wait for all threads to complete
    for handle in handles {
        handle.join().expect("Thread should not panic");
    }
}

/// Tests that CollectingObserver handles concurrent reads and writes.
#[test]
fn test_collecting_observer_concurrent_read_write() {
    use std::thread;

    let observer = Arc::new(CollectingObserver::new());
    let mut handles = vec![];

    // Spawn writer threads
    for thread_id in 0..5 {
        let observer_clone = observer.clone();
        let handle = thread::spawn(move || {
            for i in 0..50 {
                let violation = SpecViolation::new(
                    ViolationSeverity::Warning,
                    ViolationKind::FrameSync,
                    format!("write thread {} violation {}", thread_id, i),
                    "concurrent_rw_test.rs:1",
                );
                observer_clone.on_violation(&violation);
            }
        });
        handles.push(handle);
    }

    // Spawn reader threads
    for _ in 0..5 {
        let observer_clone = observer.clone();
        let handle = thread::spawn(move || {
            for _ in 0..100 {
                // These operations should not panic even while other threads are writing
                let _ = observer_clone.len();
                let _ = observer_clone.is_empty();
                let _ = observer_clone.has_violation(ViolationKind::FrameSync);
                let _ = observer_clone.violations();
            }
        });
        handles.push(handle);
    }

    // Wait for all threads to complete
    for handle in handles {
        handle.join().expect("Thread should not panic");
    }

    // Should have exactly 250 violations (5 write threads * 50 violations)
    assert_eq!(observer.len(), 250);
}

/// Tests that parking_lot::Mutex doesn't poison on panic (unlike std::sync::Mutex).
/// This is a key property that ensures the observer remains usable even if a
/// thread panics while holding the lock.
#[test]
fn test_collecting_observer_no_poison_on_panic() {
    use std::thread;

    let observer = Arc::new(CollectingObserver::new());

    // Add a violation before the panic
    observer.on_violation(&SpecViolation::new(
        ViolationSeverity::Warning,
        ViolationKind::FrameSync,
        "before panic",
        "test.rs:1",
    ));

    // Spawn a thread that will panic while using the observer
    // (though parking_lot's operations are so fast it's hard to panic mid-operation)
    let observer_clone = observer.clone();
    let handle = thread::spawn(move || {
        // Use the observer
        let _ = observer_clone.len();
        // Panic
        panic!("intentional panic for testing");
    });

    // Wait for the thread (it should panic)
    let result = handle.join();
    assert!(result.is_err(), "Thread should have panicked");

    // The observer should still be usable (not poisoned)
    // With std::sync::Mutex, this would panic with "PoisonError"
    // With parking_lot::Mutex, this works fine
    assert_eq!(observer.len(), 1);
    assert!(!observer.is_empty(), "observer is expected to be non-empty");

    // Should still be able to add violations
    observer.on_violation(&SpecViolation::new(
        ViolationSeverity::Error,
        ViolationKind::InputQueue,
        "after panic",
        "test.rs:2",
    ));
    assert_eq!(observer.len(), 2);
}

#[test]
fn test_composite_observer() {
    let collector1 = Arc::new(CollectingObserver::new());
    let collector2 = Arc::new(CollectingObserver::new());

    let mut composite = CompositeObserver::new();
    composite.add(collector1.clone());
    composite.add(collector2.clone());

    let violation = SpecViolation::new(
        ViolationSeverity::Warning,
        ViolationKind::FrameSync,
        "test",
        "test.rs:1",
    );

    composite.on_violation(&violation);

    assert_eq!(collector1.len(), 1);
    assert_eq!(collector2.len(), 1);
}

#[test]
fn test_report_violation_macro_basic() {
    let observer = Arc::new(CollectingObserver::new());
    let _scope = push_violation_observer(Arc::clone(&observer) as Arc<dyn ViolationObserver>);
    report_violation!(
        ViolationSeverity::Warning,
        ViolationKind::FrameSync,
        "test message"
    );
    let violations = observer.violations();
    assert_eq!(violations.len(), 1);
    assert_eq!(violations[0].severity, ViolationSeverity::Warning);
    assert_eq!(violations[0].kind, ViolationKind::FrameSync);
    assert_eq!(violations[0].message, "test message");
}

#[test]
fn test_report_violation_macro_with_format() {
    let observer = Arc::new(CollectingObserver::new());
    let _scope = push_violation_observer(Arc::clone(&observer) as Arc<dyn ViolationObserver>);
    let expected = 10;
    let actual = 15;
    report_violation!(
        ViolationSeverity::Warning,
        ViolationKind::FrameSync,
        "mismatch: expected={}, actual={}",
        expected,
        actual
    );
    let violations = observer.violations();
    assert_eq!(violations.len(), 1);
    assert_eq!(violations[0].message, "mismatch: expected=10, actual=15");
}

#[test]
fn test_report_violation_macro_accepts_named_format_args() {
    let observer = Arc::new(CollectingObserver::new());
    let _scope = push_violation_observer(Arc::clone(&observer) as Arc<dyn ViolationObserver>);
    let expected = 10;
    let actual = 15;
    report_violation!(
        ViolationSeverity::Warning,
        ViolationKind::FrameSync,
        "mismatch: expected={expected}, actual={actual}",
        expected = expected,
        actual = actual,
    );
    let violations = observer.violations();
    assert_eq!(violations.len(), 1);
    assert_eq!(violations[0].message, "mismatch: expected=10, actual=15");
}

#[test]
fn test_report_violation_macro_accepts_macro_format_args() {
    let observer = Arc::new(CollectingObserver::new());
    let _scope = push_violation_observer(Arc::clone(&observer) as Arc<dyn ViolationObserver>);
    macro_rules! sample_frame {
        () => {
            42
        };
    }

    report_violation!(
        ViolationSeverity::Warning,
        ViolationKind::FrameSync,
        "sample frame: {}",
        sample_frame!(),
    );
    let violations = observer.violations();
    assert_eq!(violations.len(), 1);
    assert_eq!(violations[0].message, "sample frame: 42");
}

#[test]
fn test_report_violation_macro_with_observer() {
    let observer = CollectingObserver::new();
    // Use the observer directly instead of the macro
    observer.on_violation(&SpecViolation::new(
        ViolationSeverity::Error,
        ViolationKind::InputQueue,
        "test with observer",
        "test.rs:1",
    ));
    assert_eq!(observer.len(), 1);
}

#[test]
fn test_assert_no_violations_macro() {
    let observer = CollectingObserver::new();
    assert_no_violations!(observer);
}

#[test]
fn test_assert_violation_macro() {
    let observer = CollectingObserver::new();
    observer.on_violation(&SpecViolation::new(
        ViolationSeverity::Warning,
        ViolationKind::FrameSync,
        "test",
        "test.rs:1",
    ));
    assert_violation!(observer, ViolationKind::FrameSync);
}

#[test]
fn test_tracing_observer_creation() {
    let observer = TracingObserver::new();
    // Just ensure it doesn't panic when called
    observer.on_violation(&SpecViolation::new(
        ViolationSeverity::Warning,
        ViolationKind::FrameSync,
        "test",
        "test.rs:1",
    ));
    observer.on_violation(&SpecViolation::new(
        ViolationSeverity::Error,
        ViolationKind::InputQueue,
        "test",
        "test.rs:2",
    ));
    observer.on_violation(&SpecViolation::new(
        ViolationSeverity::Critical,
        ViolationKind::InternalError,
        "test",
        "test.rs:3",
    ));
}

#[test]
fn test_report_to_observer_with_some() {
    let observer = Arc::new(CollectingObserver::new());
    let violation = SpecViolation::new(
        ViolationSeverity::Warning,
        ViolationKind::FrameSync,
        "test message",
        "test.rs:1",
    );

    report_to_observer(Some(&observer), &violation);
    assert_eq!(observer.len(), 1);
    assert!(observer.has_violation(ViolationKind::FrameSync));
}

#[test]
fn test_report_to_observer_with_none() {
    // Just ensure it doesn't panic when observer is None
    let violation = SpecViolation::new(
        ViolationSeverity::Warning,
        ViolationKind::FrameSync,
        "test message",
        "test.rs:1",
    );

    let no_observer: Option<&Arc<CollectingObserver>> = None;
    report_to_observer(no_observer, &violation);
    // If we get here without panic, test passes
}

#[test]
fn test_report_violation_to_macro_basic() {
    let collector = Arc::new(CollectingObserver::new());
    let observer: Option<Arc<dyn ViolationObserver>> = Some(collector.clone());
    report_violation_to!(
        &observer,
        ViolationSeverity::Warning,
        ViolationKind::FrameSync,
        "test message"
    );
    let violations = collector.violations();
    assert_eq!(violations.len(), 1);
    assert_eq!(violations[0].message, "test message");
}

#[test]
fn test_report_violation_to_macro_with_format() {
    let collector = Arc::new(CollectingObserver::new());
    let observer: Option<Arc<dyn ViolationObserver>> = Some(collector.clone());
    let expected = 10;
    let actual = 15;
    report_violation_to!(
        &observer,
        ViolationSeverity::Warning,
        ViolationKind::FrameSync,
        "mismatch: expected={}, actual={}",
        expected,
        actual
    );
    let violations = collector.violations();
    assert_eq!(violations.len(), 1);
    assert_eq!(violations[0].message, "mismatch: expected=10, actual=15");
}

#[test]
fn test_report_violation_to_macro_accepts_named_format_args() {
    let observer = Arc::new(CollectingObserver::new());
    let observer_ref: Option<Arc<dyn ViolationObserver>> = Some(observer.clone());
    let expected = 10;
    let actual = 15;

    report_violation_to!(
        &observer_ref,
        ViolationSeverity::Warning,
        ViolationKind::FrameSync,
        "mismatch: expected={expected}, actual={actual}",
        expected = expected,
        actual = actual,
    );

    let violations = observer.violations();
    assert_eq!(violations.len(), 1);
    assert_eq!(violations[0].message, "mismatch: expected=10, actual=15");
}

#[test]
fn test_report_violation_to_macro_accepts_macro_format_args() {
    macro_rules! sample_frame {
        () => {
            42
        };
    }

    let observer = Arc::new(CollectingObserver::new());
    let observer_ref: Option<Arc<dyn ViolationObserver>> = Some(observer.clone());

    report_violation_to!(
        &observer_ref,
        ViolationSeverity::Warning,
        ViolationKind::FrameSync,
        "sample frame: {}",
        sample_frame!(),
    );

    let violations = observer.violations();
    assert_eq!(violations.len(), 1);
    assert_eq!(violations[0].message, "sample frame: 42");
}

#[test]
fn test_report_violation_to_macro_with_none() {
    let observer = Arc::new(CollectingObserver::new());
    let _scope = push_violation_observer(Arc::clone(&observer) as Arc<dyn ViolationObserver>);

    let no_observer: Option<Arc<dyn ViolationObserver>> = None;
    report_violation_to!(
        &no_observer,
        ViolationSeverity::Warning,
        ViolationKind::FrameSync,
        "test message"
    );

    assert!(
        observer.violations().is_empty(),
        "an explicit None observer falls back to the tracing observer, not the thread observer"
    );
}

// ==========================================
// Synchronization Violation Tests
// ==========================================

#[test]
fn test_violation_kind_synchronization_as_str() {
    assert_eq!(ViolationKind::Synchronization.as_str(), "synchronization");
}

#[test]
fn test_synchronization_violation_can_be_created() {
    let observer = Arc::new(CollectingObserver::new());
    let observer_ref: Option<Arc<dyn ViolationObserver>> = Some(observer.clone());

    report_violation_to!(
        &observer_ref,
        ViolationSeverity::Warning,
        ViolationKind::Synchronization,
        "Excessive sync retries: {} requests sent (threshold: {}). Possible high packet loss.",
        15,
        10
    );

    let violations = observer.violations();
    assert_eq!(violations.len(), 1);
    assert_eq!(violations[0].kind, ViolationKind::Synchronization);
    assert_eq!(violations[0].severity, ViolationSeverity::Warning);
    assert!(violations[0].message.contains("Excessive sync retries"));
    assert!(violations[0].message.contains("15"));
    assert!(violations[0].message.contains("10"));
}

#[test]
fn test_synchronization_violation_ordering() {
    // Verify Synchronization is ordered correctly with other variants
    assert!(ViolationKind::FrameSync < ViolationKind::Synchronization);
    assert!(ViolationKind::Invariant < ViolationKind::Synchronization);
}

#[test]
fn test_synchronization_duration_warning() {
    let observer = Arc::new(CollectingObserver::new());
    let observer_ref: Option<Arc<dyn ViolationObserver>> = Some(observer.clone());

    report_violation_to!(
        &observer_ref,
        ViolationSeverity::Warning,
        ViolationKind::Synchronization,
        "Sync duration exceeded threshold: {}ms (threshold: {}ms). Network latency may be high.",
        5000,
        3000
    );

    let violations = observer.violations();
    assert_eq!(violations.len(), 1);
    assert!(violations[0].message.contains("5000ms"));
    assert!(violations[0].message.contains("3000ms"));
}

// ==========================================
// Invariant Checker Tests
// ==========================================

#[test]
fn test_violation_kind_invariant_as_str() {
    assert_eq!(ViolationKind::Invariant.as_str(), "invariant");
}

#[test]
fn test_invariant_violation_new() {
    let violation = InvariantViolation::new("TestType", "value out of range");

    assert_eq!(violation.type_name, "TestType");
    assert_eq!(violation.invariant, "value out of range");
    assert!(violation.details.is_none());
}

#[test]
fn test_invariant_violation_with_details() {
    let violation =
        InvariantViolation::new("Counter", "negative value").with_details("value=-5, expected>=0");

    assert_eq!(violation.type_name, "Counter");
    assert_eq!(violation.invariant, "negative value");
    assert_eq!(violation.details, Some("value=-5, expected>=0".to_string()));
}

#[test]
fn test_invariant_violation_display_without_details() {
    let violation = InvariantViolation::new("Queue", "length exceeds capacity");

    let display = violation.to_string();
    assert!(display.contains("Queue"));
    assert!(display.contains("length exceeds capacity"));
}

#[test]
fn test_invariant_violation_display_with_details() {
    let violation = InvariantViolation::new("Buffer", "overflow").with_details("size=200, max=128");

    let display = violation.to_string();
    assert!(display.contains("Buffer"));
    assert!(display.contains("overflow"));
    assert!(display.contains("size=200, max=128"));
}

#[test]
fn test_invariant_violation_with_checksum_mismatch() {
    let violation = InvariantViolation::new("P2PSession", "checksum mismatch")
        .with_checksum_mismatch(Frame::new(42), PlayerHandle(1), 0xDEAD_BEEF, 0xCAFE_BABE);

    assert_eq!(violation.type_name, "P2PSession");
    assert_eq!(violation.invariant, "checksum mismatch");

    let details = violation.details.as_ref().expect("details should be set");
    assert!(details.contains("Desync at frame 42"));
    assert!(details.contains("player 1"));
    assert!(details.contains("0xdeadbeef"));
    assert!(details.contains("0xcafebabe"));
}

#[test]
fn test_invariant_violation_with_checksum_mismatch_display() {
    let violation = InvariantViolation::new("Session", "desync detected").with_checksum_mismatch(
        Frame::new(100),
        PlayerHandle(2),
        0x1234,
        0x5678,
    );

    let display = violation.to_string();
    assert!(display.contains("Session"));
    assert!(display.contains("desync detected"));
    assert!(display.contains("Desync at frame 100"));
    assert!(display.contains("player 2"));
}

// Test implementation of InvariantChecker for testing
struct TestCheckerOk;

impl InvariantChecker for TestCheckerOk {
    fn check_invariants(&self) -> Result<(), InvariantViolation> {
        Ok(())
    }
}

struct TestCheckerFail {
    message: &'static str,
}

impl InvariantChecker for TestCheckerFail {
    fn check_invariants(&self) -> Result<(), InvariantViolation> {
        Err(InvariantViolation::new("TestCheckerFail", self.message))
    }
}

#[test]
fn test_invariant_checker_trait_ok() {
    let checker = TestCheckerOk;
    checker.check_invariants().unwrap();
}

#[test]
fn test_invariant_checker_trait_fail() {
    let checker = TestCheckerFail {
        message: "test failure",
    };
    let result = checker.check_invariants();
    assert!(result.is_err());
    let violation = result.unwrap_err();
    assert_eq!(violation.type_name, "TestCheckerFail");
    assert_eq!(violation.invariant, "test failure");
}

#[test]
fn test_debug_check_invariants_macro_ok() {
    let observer = Arc::new(CollectingObserver::new());
    let _scope = push_violation_observer(Arc::clone(&observer) as Arc<dyn ViolationObserver>);
    let checker = TestCheckerOk;
    debug_check_invariants!(checker);
    debug_check_invariants!(checker, "with context");
    assert!(
        observer.violations().is_empty(),
        "a passing invariant check must not report a violation"
    );
}

#[test]
#[cfg(any(debug_assertions, feature = "paranoid"))]
fn test_debug_check_invariants_macro_fail_reports_in_debug() {
    let observer = Arc::new(CollectingObserver::new());
    let _scope = push_violation_observer(Arc::clone(&observer) as Arc<dyn ViolationObserver>);
    let checker = TestCheckerFail {
        message: "macro test",
    };
    debug_check_invariants!(checker);
    debug_check_invariants!(checker, "with context");

    let violations = observer.violations();
    assert_eq!(violations.len(), 2);
    for violation in &violations {
        assert_eq!(violation.severity, ViolationSeverity::Critical);
        assert_eq!(violation.kind, ViolationKind::Invariant);
        assert!(
            violation.message.contains("macro test"),
            "message {:?} must carry the invariant text",
            violation.message
        );
    }
    assert!(
        violations[1].message.contains("[context: with context]"),
        "the context overload must include its context: {:?}",
        violations[1].message
    );
}

#[test]
#[cfg(not(any(debug_assertions, feature = "paranoid")))]
fn test_debug_check_invariants_macro_fail_is_noop_without_debug_assertions() {
    let observer = Arc::new(CollectingObserver::new());
    let _scope = push_violation_observer(Arc::clone(&observer) as Arc<dyn ViolationObserver>);
    let checker = TestCheckerFail {
        message: "macro test",
    };
    debug_check_invariants!(checker);
    debug_check_invariants!(checker, "with context");
    assert!(
        observer.violations().is_empty(),
        "the release no-op contract must not report via the debug macro"
    );
}

#[test]
fn test_assert_invariants_macro_ok() {
    let checker = TestCheckerOk;
    // Should not panic
    assert_invariants!(checker);
    assert_invariants!(checker, "with context");
}

// Note: These tests are gated to debug_assertions because assert_invariants!
// is a no-op in release mode for performance reasons.
#[cfg(debug_assertions)]
#[test]
#[should_panic(expected = "Invariant violation")]
fn test_assert_invariants_macro_fail() {
    let checker = TestCheckerFail {
        message: "panic test",
    };
    assert_invariants!(checker);
}

#[cfg(debug_assertions)]
#[test]
#[should_panic(expected = "test context")]
fn test_assert_invariants_macro_fail_with_context() {
    let checker = TestCheckerFail {
        message: "panic test",
    };
    assert_invariants!(checker, "test context");
}

// ==========================================
// try_check_invariants! Macro Tests
// ==========================================

#[test]
fn test_try_check_invariants_macro_ok() {
    let checker = TestCheckerOk;
    let result = try_check_invariants!(checker);
    assert!(result.is_ok());
}

#[test]
fn test_try_check_invariants_macro_ok_with_context() {
    let checker = TestCheckerOk;
    let result = try_check_invariants!(checker, "test context");
    assert!(result.is_ok());
}

#[test]
fn test_try_check_invariants_macro_fail() {
    let checker = TestCheckerFail {
        message: "invariant failed",
    };
    let result = try_check_invariants!(checker);
    assert!(result.is_err());
    assert!(result.unwrap_err().invariant.contains("invariant failed"));
}

#[test]
fn test_try_check_invariants_macro_fail_with_context() {
    let checker = TestCheckerFail {
        message: "invariant failed",
    };
    let result = try_check_invariants!(checker, "my context");
    assert!(result.is_err());
    let err = result.unwrap_err();
    // With context, the error is formatted as a String
    assert!(err.contains("invariant failed"));
    assert!(err.contains("my context"));
}

#[test]
fn test_try_check_invariants_can_use_question_mark() {
    fn check_it<T: InvariantChecker>(item: &T) -> Result<(), InvariantViolation> {
        try_check_invariants!(item)?;
        Ok(())
    }

    let checker_ok = TestCheckerOk;
    assert!(check_it(&checker_ok).is_ok());

    let checker_fail = TestCheckerFail { message: "failed" };
    assert!(check_it(&checker_fail).is_err());
}

// ==========================================
// JSON Serialization Tests
// ==========================================

#[cfg(feature = "json")]
mod json_tests {
    use super::*;

    #[test]
    fn test_violation_severity_serialization() {
        assert_eq!(
            serde_json::to_string(&ViolationSeverity::Warning).unwrap(),
            r#""warning""#
        );
        assert_eq!(
            serde_json::to_string(&ViolationSeverity::Error).unwrap(),
            r#""error""#
        );
        assert_eq!(
            serde_json::to_string(&ViolationSeverity::Critical).unwrap(),
            r#""critical""#
        );
    }

    #[test]
    fn test_violation_kind_serialization() {
        assert_eq!(
            serde_json::to_string(&ViolationKind::FrameSync).unwrap(),
            r#""frame_sync""#
        );
        assert_eq!(
            serde_json::to_string(&ViolationKind::InputQueue).unwrap(),
            r#""input_queue""#
        );
        assert_eq!(
            serde_json::to_string(&ViolationKind::StateManagement).unwrap(),
            r#""state_management""#
        );
        assert_eq!(
            serde_json::to_string(&ViolationKind::NetworkProtocol).unwrap(),
            r#""network_protocol""#
        );
        assert_eq!(
            serde_json::to_string(&ViolationKind::ChecksumMismatch).unwrap(),
            r#""checksum_mismatch""#
        );
        assert_eq!(
            serde_json::to_string(&ViolationKind::Synchronization).unwrap(),
            r#""synchronization""#
        );
        assert_eq!(
            serde_json::to_string(&ViolationKind::Invariant).unwrap(),
            r#""invariant""#
        );
        assert_eq!(
            serde_json::to_string(&ViolationKind::InternalError).unwrap(),
            r#""internal_error""#
        );
        assert_eq!(
            serde_json::to_string(&ViolationKind::Configuration).unwrap(),
            r#""configuration""#
        );
    }

    #[test]
    fn test_spec_violation_json_serialization_basic() {
        let violation = SpecViolation::new(
            ViolationSeverity::Warning,
            ViolationKind::FrameSync,
            "test message",
            "test.rs:42",
        );

        let json = violation.try_to_json().unwrap();
        assert_eq!(violation.to_json().as_deref(), Some(json.as_str()));
        assert!(json.contains(r#""severity":"warning""#));
        assert!(json.contains(r#""kind":"frame_sync""#));
        assert!(json.contains(r#""message":"test message""#));
        assert!(json.contains(r#""location":"test.rs:42""#));
        // frame should be null when not set
        assert!(json.contains(r#""frame":null"#));
    }

    #[test]
    fn test_spec_violation_json_serialization_with_frame() {
        let violation = SpecViolation::new(
            ViolationSeverity::Error,
            ViolationKind::InputQueue,
            "missing input",
            "queue.rs:100",
        )
        .with_frame(Frame::new(42));

        let json = violation.try_to_json().unwrap();
        assert_eq!(violation.to_json().as_deref(), Some(json.as_str()));
        assert!(json.contains(r#""frame":42"#));
        // Verify it's a number, not a string
        assert!(!json.contains(r#""frame":"42""#));
    }

    #[test]
    fn test_spec_violation_json_serialization_with_null_frame() {
        let violation = SpecViolation::new(
            ViolationSeverity::Warning,
            ViolationKind::FrameSync,
            "test",
            "test.rs:1",
        )
        .with_frame(Frame::NULL);

        let json = violation.to_json().unwrap();
        // NULL frame should serialize as null, not as -1
        assert!(json.contains(r#""frame":null"#));
    }

    #[test]
    fn test_spec_violation_json_serialization_with_context() {
        let violation = SpecViolation::new(
            ViolationSeverity::Critical,
            ViolationKind::ChecksumMismatch,
            "checksum mismatch",
            "sync.rs:50",
        )
        .with_frame(Frame::new(100))
        .with_context("expected", "0x12345678")
        .with_context("actual", "0x87654321");

        let json = violation.to_json().unwrap();
        assert!(json.contains(r#""severity":"critical""#));
        assert!(json.contains(r#""frame":100"#));
        // Context should be serialized as an object
        assert!(json.contains(r#""expected":"0x12345678""#));
        assert!(json.contains(r#""actual":"0x87654321""#));
    }

    #[test]
    fn test_spec_violation_to_json_pretty() {
        let violation = SpecViolation::new(
            ViolationSeverity::Warning,
            ViolationKind::FrameSync,
            "test",
            "test.rs:1",
        );

        let json_pretty = violation.try_to_json_pretty().unwrap();
        assert_eq!(
            violation.to_json_pretty().as_deref(),
            Some(json_pretty.as_str())
        );
        // Pretty JSON should have newlines
        assert!(json_pretty.contains('\n'));
        assert!(json_pretty.contains("  ")); // indentation
    }

    #[test]
    fn test_invariant_violation_json_serialization() {
        let violation = InvariantViolation::new("TestType", "value out of range")
            .with_details("value=-5, expected>=0");

        let json = violation.try_to_json().unwrap();
        assert_eq!(violation.to_json().as_deref(), Some(json.as_str()));
        assert!(json.contains(r#""type_name":"TestType""#));
        assert!(json.contains(r#""invariant":"value out of range""#));
        assert!(json.contains(r#""details":"value=-5, expected>=0""#));

        let expected_pretty =
            serde_json::to_string_pretty(&violation).expect("reference serialization succeeds");
        assert_eq!(
            violation
                .try_to_json_pretty()
                .expect("pretty json serialization succeeds"),
            expected_pretty
        );
        assert_eq!(
            violation.to_json_pretty().as_deref(),
            Some(expected_pretty.as_str())
        );
    }

    #[test]
    fn test_invariant_violation_json_without_details() {
        let violation = InvariantViolation::new("Counter", "overflow");

        let json = violation.to_json().unwrap();
        assert!(json.contains(r#""type_name":"Counter""#));
        assert!(json.contains(r#""invariant":"overflow""#));
        assert!(json.contains(r#""details":null"#));
    }

    #[test]
    fn test_spec_violation_roundtrip_parseable() {
        // Verify that the JSON output can be parsed back by a JSON parser
        let violation = SpecViolation::new(
            ViolationSeverity::Warning,
            ViolationKind::FrameSync,
            "test message with \"quotes\" and special chars",
            "test.rs:1",
        )
        .with_frame(Frame::new(42))
        .with_context("key", "value with spaces");

        let json = violation.to_json().unwrap();

        // Parse it back as a generic JSON value
        let parsed: serde_json::Value = serde_json::from_str(&json).unwrap();

        assert_eq!(parsed["severity"], "warning");
        assert_eq!(parsed["kind"], "frame_sync");
        assert_eq!(parsed["frame"], 42);
        assert_eq!(parsed["context"]["key"], "value with spaces");
    }
} // end of json_tests module

#[test]
fn test_tracing_observer_format_frame() {
    assert_eq!(TracingObserver::format_frame(None), "null");
    assert_eq!(TracingObserver::format_frame(Some(Frame::NULL)), "null");
    assert_eq!(TracingObserver::format_frame(Some(Frame::new(0))), "0");
    assert_eq!(TracingObserver::format_frame(Some(Frame::new(100))), "100");
    assert_eq!(TracingObserver::format_frame(Some(Frame::new(-5))), "-5");
}

// ==========================================
// SessionTelemetry Tests
// ==========================================

#[test]
fn collecting_telemetry_records_events() {
    let telemetry = CollectingTelemetry::new();

    telemetry.on_rollback(3, Frame::new(10));
    telemetry.on_prediction_miss(PlayerHandle::new(1), Frame::new(5));
    telemetry.on_frame_advance(Frame::new(13));
    telemetry.on_network_stats(PlayerHandle::new(0), &NetworkStats::default());

    let events = telemetry.events();
    assert_eq!(events.len(), 4);
    assert!(matches!(
        events[0],
        TelemetryEvent::Rollback {
            depth: 3,
            frame
        } if frame == Frame::new(10)
    ));
    assert!(matches!(
        events[1],
        TelemetryEvent::PredictionMiss { player, frame }
        if player == PlayerHandle::new(1) && frame == Frame::new(5)
    ));
    assert!(matches!(events[2], TelemetryEvent::FrameAdvance { frame } if frame == Frame::new(13)));
    assert!(matches!(
        events[3],
        TelemetryEvent::NetworkStatsUpdate { player, .. }
        if player == PlayerHandle::new(0)
    ));
}

#[test]
fn collecting_telemetry_rollbacks_filter() {
    let telemetry = CollectingTelemetry::new();

    telemetry.on_rollback(2, Frame::new(5));
    telemetry.on_frame_advance(Frame::new(7));
    telemetry.on_rollback(1, Frame::new(8));
    telemetry.on_prediction_miss(PlayerHandle::new(0), Frame::new(5));

    let rollbacks = telemetry.rollbacks();
    assert_eq!(rollbacks.len(), 2);
    assert!(matches!(
        rollbacks[0],
        TelemetryEvent::Rollback { depth: 2, .. }
    ));
    assert!(matches!(
        rollbacks[1],
        TelemetryEvent::Rollback { depth: 1, .. }
    ));
}

#[test]
fn collecting_telemetry_prediction_misses_filter() {
    let telemetry = CollectingTelemetry::new();

    telemetry.on_rollback(2, Frame::new(5));
    telemetry.on_prediction_miss(PlayerHandle::new(0), Frame::new(3));
    telemetry.on_frame_advance(Frame::new(7));
    telemetry.on_prediction_miss(PlayerHandle::new(1), Frame::new(4));

    let misses = telemetry.prediction_misses();
    assert_eq!(misses.len(), 2);
    assert!(matches!(misses[0], TelemetryEvent::PredictionMiss { .. }));
    assert!(matches!(misses[1], TelemetryEvent::PredictionMiss { .. }));
}

#[test]
fn collecting_telemetry_clear_removes_all() {
    let telemetry = CollectingTelemetry::new();

    telemetry.on_rollback(1, Frame::new(1));
    telemetry.on_frame_advance(Frame::new(2));
    assert_eq!(telemetry.len(), 2);
    assert!(
        !telemetry.is_empty(),
        "telemetry is expected to be non-empty"
    );

    telemetry.clear();
    assert_eq!(telemetry.len(), 0);
    assert!(telemetry.is_empty(), "telemetry is expected to be empty");
    assert!(
        telemetry.events().is_empty(),
        "telemetry.events() is expected to be empty"
    );
}

#[test]
fn session_telemetry_default_methods_are_noop() {
    // A blank implementation should compile and not panic
    struct NoOpTelemetry;
    impl SessionTelemetry for NoOpTelemetry {}

    let t = NoOpTelemetry;
    t.on_rollback(5, Frame::new(10));
    t.on_prediction_miss(PlayerHandle::new(0), Frame::new(3));
    t.on_network_stats(PlayerHandle::new(1), &NetworkStats::default());
    t.on_frame_advance(Frame::new(42));
    // If we get here without panicking, the test passes
}

#[test]
fn collecting_telemetry_new_is_empty() {
    let telemetry = CollectingTelemetry::new();
    assert!(telemetry.is_empty(), "telemetry is expected to be empty");
    assert_eq!(telemetry.len(), 0);
    assert!(
        telemetry.events().is_empty(),
        "telemetry.events() is expected to be empty"
    );
    assert!(
        telemetry.rollbacks().is_empty(),
        "telemetry.rollbacks() is expected to be empty"
    );
    assert!(
        telemetry.prediction_misses().is_empty(),
        "telemetry.prediction_misses() is expected to be empty"
    );
}

#[test]
fn telemetry_event_display_all_variants() {
    let rollback = TelemetryEvent::Rollback {
        depth: 5,
        frame: Frame::new(100),
    };
    assert!(format!("{rollback}").contains('5'));
    assert!(format!("{rollback}").contains("100"));

    let miss = TelemetryEvent::PredictionMiss {
        player: PlayerHandle::new(1),
        frame: Frame::new(42),
    };
    let miss_str = format!("{miss}");
    assert!(miss_str.contains("42"));

    let advance = TelemetryEvent::FrameAdvance {
        frame: Frame::new(200),
    };
    assert!(format!("{advance}").contains("200"));

    let stats = TelemetryEvent::NetworkStatsUpdate {
        player: PlayerHandle::new(0),
        stats: NetworkStats::default(),
    };
    let stats_str = format!("{stats}");
    assert!(stats_str.contains("NetworkStatsUpdate"));
}

#[test]
fn collecting_telemetry_network_stats_and_frame_advance_filters() {
    let telemetry = CollectingTelemetry::new();

    // Add mixed events
    telemetry.on_rollback(3, Frame::new(10));
    telemetry.on_frame_advance(Frame::new(11));
    telemetry.on_network_stats(PlayerHandle::new(0), &NetworkStats::default());
    telemetry.on_frame_advance(Frame::new(12));
    telemetry.on_prediction_miss(PlayerHandle::new(1), Frame::new(5));
    telemetry.on_network_stats(PlayerHandle::new(1), &NetworkStats::default());

    assert_eq!(telemetry.len(), 6);
    assert_eq!(telemetry.network_stats_updates().len(), 2);
    assert_eq!(telemetry.frame_advances().len(), 2);
    assert_eq!(telemetry.rollbacks().len(), 1);
    assert_eq!(telemetry.prediction_misses().len(), 1);
}

// ==========================================
// Scoped (thread-local) observer routing tests
// ==========================================
//
// These pin the contract that `report_violation!` routes to the
// thread-local observer installed by `push_violation_observer` (the ambient
// context shim sessions use so low-level components reach the per-session
// observer without threading it through every call site). Before the routing
// change, `report_violation!` unconditionally targeted `TracingObserver`, so
// the pushed observer received nothing — these are the red tests.

#[test]
fn report_violation_routes_to_pushed_thread_local_observer() {
    let observer = Arc::new(CollectingObserver::new());
    {
        let _guard = push_violation_observer(observer.clone());
        report_violation!(
            ViolationSeverity::Warning,
            ViolationKind::FrameSync,
            "scoped {}",
            1
        );
        report_violation!(
            ViolationSeverity::Error,
            ViolationKind::InputQueue,
            "scoped no-args"
        );
    }
    assert_eq!(
        observer.len(),
        2,
        "report_violation! must route to the installed scoped observer"
    );
}

#[test]
fn report_violation_falls_back_to_tracing_when_no_observer_installed() {
    // With no observer pushed, the pushed-elsewhere observer must NOT receive
    // anything (the macro falls back to TracingObserver). We prove this by
    // popping the guard and confirming subsequent violations are not captured.
    let observer = Arc::new(CollectingObserver::new());
    {
        let _guard = push_violation_observer(observer.clone());
        report_violation!(
            ViolationSeverity::Warning,
            ViolationKind::FrameSync,
            "inside scope"
        );
    }
    // Guard dropped: stack is empty again, fallback to TracingObserver.
    report_violation!(
        ViolationSeverity::Warning,
        ViolationKind::FrameSync,
        "outside scope"
    );
    assert_eq!(
        observer.len(),
        1,
        "only the in-scope violation should reach the observer; \
             the post-drop violation must fall back to TracingObserver"
    );
}

#[test]
fn nested_scoped_observers_route_to_innermost_then_restore() {
    let outer = Arc::new(CollectingObserver::new());
    let inner = Arc::new(CollectingObserver::new());
    let outer_guard = push_violation_observer(outer.clone());
    report_violation!(
        ViolationSeverity::Warning,
        ViolationKind::FrameSync,
        "to outer"
    );
    {
        let _inner_guard = push_violation_observer(inner.clone());
        report_violation!(
            ViolationSeverity::Warning,
            ViolationKind::FrameSync,
            "to inner"
        );
    }
    // Inner guard dropped: routing restored to the outer observer.
    report_violation!(
        ViolationSeverity::Warning,
        ViolationKind::FrameSync,
        "to outer again"
    );
    drop(outer_guard);
    assert_eq!(
        outer.len(),
        2,
        "outer observer gets the two outer-scope violations"
    );
    assert_eq!(
        inner.len(),
        1,
        "inner observer gets only the inner-scope violation"
    );
}

#[test]
fn out_of_order_scoped_observer_drop_removes_matching_scope() {
    let outer = Arc::new(CollectingObserver::new());
    let inner = Arc::new(CollectingObserver::new());

    let outer_guard = push_violation_observer(outer.clone());
    report_violation!(
        ViolationSeverity::Warning,
        ViolationKind::FrameSync,
        "to outer before nested scope"
    );

    let inner_guard = push_violation_observer(inner.clone());
    drop(outer_guard);

    report_violation!(
        ViolationSeverity::Warning,
        ViolationKind::FrameSync,
        "still to inner after out-of-order outer drop"
    );

    drop(inner_guard);
    report_violation!(
        ViolationSeverity::Warning,
        ViolationKind::FrameSync,
        "to tracing after both guards dropped"
    );

    assert_eq!(
        outer.len(),
        1,
        "dropping the outer guard out of order must not pop the inner observer"
    );
    assert_eq!(
        inner.len(),
        1,
        "the inner observer should remain installed until its own guard is dropped"
    );
}

#[test]
#[cfg(test)]
fn pushed_observer_is_thread_local_to_installing_thread() {
    let observer = Arc::new(CollectingObserver::new());
    let _guard = push_violation_observer(observer.clone());

    let child = std::thread::spawn(|| {
        report_violation!(
            ViolationSeverity::Warning,
            ViolationKind::FrameSync,
            "child thread"
        );
    });
    assert!(child.join().is_ok(), "child thread should not panic");

    report_violation!(
        ViolationSeverity::Warning,
        ViolationKind::FrameSync,
        "installing thread"
    );

    assert_eq!(
        observer.len(),
        1,
        "the pushed observer must only capture violations from the installing thread"
    );
}

#[test]
fn observer_dropped_by_scope_can_report_without_refcell_panic() {
    struct DropReportingObserver;

    impl ViolationObserver for DropReportingObserver {
        fn on_violation(&self, _violation: &SpecViolation) {}
    }

    impl Drop for DropReportingObserver {
        fn drop(&mut self) {
            report_violation!(
                ViolationSeverity::Warning,
                ViolationKind::InternalError,
                "observer drop reported"
            );
        }
    }

    let outer = Arc::new(CollectingObserver::new());
    let outer_guard = push_violation_observer(outer.clone());
    let inner_guard = push_violation_observer(Arc::new(DropReportingObserver));

    drop(inner_guard);

    assert_eq!(
        outer.len(),
        1,
        "observer destructors must be able to report after their scope is removed"
    );

    drop(outer_guard);
}

#[test]
#[cfg(test)]
fn reentrant_report_from_observer_does_not_deadlock() {
    use std::sync::atomic::{AtomicUsize, Ordering};

    // An observer whose on_violation itself calls report_violation! must not
    // deadlock on the thread-local borrow: the dispatcher clones the active
    // Arc out and releases the RefCell borrow BEFORE invoking on_violation,
    // so a re-entrant report is safe. A lock-free counter is used so the test
    // does not itself deadlock on a non-reentrant lock held across re-entry.
    struct ReentrantObserver {
        seen: AtomicUsize,
    }
    impl ViolationObserver for ReentrantObserver {
        fn on_violation(&self, _violation: &SpecViolation) {
            // First entry re-enters once; the re-entry stops the recursion.
            if self.seen.fetch_add(1, Ordering::SeqCst) == 0 {
                report_violation!(
                    ViolationSeverity::Warning,
                    ViolationKind::FrameSync,
                    "reentrant"
                );
            }
        }
    }
    let observer = Arc::new(ReentrantObserver {
        seen: AtomicUsize::new(0),
    });
    {
        let _guard = push_violation_observer(observer.clone());
        report_violation!(
            ViolationSeverity::Warning,
            ViolationKind::FrameSync,
            "outer reentrant trigger"
        );
    }
    assert_eq!(
        observer.seen.load(Ordering::SeqCst),
        2,
        "the re-entrant violation must also route to the observer (no deadlock)"
    );
}

#[cfg(all(feature = "violation-census", not(loom)))]
#[test]
fn violation_census_snapshot_is_sorted_escaped_replaced_and_complete() {
    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_nanos());
    let directory =
        std::env::temp_dir().join(format!("fortress-census-{}-{unique}", std::process::id()));
    std::fs::create_dir_all(&directory).expect("census directory is writable");
    let artifact_path = directory.join(format!("observations-{}.json", std::process::id()));

    let mut observed = std::collections::BTreeSet::new();
    observed.insert("src/network/compression.rs:282");
    observed.insert("src/a\"b.rs:1");
    observed.insert("src/a\u{1}b.rs:1");
    observed.insert("src/a b.rs:1");
    super::violation_census::write_snapshot(&directory, &observed, false, None)
        .expect("census snapshot writes");

    assert_eq!(
            std::fs::read_to_string(&artifact_path).expect("census artifact is readable"),
            format!(
                "{{\"schema_version\":1,\"run_id\":null,\"process_id\":{},\"locations\":[\"src/a\\u0001b.rs:1\",\"src/a b.rs:1\",\"src/a\\\"b.rs:1\",\"src/network/compression.rs:282\"],\"truncated\":false}}\n",
                std::process::id()
            ),
            "the snapshot must be sorted, JSON-escaped, and hold every location"
        );

    observed.insert("src/z.rs:1");
    super::violation_census::write_snapshot(&directory, &observed, true, Some("run-7"))
        .expect("census snapshot replaces the earlier artifact");
    assert_eq!(
            std::fs::read_to_string(&artifact_path).expect("census artifact is readable"),
            format!(
                "{{\"schema_version\":1,\"run_id\":\"run-7\",\"process_id\":{},\"locations\":[\"src/a\\u0001b.rs:1\",\"src/a b.rs:1\",\"src/a\\\"b.rs:1\",\"src/network/compression.rs:282\",\"src/z.rs:1\"],\"truncated\":true}}\n",
                std::process::id()
            ),
            "replacement must retain old locations and record the truncation flag"
        );
    std::fs::remove_dir_all(directory).expect("census directory cleanup");
}

#[cfg(all(feature = "violation-census", not(loom)))]
#[test]
fn violation_census_snapshot_truncates_at_byte_budget() {
    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_nanos());
    let directory = std::env::temp_dir().join(format!(
        "fortress-census-budget-{}-{unique}",
        std::process::id()
    ));
    std::fs::create_dir_all(&directory).expect("census directory is writable");

    let mut observed = std::collections::BTreeSet::new();
    for index in 0..300 {
        let location: &'static str =
            Box::leak(format!("src/generated/{index:03}/{}:1", "x".repeat(200)).into_boxed_str());
        observed.insert(location);
    }
    super::violation_census::write_snapshot(&directory, &observed, false, None)
        .expect("bounded census snapshot writes");
    let artifact = std::fs::read_to_string(
        directory.join(format!("observations-{}.json", std::process::id())),
    )
    .expect("census artifact is readable");

    assert!(
        artifact.len() <= 32 * 1024,
        "artifact has {} bytes",
        artifact.len()
    );
    assert!(
        artifact.len() > 16 * 1024,
        "the byte budget must use most of its capacity, not a tiny artifact"
    );
    assert!(
        artifact.contains("\"truncated\":true"),
        "the byte-budget snapshot must set the truncation flag"
    );
    assert!(
        artifact.contains("\"src/generated/000/"),
        "the byte-budget snapshot must retain the earliest locations"
    );
    assert!(
        artifact.contains("\"src/generated/100/"),
        "the byte budget must retain a substantial prefix, not a tiny set"
    );
    assert!(
        !artifact.contains("\"src/generated/299/"),
        "the byte budget must omit later locations"
    );
    std::fs::remove_dir_all(directory).expect("census directory cleanup");
}

#[cfg(all(feature = "violation-census", not(loom)))]
#[test]
fn violation_census_snapshot_bounds_control_character_expansion() {
    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_nanos());
    let directory = std::env::temp_dir().join(format!(
        "fortress-census-escape-{}-{unique}",
        std::process::id()
    ));
    std::fs::create_dir_all(&directory).expect("census directory is writable");

    let mut observed = std::collections::BTreeSet::new();
    let expandable: &'static str = Box::leak("\u{1}".repeat(6_000).into_boxed_str());
    observed.insert(expandable);
    super::violation_census::write_snapshot(&directory, &observed, false, None)
        .expect("bounded census snapshot writes");
    let artifact = std::fs::read_to_string(
        directory.join(format!("observations-{}.json", std::process::id())),
    )
    .expect("census artifact is readable");

    assert!(
        artifact.len() <= 32 * 1024,
        "control-character escaping must respect the byte budget"
    );
    assert!(
        artifact.contains("\"locations\":[]"),
        "an over-budget escaped location must be omitted"
    );
    assert!(artifact.contains("\"truncated\":true"));
    std::fs::remove_dir_all(directory).expect("census directory cleanup");
}

#[cfg(all(feature = "violation-census", not(loom)))]
#[test]
fn violation_census_snapshot_respects_the_exact_budget_boundary() {
    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_nanos());
    let directory = std::env::temp_dir().join(format!(
        "fortress-census-boundary-{}-{unique}",
        std::process::id()
    ));
    std::fs::create_dir_all(&directory).expect("census directory is writable");
    let artifact_path = directory.join(format!("observations-{}.json", std::process::id()));

    let empty = std::collections::BTreeSet::new();
    super::violation_census::write_snapshot(&directory, &empty, false, None)
        .expect("empty census snapshot writes");
    let empty_artifact =
        std::fs::read_to_string(&artifact_path).expect("empty artifact is readable");
    let prefix = empty_artifact
        .find("\"locations\":[")
        .expect("empty artifact has a locations array")
        + "\"locations\":[".len();
    let limit = 32 * 1024;
    let location_len = limit - 32 - prefix - 4;
    let location: &'static str =
        Box::leak(format!("src/ {}.rs:1", "x".repeat(location_len - 10)).into_boxed_str());

    let mut observed = std::collections::BTreeSet::new();
    observed.insert(location);
    super::violation_census::write_snapshot(&directory, &observed, false, None)
        .expect("boundary census snapshot writes");
    let artifact = std::fs::read_to_string(&artifact_path).expect("boundary artifact is readable");
    assert!(
        artifact.contains(location),
        "a location at the exact budget boundary must be retained"
    );
    assert!(
        artifact.len() <= limit,
        "boundary artifact exceeds its budget"
    );

    observed.insert("src/z.rs:1");
    super::violation_census::write_snapshot(&directory, &observed, false, None)
        .expect("over-boundary census snapshot writes");
    let artifact =
        std::fs::read_to_string(&artifact_path).expect("over-boundary artifact is readable");
    assert!(
        !artifact.contains("src/z.rs:1"),
        "the next location must not fit once the boundary is reached"
    );
    assert!(
        artifact.len() <= limit,
        "over-boundary artifact exceeds its budget"
    );
    assert!(artifact.contains("\"truncated\":true"));
    std::fs::remove_dir_all(directory).expect("census directory cleanup");
}
