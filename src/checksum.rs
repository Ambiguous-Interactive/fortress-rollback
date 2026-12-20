//! State checksum utilities for rollback networking.
//!
//! This module provides deterministic checksum computation for game states,
//! essential for desync detection in peer-to-peer rollback networking.
//!
//! # Why Checksums?
//!
//! In rollback networking, peers periodically exchange state checksums to verify
//! they are simulating the same game state. If checksums differ, a desync has
//! occurred, allowing early detection and potential recovery.
//!
//! # Determinism Requirements
//!
//! For checksums to be useful, they must be **deterministic across all peers**:
//!
//! - Same state → same serialized bytes → same checksum
//! - Serialization must be platform-independent (fixed-size integers)
//! - Hash algorithm must be deterministic (no random seeds)
//!
//! # Usage
//!
//! The [`compute_checksum`] function provides a one-liner for state checksums:
//!
//! ```
//! use fortress_rollback::checksum::compute_checksum;
//! use serde::{Serialize, Deserialize};
//!
//! #[derive(Serialize, Deserialize)]
//! struct GameState {
//!     frame: u32,
//!     player_x: f32,
//!     player_y: f32,
//! }
//!
//! let state = GameState { frame: 100, player_x: 1.0, player_y: 2.0 };
//! let checksum = compute_checksum(&state)?;
//!
//! // Same state produces same checksum
//! let checksum2 = compute_checksum(&state)?;
//! assert_eq!(checksum, checksum2);
//! # Ok::<(), fortress_rollback::checksum::ChecksumError>(())
//! ```
//!
//! # Integration with `SaveGameState`
//!
//! Use checksums when handling [`FortressRequest::SaveGameState`]:
//!
//! ```ignore
//! use fortress_rollback::{FortressRequest, checksum::compute_checksum};
//!
//! match request {
//!     FortressRequest::SaveGameState { cell, frame } => {
//!         let checksum = compute_checksum(&game_state).ok();
//!         cell.save(frame, Some(game_state.clone()), checksum);
//!     }
//!     // ...
//! }
//! ```
//!
//! # Performance Considerations
//!
//! Computing checksums requires serializing the entire game state, which can be
//! expensive for large states. Consider:
//!
//! - **Checksum frequency**: Not every frame needs a checksum. Common patterns:
//!   - Every N frames (e.g., every 60 frames = once per second at 60 FPS)
//!   - Only for confirmed frames (after receiving remote inputs)
//!
//! - **State design**: Keep frequently-checksummed state minimal. Separate
//!   cosmetic state (particles, animations) from deterministic state (positions,
//!   health).
//!
//! # Alternative: Fletcher-16
//!
//! For a simpler, faster checksum (at the cost of collision resistance), use
//! [`fletcher16`]. This is commonly used in game networking:
//!
//! ```
//! use fortress_rollback::checksum::{compute_checksum_fletcher16, fletcher16};
//!
//! // Direct computation on serializable state
//! # use serde::{Serialize, Deserialize};
//! # #[derive(Serialize)]
//! # struct GameState { frame: u32 }
//! # let state = GameState { frame: 100 };
//! let checksum = compute_checksum_fletcher16(&state).expect("should serialize");
//!
//! // Or compute on raw bytes
//! let bytes = b"game state bytes";
//! let checksum_u16 = fletcher16(bytes);
//! ```
//!
//! [`FortressRequest::SaveGameState`]: crate::FortressRequest::SaveGameState

use crate::hash::DeterministicHasher;
use crate::network::codec::{encode_single_pass, CodecError};
use serde::Serialize;
use std::hash::Hasher;

