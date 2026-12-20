use crate::Frame;

/// The `NetworkStats` struct contains statistics about the current session.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash)]
#[must_use = "NetworkStats should be inspected or used after being queried"]
pub struct NetworkStats {
    /// The length of the queue containing UDP packets which have not yet been acknowledged by the end client.
    /// The length of the send queue is a rough indication of the quality of the connection. The longer the send queue, the higher the round-trip time between the
    /// clients. The send queue will also be longer than usual during high packet loss situations.
    pub send_queue_len: usize,
    /// The most recently measured round-trip packet transmission time, in
    /// milliseconds. The gauge updates through quality-report exchanges at
    /// [`ProtocolConfig::quality_report_interval`](crate::ProtocolConfig::quality_report_interval)
    /// (200 ms by default), not on every packet.
    pub ping: u128,
    /// The estimated outbound protocol demand for this peer, expressed as
    /// UDP-equivalent **kilobits per second** (bits ÷ 1000). Computed from the
    /// exact encoded size of every packet enqueued for socket submission plus an
    /// estimated per-packet UDP/IP header, averaged over the time since
    /// synchronization. This is offered demand, not socket-adapter acceptance or
    /// observed network throughput.
    pub kbps_sent: usize,

    /// The number of frames Fortress Rollback calculates that the local client is behind the remote client at this instant in time.
    /// For example, if at this instant the current game client is running frame 1002 and the remote game client is running frame 1009,
    /// this value will mostly likely roughly equal 7.
    pub local_frames_behind: i32,
    /// The same as [`local_frames_behind`](Self::local_frames_behind), but calculated from the perspective of the remote player.
    pub remote_frames_behind: i32,

    // === Checksum/Desync Detection Fields ===
    /// The most recent frame for which checksums were compared between peers.
    ///
    /// This is `None` if no checksum comparison has occurred yet (e.g., early
    /// in the session or if desync detection is disabled).
    pub last_compared_frame: Option<Frame>,

    /// The local checksum at [`last_compared_frame`](Self::last_compared_frame).
    ///
    /// This is the checksum computed locally from the saved game state at that frame.
    /// Compare with [`remote_checksum`](Self::remote_checksum) to check for desync.
    pub local_checksum: Option<u128>,

    /// The remote checksum at [`last_compared_frame`](Self::last_compared_frame).
    ///
    /// This is the checksum received from the remote peer for that frame.
    /// Compare with [`local_checksum`](Self::local_checksum) to check for desync.
    pub remote_checksum: Option<u128>,

    /// Whether checksums matched at the most recently compared frame.
    ///
    /// This is a convenience field derived from comparing
    /// [`local_checksum`](Self::local_checksum) and
    /// [`remote_checksum`](Self::remote_checksum). It is `None` if no
    /// comparison has occurred.
    ///
    /// * `Some(true)` - Checksums match, peers are synchronized
    /// * `Some(false)` - **DESYNC DETECTED** - game state has diverged
    /// * `None` - No comparison available yet
    ///
    pub checksums_match: Option<bool>,
}

impl NetworkStats {
    /// Creates a new `NetworkStats` instance with default values.
    pub fn new() -> Self {
        Self::default()
    }
}

impl std::fmt::Display for NetworkStats {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Destructure to ensure all fields are included when new fields are added.
        let Self {
            send_queue_len,
            ping,
            kbps_sent,
            local_frames_behind,
            remote_frames_behind,
            last_compared_frame,
            local_checksum,
            remote_checksum,
            checksums_match,
        } = self;

        write!(
            f,
            "NetworkStats {{ ping: {}ms, queue: {}, kbps: {}, local_behind: {}, remote_behind: {}",
            ping, send_queue_len, kbps_sent, local_frames_behind, remote_frames_behind
        )?;

        // Include checksum fields if any checksum data is available
        if last_compared_frame.is_some()
            || local_checksum.is_some()
            || remote_checksum.is_some()
            || checksums_match.is_some()
        {
            write!(f, ", last_compared_frame: ")?;
            match last_compared_frame {
                Some(frame) => write!(f, "{}", frame.as_i32())?,
                None => write!(f, "None")?,
            }

            write!(f, ", local_checksum: ")?;
            match local_checksum {
                Some(cs) => write!(f, "0x{:016x}", cs)?,
                None => write!(f, "None")?,
            }

            write!(f, ", remote_checksum: ")?;
            match remote_checksum {
                Some(cs) => write!(f, "0x{:016x}", cs)?,
                None => write!(f, "None")?,
            }

            write!(f, ", checksums_match: ")?;
            match checksums_match {
                Some(true) => write!(f, "true")?,
                Some(false) => write!(f, "false")?,
                None => write!(f, "None")?,
            }
        }

        write!(f, " }}")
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
