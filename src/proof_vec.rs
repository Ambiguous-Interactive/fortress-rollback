//! `ProofVec`: a growable vector that is a real [`Vec`] in production but a
//! stack-allocated, fixed-capacity inline buffer under Kani.
//!
//! `kani_inline_vec.rs` states why.

/// A growable vector. In production this is exactly [`Vec<T>`]; under Kani it is
/// the fixed-capacity `InlineVec`. The two expose the same subset of the `Vec`
/// API that the rollback containers use (`push`, `get`, `get_mut`, `len`,
/// `first`, `iter`, `iter_mut`, and `clone` for `Copy` elements), so call sites
/// are identical.
///
/// Iterate with `.iter()` and index with `.get()`: `InlineVec` has no `IntoIterator` for
/// references and no `Index`, so other code compiles everywhere but under Kani.
#[cfg(not(kani))]
pub(crate) type ProofVec<T> = Vec<T>;

#[cfg(kani)]
pub(crate) type ProofVec<T> = InlineVec<T, KANI_INLINE_CAP>;

#[cfg(kani)]
mod kani_inline_vec;
#[cfg(kani)]
pub use kani_inline_vec::InlineVec;
#[cfg(kani)]
use kani_inline_vec::KANI_INLINE_CAP;
