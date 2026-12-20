use super::*;
use crate::network::messages::{MessageBody, MessageHeader};
use std::net::{IpAddr, Ipv4Addr};

// Helper function to wait for messages with retry logic using the async recv_all method.
// This is necessary because UDP packet delivery timing can vary across platforms.
// Note: #[track_caller] is a no-op on async fn, so it is intentionally omitted here.
async fn wait_for_messages(
    socket: &mut TokioUdpSocket,
    expected_count: usize,
    timeout: std::time::Duration,
) -> Vec<(SocketAddr, Message)> {
    let mut all_received = Vec::new();

    let result = tokio::time::timeout(timeout, async {
        while all_received.len() < expected_count {
            let messages = socket.recv_all().await;
            all_received.extend(messages);
        }
    })
    .await;

    // Ignore timeout error, just return what we got
    let _ = result;
    all_received
}

// Helper to convert a socket's local address to a loopback address for sending.
// When a socket binds to 0.0.0.0:port, its local_addr() returns 0.0.0.0:port,
// but on Windows (and some other platforms), you cannot send to 0.0.0.0 - you
// must send to 127.0.0.1 for loopback communication to work correctly.
#[track_caller]
fn to_loopback_addr(socket: &TokioUdpSocket) -> SocketAddr {
    let local = socket.local_addr().unwrap();
    SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), local.port())
}

#[test]
fn test_buffer_size_constants() {
    // Verify constants match the standard UDP socket
    assert_eq!(RECV_BUFFER_SIZE, 4096);
    assert_eq!(SEND_BUFFER_SIZE, 1024);
    assert_eq!(IDEAL_MAX_UDP_PACKET_SIZE, 508);

    // Send buffer should be larger than ideal packet size
    // Use compile-time check instead of runtime assertion
    const _: () = {
        assert!(SEND_BUFFER_SIZE > IDEAL_MAX_UDP_PACKET_SIZE);
    };
}

#[tokio::test]
async fn test_tokio_socket_bind_to_port() {
    let socket = TokioUdpSocket::bind_to_port(0).await.unwrap();
    let local_addr = socket.local_addr().unwrap();
    // OS should have assigned a non-zero port
    assert_ne!(local_addr.port(), 0);
}

#[tokio::test]
async fn test_tokio_socket_bind_with_custom_buffer_sizes() {
    let socket = TokioUdpSocket::bind_to_port_with_buffer_sizes(0, 8192, 2048)
        .await
        .unwrap();

    assert_eq!(socket.recv_buffer.len(), 8192);
    assert_eq!(socket.send_buffer.len(), 2048);
}

#[tokio::test]
async fn with_buffer_sizes_zero_recv_returns_invalid_input() {
    let inner = tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let err = TokioUdpSocket::with_buffer_sizes(inner, 0, 2048)
        .expect_err("zero recv buffer size must be rejected");
    assert_eq!(err.kind(), std::io::ErrorKind::InvalidInput);
}

#[tokio::test]
async fn with_buffer_sizes_zero_send_returns_invalid_input() {
    let inner = tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let err = TokioUdpSocket::with_buffer_sizes(inner, 4096, 0)
        .expect_err("zero send buffer size must be rejected");
    assert_eq!(err.kind(), std::io::ErrorKind::InvalidInput);
}

#[tokio::test]
async fn bind_with_zero_buffer_size_returns_invalid_input() {
    let err = TokioUdpSocket::bind_to_port_with_buffer_sizes(0, 0, 2048)
        .await
        .expect_err("zero recv buffer size must be rejected");
    assert_eq!(err.kind(), std::io::ErrorKind::InvalidInput);
}

#[tokio::test]
async fn receive_all_messages_with_empty_recv_buffer_is_inert() {
    // Simulate the new() last-resort fallback (allocator exhaustion) by
    // emptying the receive buffer, then confirm the guard returns rather
    // than spinning on try_recv_from with a zero-length buffer.
    let inner = tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let mut socket = TokioUdpSocket::new(inner);
    socket.recv_buffer = Vec::new();
    assert!(
        socket.receive_all_messages().is_empty(),
        "socket.receive_all_messages() is expected to be empty"
    );
}

#[tokio::test]
async fn test_tokio_socket_new() {
    let tokio_socket = tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let socket = TokioUdpSocket::new(tokio_socket);

    // Verify buffer initialization
    assert!(socket.recv_buffer.iter().all(|&b| b == 0));
    assert!(socket.send_buffer.iter().all(|&b| b == 0));
}

#[tokio::test]
async fn test_tokio_socket_inner() {
    let tokio_socket = tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let expected_addr = tokio_socket.local_addr().unwrap();
    let socket = TokioUdpSocket::new(tokio_socket);

    // inner() should return the same socket
    assert_eq!(socket.inner().local_addr().unwrap(), expected_addr);
}

#[tokio::test]
async fn test_tokio_socket_is_non_blocking() {
    let mut socket = TokioUdpSocket::bind_to_port(0).await.unwrap();
    // receive_all_messages should return immediately even with no messages
    let messages = socket.receive_all_messages();
    assert!(messages.is_empty(), "messages is expected to be empty");
}

