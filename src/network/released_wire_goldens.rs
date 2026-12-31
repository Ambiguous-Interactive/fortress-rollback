//! Released wire-golden suites, checked as frozen packet bytes.
//!
//! `scripts/hooks/check-wire-golden-immutable.py` keeps every released
//! `wire_golden_vN.rs` byte-identical to its release tag. Those files build
//! their fixtures from the current message structs, so a later protocol that
//! changes a struct they construct leaves them unable to compile: v4 added
//! `SessionConfigBlock::queue_length`, v5
//! `SessionConfigBlock::pending_output_limit`, v6 `SyncRequest::slots`, and v7
//! `DropReport::history`. They are read here as text
//! instead: every `const NAME: &[u8] = &[...];` packet must carry its
//! release's header and be rejected at the version gate, before any body is
//! decoded.

use super::decode_message;

/// Every message kind has one fixture in each released suite.
const PACKETS_PER_SUITE: [usize; 6] = [23, 23, 23, 23, 23, 26];

/// The released suites, oldest first: (protocol version, source text).
const RELEASED: [(u8, &str); 6] = [
    (1, include_str!("wire_golden_v1.rs")),
    (2, include_str!("wire_golden_v2.rs")),
    (3, include_str!("wire_golden_v3.rs")),
    (4, include_str!("wire_golden_v4.rs")),
    (5, include_str!("wire_golden_v5.rs")),
    (6, include_str!("wire_golden_v6.rs")),
];

/// A frozen packet. `body` holds its exact bytes; the field name matches the
/// `message.body` that the legacy 0.9 suite passes to `expected`.
pub(crate) struct FrozenPacket {
    pub(crate) body: Vec<u8>,
}

/// Parses every `const NAME: &[u8] = &[0x.., ...];` array in a suite's source.
fn packets(source: &'static str) -> Vec<(&'static str, Vec<u8>)> {
    const OPEN: &str = ": &[u8] = &[";
    let mut packets = Vec::new();
    let mut rest = source;
    while let Some((before, after)) = rest.split_once(OPEN) {
        let (_, name) = before
            .rsplit_once("const ")
            .expect("packet constant has a name");
        let (body, tail) = after.split_once("];").expect("packet constant is closed");
        let bytes = body
            .split(',')
            .map(str::trim)
            .filter(|token| !token.is_empty())
            .map(|token| {
                let hex = token
                    .strip_prefix("0x")
                    .expect("packet bytes are hex literals");
                u8::from_str_radix(hex, 16).expect("packet bytes fit in u8")
            })
            .collect();
        packets.push((name, bytes));
        rest = tail;
    }
    packets
}

/// The released v1 packets, shaped for the legacy 0.9 suite, which checks
/// that its legacy header never accepts a v1 packet.
pub(crate) mod v1 {
    use super::FrozenPacket;

    pub(crate) fn fixtures() -> Vec<(&'static str, FrozenPacket)> {
        super::packets(super::RELEASED[0].1)
            .into_iter()
            .map(|(name, body)| (name, FrozenPacket { body }))
            .collect()
    }

    pub(crate) fn expected(body: &[u8]) -> &[u8] {
        body
    }
}

#[test]
fn every_released_suite_is_older_than_the_current_protocol() {
    const {
        assert!(
            crate::PROTOCOL_VERSION > RELEASED[RELEASED.len() - 1].0,
            "a released suite must be superseded before it is frozen"
        );
    }
    for (index, (version, _)) in RELEASED.iter().enumerate() {
        assert_eq!(
            usize::from(*version),
            index + 1,
            "released suites are contiguous"
        );
    }
}

#[test]
fn every_released_packet_is_rejected_at_the_version_gate() {
    for ((version, source), expected_packets) in RELEASED.into_iter().zip(PACKETS_PER_SUITE) {
        let packets = packets(source);
        assert_eq!(
            packets.len(),
            expected_packets,
            "v{version} has one packet per message kind"
        );
        for (name, bytes) in &packets {
            assert_eq!(
                bytes.get(..3),
                Some(&[0xF5, 0x52, version][..]),
                "v{version} {name} carries its release header"
            );
            let error = decode_message(bytes)
                .expect_err("a released packet must not decode under the current protocol");
            assert!(
                error
                    .to_string()
                    .contains(&format!("unsupported protocol version {version}")),
                "v{version} {name} must reject at the version gate: {error}"
            );
        }
    }
}

#[test]
fn the_legacy_suite_sees_every_released_v1_packet() {
    let fixtures = v1::fixtures();
    assert_eq!(fixtures.len(), PACKETS_PER_SUITE[0]);
    for (name, packet) in &fixtures {
        assert_eq!(
            v1::expected(&packet.body).get(..3),
            Some(&[0xF5, 0x52, 1][..]),
            "{name}"
        );
    }
}
