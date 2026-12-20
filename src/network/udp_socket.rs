use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket};

use crate::metrics::SocketMetrics;
use crate::network::buffer::{report_send_buffer_too_small, zeroed_buffer};
use crate::network::codec;
use crate::network::socket_receive;
use crate::report_violation;
use crate::telemetry::{ViolationKind, ViolationSeverity};
use crate::{network::messages::Message, NonBlockingSocket};

const RECV_BUFFER_SIZE: usize = 4096;
/// Size of the pre-allocated send buffer. This should be large enough to hold
/// any message we might send. 1KB is generous for typical network messages.
const SEND_BUFFER_SIZE: usize = 1024;
/// A packet larger than this may be fragmented, so ideally we wouldn't send packets larger than
/// this.
/// Source: <https://stackoverflow.com/a/35697810/775982>
const IDEAL_MAX_UDP_PACKET_SIZE: usize = 508;

/// A simple non-blocking UDP socket to use with Fortress Rollback Sessions. Listens to 0.0.0.0 on a given port.
///
/// # Performance
///
/// This socket maintains internal buffers for both sending and receiving to minimize
/// allocations in the hot path. The send buffer is reused across calls to [`send_to`],
/// and the receive buffer is sized to handle typical UDP MTU sizes.
///
/// [`send_to`]: NonBlockingSocket::send_to
#[derive(Debug)]
pub struct UdpNonBlockingSocket {
    socket: UdpSocket,
    /// Receive buffer - reused across recv_from calls
    recv_buffer: Vec<u8>,
    /// Send buffer - reused across send_to calls to avoid allocation
    send_buffer: Vec<u8>,
    /// Adapter-level transport counters exposed through the session metrics.
    metrics: SocketMetrics,
}

impl UdpNonBlockingSocket {
    /// Binds an UDP Socket to 0.0.0.0:port and set it to non-blocking mode.
    pub fn bind_to_port(port: u16) -> Result<Self, std::io::Error> {
        Self::bind_to_port_with_buffer_sizes(port, RECV_BUFFER_SIZE, SEND_BUFFER_SIZE)
    }

    /// Binds a UDP socket with caller-configured receive and send buffer sizes.
    ///
    /// The default [`bind_to_port`](Self::bind_to_port) constructor uses 4 KiB
    /// receive and 1 KiB send buffers. Applications with larger serialized
    /// inputs can raise either value without implementing a custom socket.
    ///
    /// # Errors
    ///
    /// Returns [`std::io::ErrorKind::InvalidInput`] if
    /// either size is `0` (a zero-length socket buffer can never send or
    /// receive), and propagates any error from binding the underlying socket.
    pub fn bind_to_port_with_buffer_sizes(
        port: u16,
        recv_buffer_size: usize,
        send_buffer_size: usize,
    ) -> Result<Self, std::io::Error> {
        let addr = SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), port);
        let socket = UdpSocket::bind(addr)?;
        socket.set_nonblocking(true)?;
        Self::from_socket_with_buffer_sizes(socket, recv_buffer_size, send_buffer_size)
    }

    /// Wraps an existing UDP socket with caller-configured buffers.
    ///
    /// # Errors
    ///
    /// Returns [`std::io::ErrorKind::InvalidInput`] if
    /// either size is `0` (a zero-length socket buffer can never send or
    /// receive).
    pub fn from_socket_with_buffer_sizes(
        socket: UdpSocket,
        recv_buffer_size: usize,
        send_buffer_size: usize,
    ) -> Result<Self, std::io::Error> {
        Ok(Self {
            socket,
            recv_buffer: zeroed_buffer(recv_buffer_size, "udp recv buffer")?,
            send_buffer: zeroed_buffer(send_buffer_size, "udp send buffer")?,
            metrics: SocketMetrics::default(),
        })
    }

    /// Returns the local address this socket is bound to.
    ///
    /// This is useful when binding to port 0 (ephemeral port) to discover
    /// the actual port assigned by the operating system.
    ///
    /// # Example
    ///
    /// ```ignore
    /// let socket = UdpNonBlockingSocket::bind_to_port(0)?;
    /// let local_addr = socket.local_addr()?;
    /// println!("Bound to port: {}", local_addr.port());
    /// ```
    ///
    /// # Errors
    ///
    /// Returns an error if the socket's local address cannot be retrieved.
    pub fn local_addr(&self) -> Result<SocketAddr, std::io::Error> {
        self.socket.local_addr()
    }
}