/// Computes a deterministic `u128` checksum of a serializable game state.
///
/// This function:
/// 1. Serializes the state using the bincode-compatible codec with fixed-integer encoding
/// 2. Hashes the serialized bytes using FNV-1a
/// 3. Returns the hash as `u128` (matching [`GameStateCell::save`] signature)
///
/// # Returns
///
/// - `Ok(u128)` - The computed checksum
/// - `Err(ChecksumError)` - If serialization fails
///
/// # Determinism
///
/// The checksum is deterministic across:
/// - Multiple calls with the same state
/// - Different processes
/// - Different platforms (using fixed-integer encoding)
///
/// # Example
///
/// ```
/// use fortress_rollback::checksum::{compute_checksum, ChecksumError};
/// use serde::Serialize;
///
/// #[derive(Serialize)]
/// struct State {
///     frame: u32,
///     position: (f32, f32),
/// }
///
/// let state = State { frame: 42, position: (1.0, 2.0) };
/// let checksum = compute_checksum(&state)?;
///
/// // Deterministic: same state = same checksum
/// assert_eq!(checksum, compute_checksum(&state)?);
/// # Ok::<(), ChecksumError>(())
/// ```
///
/// # Integration with SaveGameState
///
/// ```ignore
/// FortressRequest::SaveGameState { cell, frame } => {
///     let checksum = compute_checksum(&game_state).ok();
///     cell.save(frame, Some(game_state.clone()), checksum);
/// }
/// ```
///
/// [`GameStateCell::save`]: crate::GameStateCell::save
pub fn compute_checksum<T: Serialize>(state: &T) -> Result<u128, ChecksumError> {
    let bytes = encode_single_pass(state)?;
    Ok(hash_bytes_fnv1a(&bytes))
}

/// Computes a Fletcher-16 checksum of a serializable game state.
///
/// Fletcher-16 is a simpler, faster checksum algorithm that produces a 16-bit
/// result (returned as `u128` for API consistency). It has weaker collision
/// resistance than FNV-1a but is faster to compute.
///
/// # When to Use
///
/// - Performance is critical and collision resistance is less important
/// - State is small enough that collisions are unlikely
/// - Following existing conventions (many game networking implementations use Fletcher)
///
/// # Example
///
/// ```
/// use fortress_rollback::checksum::compute_checksum_fletcher16;
/// use serde::Serialize;
///
/// #[derive(Serialize)]
/// struct State { frame: u32 }
///
/// let checksum = compute_checksum_fletcher16(&State { frame: 100 })?;
/// assert!(checksum > 0);
/// # Ok::<(), fortress_rollback::checksum::ChecksumError>(())
/// ```
pub fn compute_checksum_fletcher16<T: Serialize>(state: &T) -> Result<u128, ChecksumError> {
    let bytes = encode_single_pass(state).map_err(|e| {
        ChecksumError::serialization_failed(ChecksumAlgorithm::Fletcher16, e.to_string())
    })?;
    Ok(u128::from(fletcher16(&bytes)))
}

/// Computes a deterministic FNV-1a hash of raw bytes and returns it as `u128`.
///
/// This is a lower-level function for when you've already serialized your state
/// or need to hash arbitrary byte data.
///
/// # Example
///
/// ```
/// use fortress_rollback::checksum::hash_bytes_fnv1a;
///
/// let bytes = b"some game state bytes";
/// let hash = hash_bytes_fnv1a(bytes);
///
/// // Deterministic
/// assert_eq!(hash, hash_bytes_fnv1a(bytes));
/// ```
#[inline]
#[must_use]
pub fn hash_bytes_fnv1a(bytes: &[u8]) -> u128 {
    let mut hasher = DeterministicHasher::new();
    hasher.write(bytes);
    u128::from(hasher.finish())
}

/// Computes the Fletcher-16 checksum of a byte slice.
///
/// Fletcher-16 is a simple, fast checksum algorithm that provides reasonable
/// error detection for small to medium data sizes. It's commonly used in game
/// networking for state validation.
///
/// # Algorithm
///
/// The algorithm maintains two running sums:
/// - `sum1`: Simple sum of all bytes (mod 255)
/// - `sum2`: Sum of all intermediate `sum1` values (mod 255)
///
/// The final checksum is `(sum2 << 8) | sum1`.
///
/// # Example
///
/// ```
/// use fortress_rollback::checksum::fletcher16;
///
/// let data = b"hello world";
/// let checksum = fletcher16(data);
///
/// // Deterministic
/// assert_eq!(checksum, fletcher16(data));
/// ```
///
/// # References
///
/// - [Wikipedia: Fletcher's checksum](https://en.wikipedia.org/wiki/Fletcher%27s_checksum)
#[inline]
#[must_use]
pub fn fletcher16(data: &[u8]) -> u16 {
    // Defer the modulo reduction to one block at a time: `u32` accumulation
    // over at most 4096 bytes (the standard Fletcher block bound is 5803 for
    // an empty start) cannot overflow, and modular arithmetic makes the
    // deferred reduction bit-identical to the per-byte form. This removes two
    // integer divisions per input byte, which dominated the old loop.
    const BLOCK: usize = 4096;

    let mut sum1: u16 = 0;
    let mut sum2: u16 = 0;
    for chunk in data.chunks(BLOCK) {
        let mut block_sum1 = u32::from(sum1);
        let mut block_sum2 = u32::from(sum2);
        for &byte in chunk {
            block_sum1 += u32::from(byte);
            block_sum2 += block_sum1;
        }
        sum1 = u16::try_from(block_sum1 % 255).unwrap_or(0);
        sum2 = u16::try_from(block_sum2 % 255).unwrap_or(0);
    }

    (sum2 << 8) | sum1
}

