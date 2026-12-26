use super::*;
#[cfg(not(miri))]
use crate::network::messages::{MessageBody, MessageHeader};
#[cfg(not(miri))]
use std::io::ErrorKind;

// Helper function to wait for messages with retry logic
// This is necessary because UDP packet delivery timing can vary across platforms
#[cfg(not(miri))]
#[track_caller]
fn wait_for_messages(
    socket: &mut UdpNonBlockingSocket,
    expected_count: usize,
    max_retries: u32,
) -> Vec<(SocketAddr, Message)> {
    let mut all_received = Vec::new();
    for _ in 0..max_retries {
        let received = socket.receive_all_messages();
        all_received.extend(received);
        if all_received.len() >= expected_count {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    all_received
}

// Helper to convert a socket's local address to a loopback address for sending.
// When a socket binds to 0.0.0.0:port, its local_addr() returns 0.0.0.0:port,
// but on Windows (and some other platforms), you cannot send to 0.0.0.0 - you
// must send to 127.0.0.1 for loopback communication to work correctly.
#[cfg(not(miri))]
#[track_caller]
fn to_loopback_addr(socket: &UdpNonBlockingSocket) -> SocketAddr {
    let local = socket.socket.local_addr().unwrap();
    SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), local.port())
}

#[test]
#[cfg(not(miri))] // Miri cannot execute foreign functions like socket()
fn test_udp_socket_bind_to_port() {
    // Bind to port 0 to let OS assign an available port
    let result = UdpNonBlockingSocket::bind_to_port(0);
    assert!(
        result.is_ok(),
        "Failed to bind to ephemeral port 0: {:?}",
        result.err()
    );
}

#[test]
#[cfg(not(miri))] // Miri cannot execute foreign functions like socket()
fn test_udp_socket_bind_with_custom_buffer_sizes() {
    let socket = UdpNonBlockingSocket::bind_to_port_with_buffer_sizes(0, 8192, 2048).unwrap();

    assert_eq!(socket.recv_buffer.len(), 8192);
    assert_eq!(socket.send_buffer.len(), 2048);
}

#[test]
#[cfg(not(miri))] // Miri cannot execute foreign functions like socket()
fn bind_with_zero_recv_buffer_size_returns_invalid_input() {
    let err = UdpNonBlockingSocket::bind_to_port_with_buffer_sizes(0, 0, 2048)
        .expect_err("zero recv buffer size must be rejected");
    assert_eq!(err.kind(), ErrorKind::InvalidInput);
}

#[test]
#[cfg(not(miri))] // Miri cannot execute foreign functions like socket()
fn bind_with_zero_send_buffer_size_returns_invalid_input() {
    let err = UdpNonBlockingSocket::bind_to_port_with_buffer_sizes(0, 4096, 0)
        .expect_err("zero send buffer size must be rejected");
    assert_eq!(err.kind(), ErrorKind::InvalidInput);
}

#[test]
#[cfg(not(miri))] // Miri cannot execute foreign functions like socket()
fn from_socket_with_zero_buffer_size_returns_invalid_input() {
    let inner = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
    let err = UdpNonBlockingSocket::from_socket_with_buffer_sizes(inner, 0, 1024)
        .expect_err("zero recv buffer size must be rejected");
    assert_eq!(err.kind(), ErrorKind::InvalidInput);
}

#[test]
#[cfg(not(miri))] // Miri cannot execute foreign functions like socket()
fn test_udp_socket_is_non_blocking() {
    let mut socket = UdpNonBlockingSocket::bind_to_port(0).unwrap();
    // receive_all_messages should return immediately even with no messages
    let messages = socket.receive_all_messages();
    assert!(messages.is_empty(), "messages is expected to be empty");
}

