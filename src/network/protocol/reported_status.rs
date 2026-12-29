//! What a session tells its peers about the inputs it holds.

use crate::network::messages::{ConnectionStatus, DropReceipt};

/// The connect statuses that go into a packet.
///
/// They are not always the session's own table. Peers treat a reported frame as final, for example
/// for their spectators. The cut of a removal comes from the receipts that the survivors reported
/// when it began, so a later input of the leaving player may be held but not reported (#1304).
/// Endpoints take only this type, so no sender can pass the table by mistake.
#[derive(Clone, Copy)]
pub(crate) struct ReportedStatus<'a>(pub(super) &'a [ConnectionStatus]);

impl<'a> ReportedStatus<'a> {
    /// `promised` holds the receipts that this session reported for a removal in progress.
    /// `scratch` is used only if one of them limits `table`.
    pub(crate) fn new(
        table: &'a [ConnectionStatus],
        promised: &[DropReceipt],
        scratch: &'a mut Vec<ConnectionStatus>,
    ) -> Self {
        let beyond = |receipt: &DropReceipt, status: &ConnectionStatus| {
            !status.disconnected && status.last_frame > receipt.contiguous_through
        };
        let limited = promised.iter().any(|receipt| {
            table
                .get(usize::from(receipt.target))
                .is_some_and(|status| beyond(receipt, status))
        });
        if !limited {
            return Self(table);
        }
        // alloc-bound: one entry per player, kept for the next packet.
        table.clone_into(scratch);
        for receipt in promised {
            if let Some(status) = scratch.get_mut(usize::from(receipt.target)) {
                if beyond(receipt, status) {
                    status.last_frame = receipt.contiguous_through;
                }
            }
        }
        Self(scratch)
    }

    /// For a session that takes no part in removals.
    pub(crate) const fn of_spectator(table: &'a [ConnectionStatus]) -> Self {
        Self(table)
    }
}

/// Endpoint tests have no session, and so no removal.
#[cfg(test)]
impl<'a, S: AsRef<[ConnectionStatus]> + ?Sized> From<&'a S> for ReportedStatus<'a> {
    fn from(table: &'a S) -> Self {
        Self(table.as_ref())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Frame;

    fn status(last_frame: i32, disconnected: bool) -> ConnectionStatus {
        ConnectionStatus {
            disconnected,
            last_frame: Frame::new(last_frame),
            ..ConnectionStatus::default()
        }
    }

    fn receipt(target: u16, contiguous_through: i32) -> DropReceipt {
        DropReceipt {
            target,
            contiguous_through: Frame::new(contiguous_through),
            ..DropReceipt::default()
        }
    }

    #[test]
    fn only_a_connected_target_past_its_promise_is_limited() {
        let table = [status(9, false), status(9, false), status(9, true)];
        // Player 0 has no promise, 1 is past it, 2 is gone already, and 7 does not exist.
        let promised = [receipt(1, 6), receipt(2, 6), receipt(7, 6)];
        let mut scratch = Vec::new();
        let ReportedStatus(reported) = ReportedStatus::new(&table, &promised, &mut scratch);
        let frames: Vec<_> = reported.iter().map(|s| s.last_frame.as_i32()).collect();
        assert_eq!(frames, [9, 6, 9]);
    }

    #[test]
    fn a_promise_never_raises_a_status() {
        let table = [status(4, false)];
        let mut scratch = Vec::new();
        let ReportedStatus(reported) = ReportedStatus::new(&table, &[receipt(0, 6)], &mut scratch);
        assert_eq!(reported, table);
        assert!(scratch.is_empty(), "the table itself is sent");
    }
}
