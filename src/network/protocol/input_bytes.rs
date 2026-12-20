//! Byte-encoded input data for network transmission.
//!
//! This module contains the internal `InputBytes` type used for serializing
//! and deserializing player inputs for network transmission.

use std::collections::BTreeMap;

use smallvec::SmallVec;

use crate::frame_info::PlayerInput;
use crate::network::codec;
use crate::report_violation;
use crate::telemetry::{ViolationKind, ViolationSeverity};
use crate::{
    Config, FortressError, Frame, InternalErrorKind, PlayerHandle, SerializationErrorKind,
};

/// Read-only input staging used by protocol serialization.
///
/// Implementations expose lookup by player handle; `InputBytes` owns the
/// ascending handle walk so storage choice cannot change wire ordering.
pub(crate) trait InputSource<T: Config> {
    fn get(&self, handle: PlayerHandle) -> Option<&PlayerInput<T::Input>>;

    fn serializable_len(&self, num_players: usize) -> usize;
}

impl<T: Config> InputSource<T> for BTreeMap<PlayerHandle, PlayerInput<T::Input>> {
    fn get(&self, handle: PlayerHandle) -> Option<&PlayerInput<T::Input>> {
        self.get(&handle)
    }

    fn serializable_len(&self, num_players: usize) -> usize {
        self.keys()
            .filter(|handle| handle.as_usize() < num_players)
            .count()
    }
}

impl<T: Config> InputSource<T> for [Option<PlayerInput<T::Input>>] {
    fn get(&self, handle: PlayerHandle) -> Option<&PlayerInput<T::Input>> {
        self.get(handle.as_usize()).and_then(Option::as_ref)
    }

    fn serializable_len(&self, num_players: usize) -> usize {
        self.iter().take(num_players).flatten().count()
    }
}

/// Complete per-slot input vectors in ascending [`PlayerHandle`] order, as
/// produced by [`SyncLayer::confirmed_inputs`]. Index `i` is the input for
/// handle `i`, and every registered slot is present (a disconnected slot is a
/// blank entry), so this borrows the vector directly instead of rebuilding a
/// per-frame handle-keyed map on the spectator-send path.
///
/// [`SyncLayer::confirmed_inputs`]: crate::sync_layer::SyncLayer::confirmed_inputs
impl<T: Config> InputSource<T> for [PlayerInput<T::Input>] {
    fn get(&self, handle: PlayerHandle) -> Option<&PlayerInput<T::Input>> {
        self.get(handle.as_usize())
    }