#[test]
#[cfg(not(miri))] // Miri cannot execute foreign functions like socket()
fn test_udp_socket_send_and_receive() {
    let mut socket1 = UdpNonBlockingSocket::bind_to_port(0).unwrap();
    let mut socket2 = UdpNonBlockingSocket::bind_to_port(0).unwrap();

    // Use loopback addresses for cross-platform compatibility.
    // Sockets bind to 0.0.0.0:port, but on Windows you cannot send to 0.0.0.0.
    let addr1 = to_loopback_addr(&socket1);
    let addr2 = to_loopback_addr(&socket2);

    let msg = Message {
        header: MessageHeader::new(0x1234),
        body: MessageBody::KeepAlive,
    };

    // Send from socket1 to socket2
    socket1.send_to(&msg, &addr2);

    // Wait for message with retry logic (UDP timing varies by platform)
    let received = wait_for_messages(&mut socket2, 1, 20);
    assert_eq!(
        received.len(),
        1,
        "Expected 1 message but got {}",
        received.len()
    );
    // Check port matches (IP may differ between 0.0.0.0 and 127.0.0.1)
    assert_eq!(received[0].0.port(), addr1.port());
    assert_eq!(received[0].1, msg);
}

#[test]
#[cfg(not(miri))] // Miri cannot execute foreign functions like socket()
fn test_udp_socket_reports_accepted_sends_and_decoded_receives() {
    let mut receiver = UdpNonBlockingSocket::bind_to_port(0).unwrap();
    let mut sender = UdpNonBlockingSocket::bind_to_port(0).unwrap();
    let addr = to_loopback_addr(&receiver);
    let sender_addr = to_loopback_addr(&sender);

    assert_eq!(sender.socket_metrics(), SocketMetrics::default());
    assert_eq!(receiver.socket_metrics(), SocketMetrics::default());

    let msg = Message {
        header: MessageHeader::new(0x3456),
        body: MessageBody::KeepAlive,
    };
    sender.send_to(&msg, &addr);
    let sent = sender.socket_metrics();
    assert_eq!(sent.datagrams_sent, 1);
    assert!(sent.bytes_sent > 0);
    assert_eq!(sent.send_failures, 0);

    let received = wait_for_messages(&mut receiver, 1, 20);
    assert_eq!(received.len(), 1, "expected one decoded datagram");
    assert_eq!(received[0].0.port(), sender_addr.port());
    assert_eq!(received[0].1, msg);
    let received_metrics = receiver.socket_metrics();
    assert!(received_metrics.receive_polls >= 1);
    assert_eq!(received_metrics.datagrams_received, 1);
    assert_eq!(received_metrics.messages_decoded, 1);
    assert_eq!(received_metrics.datagrams_rejected, 0);
    assert_eq!(received_metrics.receive_cap_saturations, 0);
    assert!(received_metrics.bytes_received > 0);

    let raw = UdpSocket::bind("127.0.0.1:0").unwrap();
    raw.send_to(&[0xF5], addr).expect("send malformed");
    for _ in 0..20 {
        let _ = receiver.receive_all_messages();
        if receiver.socket_metrics().datagrams_rejected == 1 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let after_reject = receiver.socket_metrics();
    assert_eq!(after_reject.datagrams_rejected, 1);
    assert_eq!(after_reject.messages_decoded, 1);
    assert_eq!(after_reject.receive_cap_saturations, 0);
}

#[test]
#[cfg(not(miri))] // Miri cannot execute foreign functions like socket()
fn test_udp_socket_receive_multiple_messages() {
    let mut socket1 = UdpNonBlockingSocket::bind_to_port(0).unwrap();
    let mut socket2 = UdpNonBlockingSocket::bind_to_port(0).unwrap();

    // Use loopback address for cross-platform compatibility.
    // On Windows, sending to 0.0.0.0:port doesn't work - must use 127.0.0.1.
    let addr2 = to_loopback_addr(&socket2);

    let msg1 = Message {
        header: MessageHeader::new(0x1111),
        body: MessageBody::KeepAlive,
    };
    let msg2 = Message {
        header: MessageHeader::new(0x2222),
        body: MessageBody::KeepAlive,
    };

    socket1.send_to(&msg1, &addr2);
    socket1.send_to(&msg2, &addr2);

    // Wait for messages with retry logic (UDP timing varies by platform)
    let received = wait_for_messages(&mut socket2, 2, 20);
    assert_eq!(
        received.len(),
        2,
        "Expected 2 messages but got {}",
        received.len()
    );
}

#[test]
#[cfg(not(miri))] // Miri cannot execute foreign functions like socket()
fn test_udp_socket_debug() {
    let socket = UdpNonBlockingSocket::bind_to_port(0).unwrap();
    let debug = format!("{:?}", socket);
    assert!(debug.contains("UdpNonBlockingSocket"));
}

#[test]
fn test_ideal_max_udp_packet_size_constant() {
    // Verify the constant is a reasonable value for UDP packets
    // 508 bytes is the safe payload size to avoid fragmentation
    assert_eq!(IDEAL_MAX_UDP_PACKET_SIZE, 508);
}

#[test]
fn test_recv_buffer_size_constant() {
    // Verify the buffer size is 4KB
    assert_eq!(RECV_BUFFER_SIZE, 4096);
}

#[test]
fn test_send_buffer_size_constant() {
    // Verify the send buffer is 1KB, which is generous for typical messages
    // This should be larger than IDEAL_MAX_UDP_PACKET_SIZE to handle edge cases
    assert_eq!(SEND_BUFFER_SIZE, 1024);
    // Compile-time assertion that send buffer is larger than ideal packet size
    const _: () = {
        assert!(SEND_BUFFER_SIZE > IDEAL_MAX_UDP_PACKET_SIZE);
    };
}

// ==========================================
// Edge Case and Error Path Tests
// ==========================================

#[test]
#[allow(clippy::assertions_on_constants)] // Intentional: verifying constant relationships
fn test_buffer_sizes_relationship() {
    // SEND_BUFFER_SIZE should be at least as large as IDEAL_MAX_UDP_PACKET_SIZE
    // to handle normal messages without fallback allocation
    assert!(
        SEND_BUFFER_SIZE >= IDEAL_MAX_UDP_PACKET_SIZE,
        "SEND_BUFFER_SIZE must be >= IDEAL_MAX_UDP_PACKET_SIZE"
    );
    // RECV_BUFFER_SIZE should be larger to handle any incoming UDP packet
    assert!(
        RECV_BUFFER_SIZE >= SEND_BUFFER_SIZE,
        "RECV_BUFFER_SIZE must be >= SEND_BUFFER_SIZE"
    );
}

#[test]
#[cfg(not(miri))]
fn test_udp_socket_receive_no_messages() {
    let mut socket = UdpNonBlockingSocket::bind_to_port(0).unwrap();
    // Should return empty vec immediately (non-blocking)
    let messages = socket.receive_all_messages();
    assert!(messages.is_empty(), "messages is expected to be empty");
    // Call again - should still be empty and not panic
    let messages2 = socket.receive_all_messages();
    assert!(messages2.is_empty(), "messages2 is expected to be empty");
}

#[test]
#[cfg(not(miri))]
fn test_udp_socket_send_to_invalid_address() {
    let mut socket = UdpNonBlockingSocket::bind_to_port(0).unwrap();
    // Sending to an unreachable address should not panic
    // Note: 0.0.0.0:0 is an invalid destination address
    let invalid_addr = SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), 0);
    let msg = Message {
        header: MessageHeader::new(0x1234),
        body: MessageBody::KeepAlive,
    };
    // This should log an error but not panic
    socket.send_to(&msg, &invalid_addr);
}

