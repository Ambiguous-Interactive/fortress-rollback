use super::*;
use crate::network::messages::{MessageBody, MessageHeader};
use crate::telemetry::{
    push_violation_observer, CollectingObserver, ViolationObserver, ViolationSeverity,
};
use std::sync::Arc;

#[test]
fn zeroed_buffer_zero_size_is_rejected_as_invalid_input() {
    let err = zeroed_buffer(0, "test buffer").expect_err("zero size must be rejected");
    assert_eq!(err.kind(), ErrorKind::InvalidInput);
}

#[test]
fn zeroed_buffer_nonzero_size_allocates_zeroed() {
    let buffer = zeroed_buffer(8, "test buffer").expect("nonzero size must succeed");
    assert_eq!(buffer.len(), 8);
    assert!(buffer.iter().all(|&byte| byte == 0));
}

#[test]
fn zeroed_buffer_one_byte_is_allowed() {
    // The smallest non-empty buffer is valid: the invariant is non-empty,
    // not "large enough", so the minimum boundary is exercised explicitly.
    let buffer = zeroed_buffer(1, "test buffer").expect("one byte must succeed");
    assert_eq!(buffer.len(), 1);
}

#[test]
fn send_buffer_warning_reports_required_encoded_length_and_capacity() {
    let message = Message {
        header: MessageHeader::new(1),
        body: MessageBody::KeepAlive,
    };
    let observer = Arc::new(CollectingObserver::new());
    let _guard = push_violation_observer(Arc::clone(&observer) as Arc<dyn ViolationObserver>);

    report_send_buffer_too_small(&message, 3);

    let violations = observer.violations();
    assert_eq!(violations.len(), 1);
    assert_eq!(violations[0].severity, ViolationSeverity::Warning);
    assert_eq!(violations[0].kind, ViolationKind::NetworkProtocol);
    assert!(violations[0]
        .message
        .contains(&format!("requires {} encoded bytes", message.encoded_len())));
    assert!(violations[0].message.contains("holds 3 bytes"));
}