/// Represents what checksum algorithm was being computed when an error occurred.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ChecksumAlgorithm {
    /// FNV-1a hashing (used by [`compute_checksum`]).
    Fnv1a,
    /// Fletcher-16 checksum (used by [`compute_checksum_fletcher16`]).
    Fletcher16,
}

impl std::fmt::Display for ChecksumAlgorithm {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Fnv1a => write!(f, "FNV-1a"),
            Self::Fletcher16 => write!(f, "Fletcher-16"),
        }
    }
}

/// Errors that can occur during checksum computation.
///
/// # Why String for Error Messages?
///
/// Similar to [`CodecError`], this error type stores
/// the underlying error message as a `String` rather than a structured enum. This is
/// intentional:
///
/// 1. **Wraps CodecError**: Checksum computation uses the codec module for serialization,
///    and [`CodecError`] already stores bincode errors as strings (since bincode errors
///    are opaque).
///
/// 2. **Not on the hot path**: Checksum errors occur during exceptional conditions
///    (serialization failures), not during normal game loop execution. The allocation
///    cost of a String is negligible for error paths.
///
/// 3. **Diagnostic preservation**: The serialization error message contains useful
///    diagnostic information about why serialization failed (e.g., "sequence too long",
///    "unsupported type").
///
/// For hot-path error handling, we use structured enums. See
/// [`RleDecodeReason`] for an example.
///
/// [`CodecError`]: crate::network::codec::CodecError
/// [`RleDecodeReason`]: crate::RleDecodeReason
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChecksumError {
    /// Serialization of the state failed.
    ///
    /// This typically occurs if the state contains unsupported types or
    /// if there's an issue with the serde implementation.
    SerializationFailed {
        /// The checksum algorithm that was being computed.
        algorithm: ChecksumAlgorithm,
        /// The underlying error message from the serializer.
        ///
        /// This is a `String` because it wraps [`CodecError`],
        /// which stores bincode errors as strings (since bincode errors are opaque).
        message: String,
    },
}

impl ChecksumError {
    /// Creates a new serialization error for the given algorithm.
    pub fn serialization_failed(algorithm: ChecksumAlgorithm, message: impl Into<String>) -> Self {
        Self::SerializationFailed {
            algorithm,
            message: message.into(),
        }
    }
}

impl From<CodecError> for ChecksumError {
    fn from(err: CodecError) -> Self {
        // Default to FNV-1a since that's the primary checksum algorithm
        Self::SerializationFailed {
            algorithm: ChecksumAlgorithm::Fnv1a,
            message: err.to_string(),
        }
    }
}

impl std::fmt::Display for ChecksumError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::SerializationFailed { algorithm, message } => {
                write!(
                    f,
                    "{algorithm} checksum failed: serialization error: {message}"
                )
            },
        }
    }
}

impl std::error::Error for ChecksumError {}

// =============================================================================
// Unit Tests
// =============================================================================
//
// Note: Many determinism and consistency tests have been consolidated into
// property tests in the `property_tests` module below. The remaining unit tests
// cover:
// - Edge cases with specific known values (empty data, single byte)
// - Error type Display/Debug implementations
// - Trait implementations (Copy, Eq)
// - Serialization field order semantics

#[cfg(test)]
#[allow(
    clippy::panic,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing
)]
mod tests;

// =============================================================================
// Property-Based Tests
// =============================================================================

#[cfg(test)]
#[allow(
    clippy::panic,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing
)]
mod property_tests;