#[test]
#[cfg(not(miri))]
fn test_udp_socket_send_reports_oversized_payload() {
    let mut socket = UdpNonBlockingSocket::bind_to_port(0).unwrap();
    let addr = to_loopback_addr(&socket);
    let msg = Message {
        header: MessageHeader::new(0x1234),
        body: MessageBody::Input(crate::network::messages::Input {
            fingerprint: None,
            peer_connect_status: vec![crate::network::messages::ConnectionStatus::default(); 2],
            start_frame: crate::Frame::new(0),
            ack_frame: crate::Frame::NULL,
            blank_reference: false,
            bytes: vec![0; IDEAL_MAX_UDP_PACKET_SIZE + 64],
        }),
    };

    // Larger than the pre-allocated send buffer: the socket falls back to
    // allocation and warns that the datagram exceeds the ideal size.
    socket.send_to(&msg, &addr);

    assert_eq!(socket.socket_metrics().datagrams_sent, 1);
}

#[test]
#[cfg(not(miri))]
fn test_udp_socket_bind_to_specific_port() {
    // Test binding to port 0 (let OS pick)
    let socket = UdpNonBlockingSocket::bind_to_port(0).unwrap();
    let local_addr = socket.socket.local_addr().unwrap();
    // Port should be non-zero (OS assigned)
    assert_ne!(local_addr.port(), 0);
}

