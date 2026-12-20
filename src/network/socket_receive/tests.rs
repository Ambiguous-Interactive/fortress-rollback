use super::*;
use crate::network::messages::{MessageBody, MessageHeader};
use crate::telemetry::{push_violation_observer, CollectingObserver};
use std::collections::VecDeque;
use std::net::SocketAddr;
use std::sync::Arc;

fn receive_packets(
    packets: &mut VecDeque<Vec<u8>>,
    addr: SocketAddr,
) -> Vec<(SocketAddr, Message)> {
    let mut recv_buffer = vec![0; 64];
    let mut metrics = SocketMetrics::default();
    receive_all_messages_from(&mut recv_buffer, "test", &mut metrics, |buffer| {
        let packet = packets
            .pop_front()
            .ok_or_else(|| io::Error::from(ErrorKind::WouldBlock))?;
        let len = packet.len();
        buffer[..len].copy_from_slice(&packet);
        Ok((len, addr))
    })
}

#[test]
fn receive_all_messages_from_caps_raw_malformed_datagrams() {
    let addr: SocketAddr = "127.0.0.1:7000".parse().unwrap();
    let msg = Message {
        header: MessageHeader::new(0xCAFE),
        body: MessageBody::KeepAlive,
    };

    let mut packets = VecDeque::new();
    for _ in 0..MAX_RECEIVE_MESSAGES_PER_POLL {
        packets.push_back(vec![0xFF]);
    }
    packets.push_back(codec::encode(&msg).unwrap());

    let mut recv_buffer = vec![0; 64];
    let mut receive_next = |buffer: &mut [u8]| -> io::Result<(usize, SocketAddr)> {
        let packet = packets
            .pop_front()
            .ok_or_else(|| io::Error::from(ErrorKind::WouldBlock))?;
        let len = packet.len();
        buffer[..len].copy_from_slice(&packet);
        Ok((len, addr))
    };

    let mut metrics = SocketMetrics::default();
    let first_poll =
        receive_all_messages_from(&mut recv_buffer, "test", &mut metrics, &mut receive_next);
    assert!(
        first_poll.is_empty(),
        "malformed datagrams should count toward the raw receive-attempt cap without decoding"
    );
    assert_eq!(metrics.receive_polls, 1);
    assert_eq!(metrics.datagrams_received, 256);
    assert_eq!(metrics.datagrams_rejected, 256);
    assert_eq!(metrics.messages_decoded, 0);
    assert_eq!(metrics.receive_cap_saturations, 1);

    let second_poll =
        receive_all_messages_from(&mut recv_buffer, "test", &mut metrics, &mut receive_next);
    assert_eq!(second_poll, vec![(addr, msg)]);
    assert_eq!(metrics.receive_polls, 2);
    assert_eq!(metrics.datagrams_received, 257);
    assert_eq!(metrics.datagrams_rejected, 256);
    assert_eq!(metrics.messages_decoded, 1);
    assert_eq!(metrics.receive_cap_saturations, 1);
}

#[test]
fn receive_all_messages_from_reports_each_reject_family_once_per_poll() {
    let addr: SocketAddr = "127.0.0.1:7001".parse().unwrap();
    let valid = Message {
        header: MessageHeader::new(1),
        body: MessageBody::KeepAlive,
    };
    let mut unsupported = codec::encode(&valid).unwrap();
    unsupported[2] = crate::PROTOCOL_VERSION.saturating_add(1);
    let mut flags = codec::encode(&valid).unwrap();
    flags[3] = 0x40;
    let mut bad_sentinel = codec::encode(&valid).unwrap();
    bad_sentinel[0] = 0;
    let families = [
        vec![0x34, 0x12, 0, 0, 0, 0],
        unsupported,
        flags,
        bad_sentinel,
        vec![0xF5],
    ];
    let mut packets = VecDeque::new();
    for family in families {
        packets.push_back(family.clone());
        packets.push_back(family);
    }
    packets.push_back(codec::encode(&valid).unwrap());

    let observer = Arc::new(CollectingObserver::new());
    let _guard = push_violation_observer(observer.clone());
    let received = receive_packets(&mut packets, addr);

    assert_eq!(received, vec![(addr, valid)]);
    let violations = observer.violations();
    assert_eq!(violations.len(), 5);
    for expected in [
        "legacy unversioned",
        "unsupported protocol version",
        "unknown protocol flags",
        "bad protocol sentinel",
        "malformed protocol packet",
    ] {
        assert_eq!(
            violations
                .iter()
                .filter(|violation| violation.message.contains(expected))
                .count(),
            1,
            "reject family {expected:?} should report once: {violations:?}"
        );
    }
    assert!(violations
        .iter()
        .all(|violation| violation.message.contains(&addr.to_string())));
}

#[test]
fn receive_all_messages_from_reports_oversized_and_unexpected_receive_errors() {
    let addr: SocketAddr = "127.0.0.1:7003".parse().unwrap();
    let observer = Arc::new(CollectingObserver::new());
    let _guard = push_violation_observer(observer.clone());
    let mut recv_buffer = vec![0; 4];
    let mut metrics = SocketMetrics::default();

    let mut oversized_reported = false;
    let oversized = receive_all_messages_from(&mut recv_buffer, "test", &mut metrics, |_buffer| {
        if oversized_reported {
            return Err(io::Error::from(ErrorKind::WouldBlock));
        }
        oversized_reported = true;
        Ok((5, addr))
    });
    assert_eq!(oversized, Vec::new());

    let errored = receive_all_messages_from(
        &mut recv_buffer,
        "test",
        &mut metrics,
        |_buffer| -> io::Result<(usize, SocketAddr)> { Err(io::Error::from(ErrorKind::Other)) },
    );
    assert_eq!(errored, Vec::new());
    assert_eq!(observer.len(), 2);
}

#[test]
fn receive_all_messages_from_resets_reject_limit_each_poll() {
    let addr: SocketAddr = "127.0.0.1:7002".parse().unwrap();
    let observer = Arc::new(CollectingObserver::new());
    let _guard = push_violation_observer(observer.clone());

    for _ in 0..2 {
        let mut packets = VecDeque::from([vec![0xF5]]);
        assert!(
            receive_packets(&mut packets, addr).is_empty(),
            "receive_packets(&mut packets, addr) is expected to be empty"
        );
    }

    assert_eq!(observer.len(), 2);
}