impl NonBlockingSocket<SocketAddr> for UdpNonBlockingSocket {
    fn send_to(&mut self, msg: &Message, addr: &SocketAddr) {
        // Serialize into the pre-allocated send buffer to avoid allocation.
        // This is the hot path for network sends.
        let len = match codec::encode_into(msg, &mut self.send_buffer) {
            Ok(len) => len,
            Err(codec::CodecError::BufferTooSmall { provided, .. }) => {
                // The message is larger than our send buffer. This is unusual but we can
                // handle it by falling back to allocation. Log a warning since this suggests
                // the message is unusually large (possibly large input structs).
                report_send_buffer_too_small(msg, provided);
                // Fall back to allocating encode
                match codec::encode(msg) {
                    Ok(buf) => {
                        Self::send_encoded_packet(&self.socket, &mut self.metrics, &buf, addr);
                        return;
                    },
                    Err(e) => {
                        report_violation!(
                            ViolationSeverity::Error,
                            ViolationKind::NetworkProtocol,
                            "Failed to serialize message: {}",
                            e
                        );
                        return;
                    },
                }
            },
            Err(e) => {
                report_violation!(
                    ViolationSeverity::Error,
                    ViolationKind::NetworkProtocol,
                    "Failed to serialize message: {}",
                    e
                );
                return;
            },
        };

        let buf_slice = self.send_buffer.get(..len).unwrap_or_else(|| {
            report_violation!(
                ViolationSeverity::Error,
                ViolationKind::NetworkProtocol,
                "send_buffer slice [..{}] out of bounds (buffer size: {})",
                len,
                self.send_buffer.len()
            );
            &[]
        });
        Self::send_encoded_packet(&self.socket, &mut self.metrics, buf_slice, addr);
    }

    fn receive_all_messages(&mut self) -> Vec<(SocketAddr, Message)> {
        let socket = &self.socket;
        socket_receive::receive_all_messages_from(
            &mut self.recv_buffer,
            "UDP",
            &mut self.metrics,
            |buffer| socket.recv_from(buffer),
        )
    }

    fn socket_metrics(&self) -> SocketMetrics {
        self.metrics
    }
}

impl UdpNonBlockingSocket {
    /// Sends an already-encoded packet to the given address.
    ///
    /// This is a helper that handles packet size warnings and send errors.
    fn send_encoded_packet(
        socket: &UdpSocket,
        metrics: &mut SocketMetrics,
        buf: &[u8],
        addr: &SocketAddr,
    ) {
        // Overly large packets risk being fragmented, which can increase packet loss (any fragment
        // of a packet getting lost will cause the whole fragment to be lost), or increase latency
        // to be delayed (have to wait for all fragments to arrive).
        //
        // And if there's a large packet that's being sent, it's basically guaranteed that it's
        // because consuming code has submitted an input struct that is too large (and/or too large
        // a prediction window on too poor a connection, and/or the input struct did not delta
        // encode well). So we should let the user of fortress-rollback know about that, so they can fix it by
        // reducing the size of their input struct.
        //
        // On the other hand, the occasional large packet is kind of harmless - whether it gets
        // fragmented or not, the odds are that it will get through unless the connection is truly
        // horrible. So, we'll just log a warning.
        if buf.len() > IDEAL_MAX_UDP_PACKET_SIZE {
            report_violation!(
                ViolationSeverity::Warning,
                ViolationKind::NetworkProtocol,
                "Sending UDP packet of size {} bytes, which is larger than ideal ({})",
                buf.len(),
                IDEAL_MAX_UDP_PACKET_SIZE
            );
        }

        // Send the packet; if this fails, log an error but don't panic.
        // UDP is best-effort, so dropped packets are expected behavior.
        match socket.send_to(buf, addr) {
            Ok(_len) => metrics.record_datagram_sent(buf.len()),
            Err(e) => {
                metrics.record_send_failure();
                report_violation!(
                    ViolationSeverity::Warning,
                    ViolationKind::NetworkProtocol,
                    "Failed to send UDP packet to {}: {}",
                    addr,
                    e
                );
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