/// Tests that `local_addr()` returns a valid address when binding to an ephemeral port.
///
/// This documents the expected behavior: when binding to port 0, the OS assigns
/// an available ephemeral port, and `local_addr()` should return a non-zero port.
#[test]
#[cfg(not(miri))]
fn test_local_addr_returns_ephemeral_port() {
    // Bind to port 0 to request an ephemeral port from the OS
    let socket = UdpNonBlockingSocket::bind_to_port(0).unwrap();

    // Use the public local_addr() method (not socket.socket.local_addr())
    let local_addr = socket
        .local_addr()
        .expect("local_addr() should succeed after successful bind");

    // OS should assign a non-zero ephemeral port (typically in range 49152-65535)
    assert_ne!(
        local_addr.port(),
        0,
        "local_addr() should return a non-zero port when binding to ephemeral port 0, got: {}",
        local_addr
    );

    // Address should be 0.0.0.0 (UNSPECIFIED) since we bound to that
    assert!(
        local_addr.ip().is_unspecified(),
        "local_addr() IP should be 0.0.0.0 (UNSPECIFIED), got: {}",
        local_addr.ip()
    );
}

#[test]
#[cfg(not(miri))]
fn test_udp_socket_recv_buffer_initialized() {
    let socket = UdpNonBlockingSocket::bind_to_port(0).unwrap();
    // Verify recv_buffer is initialized to zeros
    assert!(socket.recv_buffer.iter().all(|&b| b == 0));
}

#[test]
#[cfg(not(miri))]
fn test_udp_socket_send_buffer_initialized() {
    let socket = UdpNonBlockingSocket::bind_to_port(0).unwrap();
    // Verify send_buffer is initialized to zeros
    assert!(socket.send_buffer.iter().all(|&b| b == 0));
}

#[test]
#[cfg(not(miri))]
fn test_udp_socket_local_addr_is_unspecified() {
    let socket = UdpNonBlockingSocket::bind_to_port(0).unwrap();
    let local = socket.socket.local_addr().unwrap();
    // Should be bound to 0.0.0.0 (UNSPECIFIED)
    assert!(local.ip().is_unspecified());
}

#[test]
#[cfg(not(miri))]
fn test_udp_socket_multiple_sends_reuse_buffer() {
    let mut socket1 = UdpNonBlockingSocket::bind_to_port(0).unwrap();
    let mut socket2 = UdpNonBlockingSocket::bind_to_port(0).unwrap();
    let addr2 = to_loopback_addr(&socket2);

    // Send multiple messages - buffer should be reused
    for i in 0..5u16 {
        let msg = Message {
            header: MessageHeader::new(u32::from(i)),
            body: MessageBody::KeepAlive,
        };
        socket1.send_to(&msg, &addr2);
    }

    // Receive all messages
    let received = wait_for_messages(&mut socket2, 5, 20);
    // Some messages might be lost (UDP), but we should get at least 1
    assert!(!received.is_empty(), "Should receive at least one message");
}

#[test]
#[cfg(not(miri))]
fn test_udp_socket_keepalive_message_roundtrip() {
    let mut socket1 = UdpNonBlockingSocket::bind_to_port(0).unwrap();
    let mut socket2 = UdpNonBlockingSocket::bind_to_port(0).unwrap();
    let addr2 = to_loopback_addr(&socket2);

    let msg = Message {
        header: MessageHeader::new(0xDEAD),
        body: MessageBody::KeepAlive,
    };

    socket1.send_to(&msg, &addr2);
    let received = wait_for_messages(&mut socket2, 1, 20);

    assert_eq!(received.len(), 1);
    assert_eq!(received[0].1.header.conn_id, 0xDEAD);
    assert!(matches!(received[0].1.body, MessageBody::KeepAlive));
}

#[test]
#[cfg(not(miri))]
fn test_udp_socket_handles_self_send() {
    let mut socket = UdpNonBlockingSocket::bind_to_port(0).unwrap();
    let self_addr = to_loopback_addr(&socket);

    let msg = Message {
        header: MessageHeader::new(0xBEEF),
        body: MessageBody::KeepAlive,
    };

    // Send to self
    socket.send_to(&msg, &self_addr);

    // Should be able to receive our own message
    let received = wait_for_messages(&mut socket, 1, 20);
    assert_eq!(received.len(), 1);
    assert_eq!(received[0].1.header.conn_id, 0xBEEF);
}
