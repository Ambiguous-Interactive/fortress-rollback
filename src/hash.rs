//! Deterministic hashing utilities.
//!
//! This module provides deterministic hashing functions that produce consistent
//! results across processes, platforms, and runs. Unlike `std::collections::hash_map::DefaultHasher`,
//! which uses a random seed for security, these hashers use fixed algorithms
//! that are essential for rollback networking where all peers must agree on checksums.
//!
//! # Why Deterministic Hashing?
//!
//! In rollback networking, peers exchange state checksums to detect desynchronization.
//! If different peers use different hash seeds (as `DefaultHasher` does), they will
//! produce different checksums for identical states, causing false desync detection.
//!
//! # Usage
//!
//! ```
//! use fortress_rollback::hash::{DeterministicHasher, fnv1a_hash};
//! use std::hash::{Hash, Hasher};
//!
//! // For types that implement Hash
//! let mut hasher = DeterministicHasher::new();
//! "hello".hash(&mut hasher);
//! let hash1 = hasher.finish();
//!
//! // Convenience function for hashable types
//! let hash2 = fnv1a_hash(&"hello");
//!
//! // Both produce the same deterministic result
//! assert_eq!(hash1, hash2);
//! ```
//!
//! # Algorithm
//!
//! This module uses FNV-1a (Fowler-Noll-Vo hash function, variant 1a), which is:
//! - Fast and simple
//! - Deterministic (no random seed)
//! - Good distribution for typical inputs
//! - Widely used and well-tested
//!
//! Note: FNV-1a is NOT cryptographically secure and should not be used for
//! security-sensitive applications. For game state checksums, this is fine.
//!
//! # Cross-Platform Integers
//!
//! `std::hash::Hasher`'s default integer writers encode with `to_ne_bytes`, so
//! a scalar `usize` field is four bytes on 32-bit targets (such as browser
//! `wasm32-unknown-unknown`) and eight bytes on 64-bit targets. Slice and
//! collection length prefixes have the same problem, because `Hash for [T]`
//! calls `write_length_prefix`, which routes through `write_usize`.
//! [`DeterministicHasher`] overrides every multi-byte integer writer with a
//! fixed-width little-endian encoding (`usize`/`isize` canonicalize to 64 bits),
//! matching the codec's `with_little_endian().with_fixed_int_encoding()` wire
//! policy.
//!
//! The overrides do not cover primitive slice *elements*. Std's
//! `Hash::hash_slice` specialization for primitive integers writes the
//! elements' native memory bytes straight through [`Hasher::write`],
//! bypassing the integer writers. A `[usize]`/`[isize]` element is therefore
//! still four bytes on `wasm32` and eight natively, and multi-byte elements use
//! native byte order. For a state checksum that must match across targets, hash
//! canonical bytes instead of relying on derived `Hash` for machine-width
//! primitive collections; [`crate::checksum::compute_checksum`] serializes with
//! the fixed-width little-endian codec.

use std::hash::{Hash, Hasher};

/// FNV-1a 64-bit offset basis constant.
const FNV_OFFSET_BASIS: u64 = 0xcbf2_9ce4_8422_2325;

/// FNV-1a 64-bit prime constant.
const FNV_PRIME: u64 = 0x0100_0000_01b3;

/// A deterministic hasher using the FNV-1a algorithm.
///
/// This hasher produces consistent results across processes, platforms, and runs,
/// making it suitable for rollback networking where all peers must agree on checksums.
///
/// Scalar integers and collection length prefixes use fixed-width little-endian
/// encoding, with `usize`/`isize` canonicalized to 64 bits, so those values hash
/// identically on 32-bit WASM and 64-bit little-endian native targets. Std's
/// primitive slice `hash_slice` writes element bytes natively, so collections of
/// `usize`/`isize` (or multi-byte elements on big-endian targets) are not covered;
/// use [`compute_checksum`](crate::checksum::compute_checksum) for cross-target
/// state checksums.
///
/// # Example
///
/// ```
/// use fortress_rollback::hash::DeterministicHasher;
/// use std::hash::{Hash, Hasher};
///
/// let mut hasher = DeterministicHasher::new();
/// 42u32.hash(&mut hasher);
/// let hash = hasher.finish();
///
/// // Same value always produces the same hash
/// let mut hasher2 = DeterministicHasher::new();
/// 42u32.hash(&mut hasher2);
/// assert_eq!(hash, hasher2.finish());
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct DeterministicHasher {
    state: u64,
}

impl DeterministicHasher {
    /// Creates a new `DeterministicHasher` with the standard FNV-1a offset basis.
    #[inline]
    #[must_use]
    pub const fn new() -> Self {
        Self {
            state: FNV_OFFSET_BASIS,
        }
    }
}

impl Default for DeterministicHasher {
    fn default() -> Self {
        Self::new()
    }
}

impl Hasher for DeterministicHasher {
    #[inline]
    fn finish(&self) -> u64 {
        self.state
    }