#[tokio::test]
async fn test_tokio_socket_send_and_receive() {
    let mut socket1 = TokioUdpSocket::bind_to_port(0).await.unwrap();
    let mut socket2 = TokioUdpSocket::bind_to_port(0).await.unwrap();

    // Use loopback addresses for cross-platform compatibility.
    // Sockets bind to 0.0.0.0:port, but on Windows you cannot send to 0.0.0.0.
    let addr1 = to_loopback_addr(&socket1);
    let addr2 = to_loopback_addr(&socket2);

    let msg = Message {
        header: MessageHeader::new(0x1234),
        body: MessageBody::KeepAlive,
    };

    // Send from socket1 to socket2 using async method
    socket1.send_to_async(&msg, &addr2).await;

    // Wait for message with retry logic (UDP timing varies by platform)
    let received = wait_for_messages(&mut socket2, 1, std::time::Duration::from_secs(1)).await;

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

#[tokio::test]
async fn tokio_socket_metrics_track_accepted_sends_receives_and_rejects() {
    let mut receiver = TokioUdpSocket::bind_to_port(0).await.unwrap();
    let mut sender = TokioUdpSocket::bind_to_port(0).await.unwrap();
    let addr = to_loopback_addr(&receiver);

    assert_eq!(sender.socket_metrics().datagrams_sent, 0);
    let msg = Message {
        header: MessageHeader::new(0x5678),
        body: MessageBody::KeepAlive,
    };
    sender.wait_writable().await.expect("socket writable");
    sender.send_to(&msg, &addr);
    let sent = sender.socket_metrics();
    assert_eq!(sent.datagrams_sent, 1);
    assert!(sent.bytes_sent > 0);
    assert_eq!(sent.send_failures, 0);

    let received = wait_for_messages(&mut receiver, 1, std::time::Duration::from_secs(1)).await;
    assert_eq!(received.len(), 1, "expected one decoded datagram");
    assert_eq!(received[0].1, msg);
    let received_metrics = receiver.socket_metrics();
    assert!(received_metrics.receive_polls >= 1);
    assert_eq!(received_metrics.datagrams_received, 1);
    assert_eq!(received_metrics.messages_decoded, 1);
    assert_eq!(received_metrics.datagrams_rejected, 0);

    let raw = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
    raw.send_to(&[0xF5], addr).expect("send malformed");
    for _ in 0..20 {
        let _ = receiver.receive_all_messages();
        if receiver.socket_metrics().datagrams_rejected == 1 {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    let after_reject = receiver.socket_metrics();
    assert_eq!(after_reject.datagrams_rejected, 1);
    assert_eq!(after_reject.messages_decoded, 1);
}

#[tokio::test]
async fn test_tokio_socket_receive_multiple_messages() {
    let mut socket1 = TokioUdpSocket::bind_to_port(0).await.unwrap();
    let mut socket2 = TokioUdpSocket::bind_to_port(0).await.unwrap();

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

    // Send using async method
    socket1.send_to_async(&msg1, &addr2).await;
    socket1.send_to_async(&msg2, &addr2).await;

    // Wait for messages with retry logic (UDP timing varies by platform)
    let received = wait_for_messages(&mut socket2, 2, std::time::Duration::from_secs(1)).await;

    assert_eq!(
        received.len(),
        2,
        "Expected 2 messages but got {}",
        received.len()
    );
}

#[tokio::test]
async fn test_tokio_socket_debug() {
    let socket = TokioUdpSocket::bind_to_port(0).await.unwrap();
    let debug = format!("{:?}", socket);
    assert!(debug.contains("TokioUdpSocket"));
}

#[tokio::test]
async fn test_tokio_socket_send_to_invalid_address() {
    let mut socket = TokioUdpSocket::bind_to_port(0).await.unwrap();
    // Sending to an unreachable address should not panic
    let invalid_addr: SocketAddr = "0.0.0.0:0".parse().unwrap();
    let msg = Message {
        header: MessageHeader::new(0x1234),
        body: MessageBody::KeepAlive,
    };
    // This should log an error but not panic
    socket.send_to(&msg, &invalid_addr);
}

#[tokio::test]
async fn test_tokio_socket_wait_writable() {
    let socket = TokioUdpSocket::bind_to_port(0).await.unwrap();

    // A freshly bound socket should become writable quickly
    let result =
        tokio::time::timeout(std::time::Duration::from_secs(1), socket.wait_writable()).await;

    assert!(result.is_ok(), "wait_writable should not timeout");
    assert!(
        result.unwrap().is_ok(),
        "wait_writable should succeed on a bound socket"
    );
}

#[tokio::test]
async fn test_tokio_socket_send_after_wait_writable() {
    let mut socket1 = TokioUdpSocket::bind_to_port(0).await.unwrap();
    let mut socket2 = TokioUdpSocket::bind_to_port(0).await.unwrap();

    let addr2 = to_loopback_addr(&socket2);

    let msg = Message {
        header: MessageHeader::new(0xABCD),
        body: MessageBody::KeepAlive,
    };

    // Wait for socket to be writable, then send using sync method
    socket1.wait_writable().await.unwrap();
    socket1.send_to(&msg, &addr2);

    // Verify message was received
    let received = wait_for_messages(&mut socket2, 1, std::time::Duration::from_secs(1)).await;

    assert_eq!(
        received.len(),
        1,
        "Message should be received after wait_writable + send_to"
    );
    assert_eq!(received[0].1, msg);
}