    fn serializable_len(&self, num_players: usize) -> usize {
        self.len().min(num_players)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum InputBytesDecodeError {
    AllocationFailed {
        requested_players: usize,
    },
    ZeroPlayers,
    ByteLengthNotDivisible {
        byte_len: usize,
        num_players: usize,
    },
    PlayerByteRangeOutOfBounds {
        player: usize,
        start: usize,
        end: usize,
        byte_len: usize,
    },
    PlayerDecodeFailed {
        player: usize,
    },
    PlayerDecodeTrailingBytes {
        player: usize,
        consumed: usize,
        slice_len: usize,
    },
}

/// Byte-encoded data representing the inputs of a client, possibly for multiple players at the same time.
#[derive(Clone)]
pub(super) struct InputBytes {
    /// The frame to which this info belongs to. -1/[`Frame::NULL`] represents an invalid frame
    pub frame: Frame,
    /// An input buffer that will hold input data
    pub bytes: Vec<u8>,
}

impl InputBytes {
    fn player_input_byte_partition_size(
        byte_len: usize,
        num_players: usize,
    ) -> Result<usize, InputBytesDecodeError> {
        if num_players == 0 {
            return Err(InputBytesDecodeError::ZeroPlayers);
        }

        if byte_len % num_players != 0 {
            return Err(InputBytesDecodeError::ByteLengthNotDivisible {
                byte_len,
                num_players,
            });
        }

        Ok(byte_len / num_players)
    }

    fn player_byte_range(
        player: usize,
        size: usize,
        byte_len: usize,
    ) -> Result<std::ops::Range<usize>, InputBytesDecodeError> {
        let start =
            player
                .checked_mul(size)
                .ok_or(InputBytesDecodeError::PlayerByteRangeOutOfBounds {
                    player,
                    start: player.saturating_mul(size),
                    end: usize::MAX,
                    byte_len,
                })?;
        let end =
            start
                .checked_add(size)
                .ok_or(InputBytesDecodeError::PlayerByteRangeOutOfBounds {
                    player,
                    start,
                    end: usize::MAX,
                    byte_len,
                })?;
        if end > byte_len {
            return Err(InputBytesDecodeError::PlayerByteRangeOutOfBounds {
                player,
                start,
                end,
                byte_len,
            });
        }
        Ok(start..end)
    }

    /// Creates a zeroed InputBytes for the given number of players.
    ///
    /// # Errors
    ///
    /// Returns a structured serialization or allocation error when the buffer
    /// cannot be constructed.
    pub fn zeroed<T: Config>(num_players: usize) -> Result<Self, FortressError> {
        // Measure once to get the size of the default input without allocating
        // an intermediate serialized buffer.
        let input_size = codec::encoded_len(&T::Input::default()).map_err(|error| {
            report_violation!(
                ViolationSeverity::Critical,
                ViolationKind::InternalError,
                "Failed to serialize default input type: {}",
                error
            );
            SerializationErrorKind::EndpointCreationFailed
        })?;
        if input_size == 0 {
            return Err(SerializationErrorKind::InputSerializedSizeZero.into());
        }

        let size = input_size.checked_mul(num_players).ok_or({
            FortressError::SerializationErrorStructured {
                kind: SerializationErrorKind::InputSerializedFrameTooLarge {
                    frame_len: usize::MAX,
                    max: crate::rle::DEFAULT_MAX_DECODED_LEN,
                },
            }
        })?;
        let mut bytes = Vec::new();
        bytes
            .try_reserve_exact(size)
            .map_err(|_error| crate::error::allocation_failed("input_bytes.zeroed", size))?;
        bytes.extend(std::iter::repeat_n(0, size));
        Ok(Self {
            frame: Frame::NULL,
            bytes,
        })
    }

    /// Creates an InputBytes from the given inputs, rejecting per-player values
    /// whose serialized length differs from `Config::Input::default()`.
    pub fn try_from_inputs<T: Config>(
        num_players: usize,
        inputs: &(impl InputSource<T> + ?Sized),
    ) -> Result<Self, FortressError> {
        let mut bytes = Vec::new();
        let frame = Self::encode_inputs_into::<T>(num_players, inputs, &mut bytes)?;
        Ok(Self { frame, bytes })
    }

    /// Encodes the given inputs into `bytes`, replacing its contents and
    /// reusing its capacity, and returns their frame. The bytes are exactly
    /// those [`Self::try_from_inputs`] produces, so a session can encode a
    /// frame once and share it with every endpoint (#893).
    pub fn encode_inputs_into<T: Config>(
        num_players: usize,
        inputs: &(impl InputSource<T> + ?Sized),
        bytes: &mut Vec<u8>,
    ) -> Result<Frame, FortressError> {
        bytes.clear();
        let input_size = codec::encoded_len(&T::Input::default()).map_err(|err| {
            report_violation!(
                ViolationSeverity::Critical,
                ViolationKind::InternalError,
                "Failed to measure default input type serialization: {}",
                err
            );
            SerializationErrorKind::EndpointCreationFailed
        })?;
        if input_size == 0 {
            return Err(SerializationErrorKind::InputSerializedSizeZero.into());
        }

        let serializable_inputs = inputs.serializable_len(num_players);
        let estimated_size = input_size.checked_mul(serializable_inputs).ok_or({
            FortressError::SerializationErrorStructured {
                kind: SerializationErrorKind::InputSerializedFrameTooLarge {
                    frame_len: usize::MAX,
                    max: crate::rle::DEFAULT_MAX_DECODED_LEN,
                },
            }
        })?;
        bytes.try_reserve_exact(estimated_size).map_err(|_err| {
            crate::error::allocation_failed("input_bytes.from_inputs", estimated_size)
        })?;
        let mut frame = Frame::NULL;
        // in ascending order
        for handle in 0..num_players {
            if let Some(input) = inputs.get(PlayerHandle::new(handle)) {
                let input_len = codec::encoded_len(&input.input).map_err(|err| {
                    report_violation!(
                        ViolationSeverity::Error,
                        ViolationKind::NetworkProtocol,
                        "Failed to measure input serialization for player {}: {}",
                        handle,
                        err
                    );
                    SerializationErrorKind::EndpointCreationFailed
                })?;
                if input_len != input_size {
                    report_violation!(
                        ViolationSeverity::Error,
                        ViolationKind::NetworkProtocol,
                        "Serialized input for player {} is {} byte(s), expected {}",
                        handle,
                        input_len,
                        input_size
                    );
                    return Err(FortressError::InternalErrorStructured {
                        kind: InternalErrorKind::InputEncodeLengthMismatch {
                            player: handle,
                            input_len,
                            expected_len: input_size,
                        },
                    });
                }

                // Track the frame - use the first non-NULL frame we see.
                // All inputs in a single send *should* have the same frame, but if not,
                // log it and continue with the first frame (the data is still valid).
                if frame == Frame::NULL && input.frame != Frame::NULL {
                    frame = input.frame;
                } else if frame != Frame::NULL && input.frame != Frame::NULL && frame != input.frame
                {
                    // This indicates a bug in the calling code, but we can still
                    // proceed - the serialized bytes are correct, just the frame
                    // metadata is inconsistent.
                    report_violation!(
                        ViolationSeverity::Warning,
                        ViolationKind::InternalError,
                        "Input frame mismatch during serialization: using frame {:?}, but player {} has frame {:?}",
                        frame,
                        handle,
                        input.frame
                    );
                }

                if let Err(e) = codec::encode_append(&input.input, bytes) {
                    report_violation!(
                        ViolationSeverity::Error,
                        ViolationKind::NetworkProtocol,
                        "Failed to serialize input for player {}: {}. This likely indicates a bug in your Config::Input serialization.",
                        handle,
                        e
                    );
                    return Err(SerializationErrorKind::EndpointCreationFailed.into());
                }
            }
        }
        Ok(frame)
    }

    /// Creates an InputBytes from the given inputs.
    ///
    /// If serialization fails (which should never happen with a properly implemented Config::Input),
    /// returns an empty InputBytes and logs an error via the violation reporter.
    #[cfg(test)]
    pub fn from_inputs<T: Config>(
        num_players: usize,
        inputs: &BTreeMap<PlayerHandle, PlayerInput<T::Input>>,
    ) -> Self {
        match Self::try_from_inputs::<T>(num_players, inputs) {
            Ok(input_bytes) => input_bytes,
            Err(err) => {
                report_violation!(
                    ViolationSeverity::Error,
                    ViolationKind::NetworkProtocol,
                    "Failed to serialize input bytes: {:?}",
                    err
                );
                Self {
                    frame: Frame::NULL,
                    bytes: Vec::new(),
                }
            },
        }
    }

    /// Converts InputBytes to a vector of PlayerInput, rejecting malformed data
    /// without returning partial results.
    pub fn try_to_player_inputs_exact<T: Config>(
        &self,
        num_players: usize,
    ) -> Result<SmallVec<[PlayerInput<T::Input>; 4]>, InputBytesDecodeError> {
        let size = Self::player_input_byte_partition_size(self.bytes.len(), num_players)?;

        let mut player_inputs = SmallVec::new();
        if player_inputs.try_reserve(num_players).is_err() {
            return Err(InputBytesDecodeError::AllocationFailed {
                requested_players: num_players,
            });
        }

        for p in 0..num_players {
            let range = Self::player_byte_range(p, size, self.bytes.len())?;
            let Some(player_byte_slice) = self.bytes.get(range.clone()) else {
                return Err(InputBytesDecodeError::PlayerByteRangeOutOfBounds {
                    player: p,
                    start: range.start,
                    end: range.end,
                    byte_len: self.bytes.len(),
                });
            };
            // Bounded decoding keeps malformed length-prefixed `Config::Input`
            // implementations from allocating past the protocol receive cap.
            match codec::decode_bounded_with_consumed::<T::Input>(player_byte_slice) {
                Ok((input, consumed)) if consumed == player_byte_slice.len() => {
                    player_inputs.push(PlayerInput::new(self.frame, input));
                },
                Ok((_input, consumed)) => {
                    return Err(InputBytesDecodeError::PlayerDecodeTrailingBytes {
                        player: p,
                        consumed,
                        slice_len: player_byte_slice.len(),
                    });
                },
                Err(_e) => {
                    return Err(InputBytesDecodeError::PlayerDecodeFailed { player: p });
                },
            }
        }
        Ok(player_inputs)
    }

    /// Converts InputBytes to a vector of PlayerInput.
    ///
    /// If the data is malformed or deserialization fails, returns an empty vector and logs an error.
    #[cfg(test)]
    pub fn to_player_inputs<T: Config>(&self, num_players: usize) -> Vec<PlayerInput<T::Input>> {
        match self.try_to_player_inputs_exact::<T>(num_players) {
            Ok(player_inputs) => player_inputs.into_vec(),
            Err(err) => {
                log_input_decode_error(err);
                Vec::new()
            },
        }
    }
}

pub(super) fn log_input_decode_error(err: InputBytesDecodeError) {
    match err {
        InputBytesDecodeError::AllocationFailed { requested_players } => {
            report_violation!(
                ViolationSeverity::Error,
                ViolationKind::NetworkProtocol,
                "Failed to reserve {} player inputs for deserialization",
                requested_players
            );
        },
        InputBytesDecodeError::ZeroPlayers => {
            report_violation!(
                ViolationSeverity::Error,
                ViolationKind::NetworkProtocol,
                "Cannot convert InputBytes with num_players=0"
            );
        },
        InputBytesDecodeError::ByteLengthNotDivisible {
            byte_len,
            num_players,
        } => {
            report_violation!(
                ViolationSeverity::Error,
                ViolationKind::NetworkProtocol,
                "InputBytes length {} is not divisible by num_players {}",
                byte_len,
                num_players
            );
        },
        InputBytesDecodeError::PlayerByteRangeOutOfBounds {
            player,
            start,
            end,
            byte_len,
        } => {
            report_violation!(
                ViolationSeverity::Error,
                ViolationKind::NetworkProtocol,
                "Invalid byte range for player {}: {}..{} (total length: {})",
                player,
                start,
                end,
                byte_len
            );
        },
        InputBytesDecodeError::PlayerDecodeFailed { player } => {
            report_violation!(
                ViolationSeverity::Error,
                ViolationKind::NetworkProtocol,
                "Failed to deserialize input for player {}. This may indicate network corruption or a bug in your Config::Input deserialization.",
                player
            );
        },
        InputBytesDecodeError::PlayerDecodeTrailingBytes {
            player,
            consumed,
            slice_len,
        } => {
            report_violation!(
                ViolationSeverity::Error,
                ViolationKind::NetworkProtocol,
                "Input for player {} consumed {} byte(s) from a {} byte slice",
                player,
                consumed,
                slice_len
            );
        },
    }
}

// ============================================================================
// TESTS
// ============================================================================

#[cfg(test)]
#[allow(
    clippy::panic,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing
)]
mod tests;

// =============================================================================
// Kani Formal Verification Proofs
//
// These proofs verify key invariants of the InputBytes type.
//
// ## Verified Invariants
//
// 1. **InputBytes Construction**: Direct construction preserves frame and bytes
// 2. **Clone Correctness**: Cloning preserves all fields
// 3. **Frame Preservation**: Frame value is correctly stored and retrieved
// 4. **Slice Bounds Safety**: Player byte ranges are always valid
// 5. **Frame Selection Logic**: First non-NULL frame is correctly selected
//
// ## Design Notes
//
// InputBytes::zeroed, from_inputs, and to_player_inputs require codec operations
// which are difficult to verify in Kani. We focus on testing the InputBytes type
// directly by instantiating it and verifying its structural invariants.
// =============================================================================
#[cfg(kani)]
// Syntax-only cargo-mutants skip marker; Kani owns this cfg-disabled proof module.
#[cfg_attr(any(), mutants::skip)]
mod kani_proofs;
