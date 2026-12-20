use std::fmt::Debug;
use std::io::{self, ErrorKind};

use crate::metrics::SocketMetrics;
use crate::network::codec;
use crate::network::messages::Message;
use crate::network::MAX_RECEIVE_MESSAGES_PER_POLL;
use crate::report_violation;
use crate::telemetry::{ViolationKind, ViolationSeverity};

pub(super) fn receive_all_messages_from<A: Debug>(
    recv_buffer: &mut [u8],
    adapter_name: &str,
    metrics: &mut SocketMetrics,
    mut receive_next: impl FnMut(&mut [u8]) -> io::Result<(usize, A)>,
) -> Vec<(A, Message)> {
    if recv_buffer.is_empty() {
        return Vec::new();
    }

    metrics.record_receive_poll();

    // Allocated lazily on the first decoded message: an idle poll must not
    // reserve an empty batch (a game polls every frame even when no datagram is
    // ready). The typical 1-4 messages then fit the first small reservation.
    let mut received_messages = Vec::new();

    let mut receive_attempts = 0usize;
    let mut reported_wire_rejects = 0u8;
    loop {
        if receive_attempts >= MAX_RECEIVE_MESSAGES_PER_POLL {
            metrics.record_receive_cap_saturation();
            report_violation!(
                ViolationSeverity::Warning,
                ViolationKind::NetworkProtocol,
                "{} receive attempts reached per-poll cap of {} datagram(s)",
                adapter_name,
                MAX_RECEIVE_MESSAGES_PER_POLL
            );
            return received_messages;
        }
        receive_attempts += 1;

        match receive_next(recv_buffer) {
            Ok((number_of_bytes, src_addr)) => {
                metrics.record_datagram_received(number_of_bytes);
                // Defensive check: if we received more bytes than buffer allows,
                // something is seriously wrong - skip this packet.
                if number_of_bytes > recv_buffer.len() {
                    metrics.record_datagram_rejected();
                    report_violation!(
                        ViolationSeverity::Error,
                        ViolationKind::NetworkProtocol,
                        "{} received {} bytes but buffer is only {} bytes",
                        adapter_name,
                        number_of_bytes,
                        recv_buffer.len()
                    );
                    continue;
                }

                // The bounds check above guarantees this slice exists; the
                // loop-top attempt cap bounds the decoded batch to the same
                // per-poll maximum, so no separate batch-cap branch is needed.
                let Some(buf_slice) = recv_buffer.get(..number_of_bytes) else {
                    metrics.record_datagram_rejected();
                    continue;
                };
                match codec::decode_message(buf_slice) {
                    Ok((msg, _consumed)) => {
                        // First decoded message in this poll sizes the batch for
                        // the typical 1-4 case; later messages reuse that
                        // capacity. Both paths stay fallible and guarded by
                        // MAX_RECEIVE_MESSAGES_PER_POLL raw receive attempts.
                        // If the batch reservation itself is refused, a
                        // single-slot retry keeps the just-decoded datagram.
                        let reserve = if received_messages.is_empty() { 4 } else { 1 };
                        // reserve-in-loop: guarded by MAX_RECEIVE_MESSAGES_PER_POLL raw receive attempts.
                        let reserved = if received_messages.try_reserve(reserve).is_ok() {
                            true
                        } else {
                            // reserve-in-loop: single-slot fallback keeps the just-decoded datagram.
                            received_messages.try_reserve(1).is_ok()
                        };
                        if !reserved {
                            report_violation!(
                                ViolationSeverity::Error,
                                ViolationKind::NetworkProtocol,
                                "Failed to reserve {} received message slot",
                                adapter_name
                            );
                            return received_messages;
                        }
                        metrics.record_message_decoded();
                        received_messages.push((src_addr, msg));
                    },
                    Err(_err) => {
                        metrics.record_datagram_rejected();
                        let reject = codec::classify_wire_bytes(buf_slice);
                        let bit = reject.rate_limit_bit();
                        if reported_wire_rejects & bit == 0 {
                            reported_wire_rejects |= bit;
                            report_violation!(
                                ViolationSeverity::Warning,
                                ViolationKind::NetworkProtocol,
                                "{} rejected datagram from {:?}: {}",
                                adapter_name,
                                src_addr,
                                reject
                            );
                        }
                    },
                }
            },
            // No more messages.
            Err(ref err) if err.kind() == ErrorKind::WouldBlock => return received_messages,
            // Datagram sockets can report this after send_to; keep draining until
            // WouldBlock or the raw-attempt cap is reached.
            Err(ref err) if err.kind() == ErrorKind::ConnectionReset => continue,
            // For other errors, log and stop receiving.
            Err(err) => {
                report_violation!(
                    ViolationSeverity::Error,
                    ViolationKind::NetworkProtocol,
                    "{} unexpected socket error: {:?}: {}",
                    adapter_name,
                    err.kind(),
                    err
                );
                return received_messages;
            },
        }
    }
}

#[cfg(test)]
#[allow(
    clippy::panic,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing
)]
mod tests;