    #[inline]
    fn write(&mut self, bytes: &[u8]) {
        // FNV-1a algorithm: for each byte, XOR then multiply
        for &byte in bytes {
            self.state ^= u64::from(byte);
            self.state = self.state.wrapping_mul(FNV_PRIME);
        }
    }

    // The `Hasher` defaults encode integers with `to_ne_bytes`, so a scalar
    // `usize` hashes 4 bytes on 32-bit targets (browser
    // `wasm32-unknown-unknown`) and 8 bytes on 64-bit native targets. Slice and
    // collection `Hash` impls length-prefix through `write_usize`, so the
    // pointer width alone makes a scalar or a length prefix hash differently in
    // a browser than natively. Pin every integer writer to fixed-width
    // little-endian bytes, matching the codec's
    // `with_little_endian().with_fixed_int_encoding()` wire policy. The
    // canonical width for `usize`/`isize` is 64 bits, mirroring bincode's
    // fixed-int encoding. Primitive slice elements are outside this override:
    // std's `Hash::hash_slice` writes their native memory bytes directly.

    #[inline]
    fn write_u16(&mut self, i: u16) {
        self.write(&i.to_le_bytes());
    }

    #[inline]
    fn write_u32(&mut self, i: u32) {
        self.write(&i.to_le_bytes());
    }

    #[inline]
    fn write_u64(&mut self, i: u64) {
        self.write(&i.to_le_bytes());
    }

    #[inline]
    fn write_u128(&mut self, i: u128) {
        self.write(&i.to_le_bytes());
    }

    #[inline]
    fn write_usize(&mut self, i: usize) {
        // Widen to the canonical 64-bit width. `try_from` keeps the conversion
        // total on a hypothetical wider target instead of silently truncating.
        self.write(&u64::try_from(i).unwrap_or(u64::MAX).to_le_bytes());
    }

    #[inline]
    fn write_i16(&mut self, i: i16) {
        self.write(&i.to_le_bytes());
    }

    #[inline]
    fn write_i32(&mut self, i: i32) {
        self.write(&i.to_le_bytes());
    }

    #[inline]
    fn write_i64(&mut self, i: i64) {
        self.write(&i.to_le_bytes());
    }

    #[inline]
    fn write_i128(&mut self, i: i128) {
        self.write(&i.to_le_bytes());
    }

    #[inline]
    fn write_isize(&mut self, i: isize) {
        // Sign-extend to the canonical 64-bit width (see `write_usize`).
        let widened = i64::try_from(i).unwrap_or(if i.is_negative() { i64::MIN } else { i64::MAX });
        self.write(&widened.to_le_bytes());
    }
}

/// Computes a deterministic FNV-1a hash of the given value.
///
/// This is a convenience function that creates a [`DeterministicHasher`],
/// hashes the value, and returns the result.
///
/// # Portability
///
/// Scalar integers (including `usize`/`isize`) and slice/collection length
/// prefixes hash identically on 32-bit WASM and 64-bit little-endian native
/// targets. Primitive slice *elements* are hashed by the standard library as
/// native memory bytes, so a collection of `usize`/`isize` elements (and
/// multi-byte elements on big-endian targets) can still differ. For state
/// checksums that must match across targets, prefer
/// [`compute_checksum`](crate::checksum::compute_checksum), which serializes
/// with the fixed-width little-endian codec.
///
/// # Example
///
/// ```
/// use fortress_rollback::hash::fnv1a_hash;
///
/// let hash = fnv1a_hash(&42u32);
///
/// // Same value always produces the same hash
/// assert_eq!(hash, fnv1a_hash(&42u32));
///
/// // Different values produce different hashes (usually)
/// assert_ne!(hash, fnv1a_hash(&43u32));
/// ```
#[inline]
pub fn fnv1a_hash<T: Hash>(value: &T) -> u64 {
    let mut hasher = DeterministicHasher::new();
    value.hash(&mut hasher);
    hasher.finish()
}

/// A [`std::hash::BuildHasher`] that creates [`DeterministicHasher`] instances.
///
/// This can be used with `HashMap` and `HashSet` if deterministic iteration order
/// is not required, but deterministic hashing is. However, for most cases in
/// rollback networking, prefer `BTreeMap` and `BTreeSet` for deterministic iteration.
///
/// # Example
///
/// ```
/// use fortress_rollback::hash::DeterministicBuildHasher;
/// use std::collections::HashMap;
///
/// // Create a HashMap with deterministic hashing
/// let map: HashMap<i32, &str, DeterministicBuildHasher> =
///     HashMap::with_hasher(DeterministicBuildHasher);
/// ```
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct DeterministicBuildHasher;

impl std::hash::BuildHasher for DeterministicBuildHasher {
    type Hasher = DeterministicHasher;

    #[inline]
    fn build_hasher(&self) -> Self::Hasher {
        DeterministicHasher::new()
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

// =============================================================================
// Property-Based Tests
// =============================================================================

#[cfg(test)]
#[allow(
    clippy::panic,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::tuple_array_conversions
)]
mod property_tests;
