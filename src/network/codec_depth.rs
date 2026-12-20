//! Recursion-depth-limited serde deserialization for peer-controlled values.
//!
//! # The surface this closes (B-codec)
//!
//! The bounded decode in [`codec`](crate::network::codec) caps the total *bytes* a peer-supplied
//! blob may allocate, but it does **not** cap the decode's *call-stack depth*.
//! bincode decodes a recursive type — one transitively containing `Box<Self>`,
//! `Vec<Self>`, `Option<Box<Self>>`, etc. — by recursing once per level of
//! nesting, and a deeply-nested value can be encoded in far fewer bytes than the
//! byte cap (each level costs only a tag/length byte or two). Such input stays
//! under the byte cap yet can overflow the thread stack mid-decode — an
//! **uncatchable abort**, not a recoverable `Err`. A malicious peer can craft
//! exactly this blob for a hot-join [`Config::State`](crate::Config::State)
//! snapshot ([`Config::State`](crate::Config::State) is only
//! `Serialize + DeserializeOwned`, so it may
//! be recursive).
//!
//! # What this does
//!
//! [`deserialize_depth_limited`](crate::network::codec_depth::deserialize_depth_limited)
//! wraps any [`serde::Deserializer`] so that every
//! level of container nesting (`seq`/`tuple`/`map`/`struct`/`enum`/`option`/
//! newtype) increments a depth counter, and a value nested deeper than the
//! configured `limit` is **rejected with a recoverable error** before the stack
//! can overflow. It is a transparent forwarding adapter otherwise: scalars and
//! the value itself are decoded byte-for-byte identically to an unwrapped
//! decode, so legitimate (shallow) states are unaffected. This is a *reject*,
//! not a *grow* (no `unsafe` stack manipulation, no new dependency), matching
//! the library's bounded-allocation / fail-closed discipline.
//!
//! # Allocation bounds the wrapper adds (#983)
//!
//! bincode's byte limit does not bound two allocations a hostile value can
//! drive, so the wrapper bounds them itself:
//!
//! - **Owned strings and byte buffers.** bincode decodes an owned `String` or
//!   byte buffer by allocating its declared length (zeroed) and then reading,
//!   so a length prefix past the end of the input still allocates up to the
//!   byte limit before the read fails. The wrapper instead asks for the
//!   borrowed form, which bincode checks against the bytes actually present
//!   without allocating, and copies only those bytes into the owned value the
//!   visitor asked for (`visit_string`/`visit_byte_buf`, as before). A
//!   deserializer that cannot borrow answers with an owned value, which is
//!   passed through unchanged.
//! - **Sequence and map size hints.** bincode reports a sequence's or map's
//!   length from the input as its size hint without claiming it against the
//!   limit, and serde visitors preallocate from the hint (serde's own visitors
//!   up to 1 MiB per container, a hand-written one possibly without any cap).
//!   The wrapper offers no hint for a sequence or map whose length comes from
//!   the input (#1002). Capping the hint's element count is not enough: a
//!   visitor reserves `count * size_of::<T>()` bytes, so one granted element of
//!   a large type already reserves its full size before any of it arrives.
//!   Without a hint, visitors grow as elements actually decode, with amortized
//!   linear copying, so every reservation is backed by elements that decoded
//!   (up to about twice their count while doubling). An element's in-memory
//!   size still comes from its type, whatever its encoded size.
//!   Tuple and struct field counts come from the type, not the input, and pass
//!   through unchanged. A hint is advisory, so this changes only
//!   preallocation, not how many elements a sequence decodes.
//! - **Decoded entries (#1000).** bincode yields as many sequence elements and
//!   map entries as the length prefix declares and charges only their bytes,
//!   so elements whose encoding is empty (units, unit structs, `PhantomData`,
//!   structs with only skipped fields) let an 8-byte prefix drive `2^64 - 1`
//!   element decodes. Every element and map key of an input-sized container
//!   draws from one budget for the whole decode: one entry per input byte,
//!   which every entry with a non-empty encoding owns, plus
//!   [`EMPTY_ENTRY_ALLOWANCE`](crate::network::codec_depth::EMPTY_ENTRY_ALLOWANCE).
//!   A value with at most that many empty-encoded entries always decodes; one
//!   whose entries exceed its bytes plus the allowance fails with an error
//!   that names the budget. Tuple lengths come from the type, so a
//!   hand-written `Deserialize` that passes an input-derived length to
//!   `deserialize_tuple` is not charged; like any allocation such an
//!   implementation makes itself, bounding that is its own responsibility.
//!
//! # Why inputs are guarded too
//!
//! [`Config::Input`](crate::Config::Input) is bound `Copy`, so the returned
//! value cannot itself own a recursive structure. That does not constrain a
//! hand-written `Deserialize` implementation: it can recursively decode and
//! discard a non-`Copy` helper before returning the input. The bounded state,
//! normal input, replay-input, hot-join bridge, and coordinated-drop backfill
//! decode paths therefore all use this guard.

use serde::de::{
    self, DeserializeSeed, Deserializer, EnumAccess, MapAccess, SeqAccess, VariantAccess, Visitor,
};
use std::cell::Cell;
use std::fmt;
use std::marker::PhantomData;

/// Maximum container-nesting depth permitted when decoding a peer-controlled
/// value. A value nested deeper is rejected with a recoverable error instead of
/// overflowing the stack.
///
/// 128 mirrors `serde_json`'s default recursion limit: comfortably deeper than
/// any realistic game state, yet far below the depth at which serde decoding
/// overflows a typical thread stack (the exact overflow depth is type-dependent,
/// since per-level stack cost varies by `T`, but is many times this limit), so a
/// rejected blob can never have come close to a crash.
pub(crate) const MAX_DECODE_DEPTH: usize = 128;

/// How many sequence and map entries one bounded decode may yield beyond one
/// per input byte (#1000).
///
/// Only entries whose encoding is empty can exceed one per byte, so a value
/// holding at most this many of them always decodes; one holding more fails
/// only if its entries also exceed its bytes plus this allowance. A peer's
/// claim costs at most this many extra element decodes, a fixed amount of
/// work.
pub(crate) const EMPTY_ENTRY_ALLOWANCE: usize = 4096;

/// Deserializes `T` from `deserializer`, rejecting any value whose container
/// nesting exceeds `limit`, or whose input-sized sequences and maps yield more
/// than `entry_limit` entries, with a recoverable error rather than
/// overflowing the stack or spinning. Produces the same value as a plain
/// decode for any value within both limits, along with the number of entries
/// it drew.
pub(crate) fn deserialize_depth_limited<'de, T, D>(
    deserializer: D,
    limit: usize,
    entry_limit: usize,
) -> Result<(T, usize), D::Error>
where
    T: serde::Deserialize<'de>,
    D: Deserializer<'de>,
{
    let entries = EntryBudget::new(entry_limit);
    let value = T::deserialize(DepthDeserializer {
        inner: deserializer,
        depth: 0,
        limits: Limits {
            depth: limit,
            entries: &entries,
        },
    })?;
    Ok((value, entries.drawn()))
}

/// A serde seed that applies [`deserialize_depth_limited`] while allowing the
/// outer format decoder to retain its exact consumed-byte accounting.
///
/// The codec uses this with bincode's `seed_decode_from_slice`: the seed keeps
/// the existing recursion-depth guard, while bincode reports how much of the
/// supplied slice the guarded decode consumed so embedded trailing bytes can be
/// rejected without a second decode or a re-encode comparison. The value comes
/// with the number of entries the decode drew, so a caller whose budget came
/// from a longer stream can check it against the bytes actually consumed.
pub(crate) struct DepthLimitedSeed<T> {
    limit: usize,
    entry_limit: usize,
    marker: PhantomData<fn() -> T>,
}

impl<T> DepthLimitedSeed<T> {
    /// Creates a seed that rejects nesting deeper than `limit` and more than
    /// `entry_limit` input-sized sequence and map entries ([`entry_budget_for`]).
    pub(crate) const fn new(limit: usize, entry_limit: usize) -> Self {
        Self {
            limit,
            entry_limit,
            marker: PhantomData,
        }
    }
}

impl<'de, T> DeserializeSeed<'de> for DepthLimitedSeed<T>
where
    T: serde::Deserialize<'de>,
{
    type Value = (T, usize);

    fn deserialize<D>(self, deserializer: D) -> Result<Self::Value, D::Error>
    where
        D: Deserializer<'de>,
    {
        deserialize_depth_limited(deserializer, self.limit, self.entry_limit)
    }
}

/// The recoverable error returned when nesting exceeds the limit. Built on the
/// cold path only.
fn too_deep<E: de::Error>(limit: usize) -> E {
    E::custom(format!(
        "decode recursion depth exceeded the maximum nesting limit of {limit}"
    ))
}

/// The bounds every wrapper carries through one decode: the nesting limit
/// and the decode-wide entry budget.
#[derive(Clone, Copy)]
struct Limits<'b> {
    depth: usize,
    entries: &'b EntryBudget,
}

/// The sequence and map entries one decode may still yield (#1000).
///
/// bincode charges an element's bytes, not the element, against its `Limit`,
/// and a sequence yields as many elements as its length prefix declares. An
/// element whose encoding is empty (a unit, a unit struct, `PhantomData`, a
/// struct whose fields are all skipped) costs no input, so without this budget
/// an 8-byte prefix drives up to `2^64 - 1` element decodes. Every element of a
/// sequence and every key of a map whose length comes from the input draws one
/// entry, shared across the whole decode however deeply the containers nest.
///
/// Each entry whose encoding is not empty owns at least one input byte that no
/// other entry owns (its own tag, length prefix, or scalar bytes), so a value
/// of `n` input bytes yields at most `n` such entries. The budget is that plus
/// [`EMPTY_ENTRY_ALLOWANCE`], which is how many empty-encoded entries a valid
/// value may carry ([`entry_budget_for`]).
struct EntryBudget {
    remaining: Cell<usize>,
    limit: usize,
}

impl EntryBudget {
    const fn new(limit: usize) -> Self {
        Self {
            remaining: Cell::new(limit),
            limit,
        }
    }

    /// How many entries the decode has drawn so far.
    fn drawn(&self) -> usize {
        self.limit.saturating_sub(self.remaining.get())
    }

    /// Draws one entry, or fails once the budget is spent.
    #[inline]
    fn draw<E: de::Error>(&self) -> Result<(), E> {
        match self.remaining.get().checked_sub(1) {
            Some(remaining) => {
                self.remaining.set(remaining);
                Ok(())
            },
            None => Err(entry_budget_spent(self.limit)),
        }
    }
}

/// The recoverable error returned when a decode yields more sequence and map
/// entries than its budget. Built on the cold path only.
#[cold]
fn entry_budget_spent<E: de::Error>(limit: usize) -> E {
    E::custom(format!(
        "decode exceeded its entry budget of {limit} sequence and map entries (one per \
         input byte plus {EMPTY_ENTRY_ALLOWANCE} empty-encoded entries)"
    ))
}

/// The entry budget for a decode of at most `input_len` bytes: one entry per
/// byte plus [`EMPTY_ENTRY_ALLOWANCE`].
pub(crate) const fn entry_budget_for(input_len: usize) -> usize {
    input_len.saturating_add(EMPTY_ENTRY_ALLOWANCE)
}

/// Answers a container's `size_hint` call given the inner `live` hint.
///
/// A container sized by the type (a tuple or struct) passes `live` through. One
/// sized by the input offers no hint (#1002): bincode's hint is the length the
/// peer declared, and a budget of element counts still lets a visitor reserve
/// `count * size_of::<T>()` bytes before a single element arrives. Without a
/// hint, visitors grow as elements actually decode, so every reservation is
/// backed by bytes that were present.
fn container_size_hint(live: Option<usize>, sized_by_input: bool) -> Option<usize> {
    if sized_by_input {
        None
    } else {
        live
    }
}

// ---------------------------------------------------------------------------
// Deserializer wrapper
// ---------------------------------------------------------------------------

/// Wraps a deserializer at nesting level `depth`. Scalars forward unchanged;
/// each composite forwards through a [`DepthVisitor`] that performs the depth
/// check and re-wraps children at `depth + 1`.
struct DepthDeserializer<'b, D> {
    inner: D,
    depth: usize,
    limits: Limits<'b>,
}

/// Forwards a scalar `deserialize_*` directly: scalar visits never recurse, so
/// the original visitor is passed through unchanged.
macro_rules! forward_scalar_deserialize {
    ($($m:ident),* $(,)?) => {$(
        #[inline]
        fn $m<V>(self, visitor: V) -> Result<V::Value, Self::Error>
        where V: Visitor<'de> {
            self.inner.$m(visitor)
        }
    )*};
}

/// Forwards a composite `deserialize_*` (simple `(self, visitor)` signature)
/// through a depth-tracking [`DepthVisitor`].
macro_rules! forward_composite_deserialize {
    ($($m:ident),* $(,)?) => {$(
        #[inline]
        fn $m<V>(self, visitor: V) -> Result<V::Value, Self::Error>
        where V: Visitor<'de> {
            self.inner.$m(DepthVisitor { inner: visitor, depth: self.depth, limits: self.limits, sized_by_input: true })
        }
    )*};
}

impl<'de, D> Deserializer<'de> for DepthDeserializer<'_, D>
where
    D: Deserializer<'de>,
{
    type Error = D::Error;

    forward_scalar_deserialize!(
        deserialize_bool,
        deserialize_i8,
        deserialize_i16,
        deserialize_i32,
        deserialize_i64,
        deserialize_i128,
        deserialize_u8,
        deserialize_u16,
        deserialize_u32,
        deserialize_u64,
        deserialize_u128,
        deserialize_f32,
        deserialize_f64,
        deserialize_char,
        deserialize_str,
        deserialize_bytes,
        deserialize_unit,
        deserialize_identifier,
    );

    // `option`, `seq` and `map` use the simple `(self, visitor)` signature and
    // dispatch to recursive visits (`visit_some`/`visit_seq`/`visit_map`), so
    // they wrap the visitor. `any`/`ignored_any` are wrapped defensively: for a
    // non-self-describing format bincode errors on them, but if a future format
    // supported them they could recurse.
    forward_composite_deserialize!(
        deserialize_option,
        deserialize_seq,
        deserialize_map,
        deserialize_any,
        deserialize_ignored_any,
    );

    #[inline]
    fn deserialize_string<V>(self, visitor: V) -> Result<V::Value, Self::Error>
    where
        V: Visitor<'de>,
    {
        // The borrowed form checks the declared length against the input
        // before anything is allocated; `OwnedString` copies only bytes that
        // are present (#983).
        self.inner.deserialize_str(OwnedString(visitor))
    }

    #[inline]
    fn deserialize_byte_buf<V>(self, visitor: V) -> Result<V::Value, Self::Error>
    where
        V: Visitor<'de>,
    {
        // As `deserialize_string`, for byte buffers.
        self.inner.deserialize_bytes(OwnedBytes(visitor))
    }

    #[inline]
    fn deserialize_unit_struct<V>(
        self,
        name: &'static str,
        visitor: V,
    ) -> Result<V::Value, Self::Error>
    where
        V: Visitor<'de>,
    {
        // A unit struct carries no nested value (`visit_unit`); forward the
        // original visitor.
        self.inner.deserialize_unit_struct(name, visitor)
    }

    #[inline]
    fn deserialize_newtype_struct<V>(
        self,
        name: &'static str,
        visitor: V,
    ) -> Result<V::Value, Self::Error>
    where
        V: Visitor<'de>,
    {
        self.inner.deserialize_newtype_struct(
            name,
            DepthVisitor {
                inner: visitor,
                depth: self.depth,
                limits: self.limits,
                sized_by_input: false,
            },
        )
    }

    #[inline]
    fn deserialize_tuple<V>(self, len: usize, visitor: V) -> Result<V::Value, Self::Error>
    where
        V: Visitor<'de>,
    {
        self.inner.deserialize_tuple(
            len,
            DepthVisitor {
                inner: visitor,
                depth: self.depth,
                limits: self.limits,
                sized_by_input: false,
            },
        )
    }

    #[inline]
    fn deserialize_tuple_struct<V>(
        self,
        name: &'static str,
        len: usize,
        visitor: V,
    ) -> Result<V::Value, Self::Error>
    where
        V: Visitor<'de>,
    {
        self.inner.deserialize_tuple_struct(
            name,
            len,
            DepthVisitor {
                inner: visitor,
                depth: self.depth,
                limits: self.limits,
                sized_by_input: false,
            },
        )
    }

    #[inline]
    fn deserialize_struct<V>(
        self,
        name: &'static str,
        fields: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, Self::Error>
    where
        V: Visitor<'de>,
    {
        self.inner.deserialize_struct(
            name,
            fields,
            DepthVisitor {
                inner: visitor,
                depth: self.depth,
                limits: self.limits,
                sized_by_input: false,
            },
        )
    }

    #[inline]
    fn deserialize_enum<V>(
        self,
        name: &'static str,
        variants: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, Self::Error>
    where
        V: Visitor<'de>,
    {
        self.inner.deserialize_enum(
            name,
            variants,
            DepthVisitor {
                inner: visitor,
                depth: self.depth,
                limits: self.limits,
                sized_by_input: false,
            },
        )
    }

    #[inline]
    fn is_human_readable(&self) -> bool {
        self.inner.is_human_readable()
    }
}

// ---------------------------------------------------------------------------
// Owned string and byte-buffer visitors
// ---------------------------------------------------------------------------

/// Answers a borrowed string with the owned `visit_string` the wrapped visitor
/// asked for through `deserialize_string`.
struct OwnedString<V>(V);

impl<'de, V> Visitor<'de> for OwnedString<V>
where
    V: Visitor<'de>,
{
    type Value = V::Value;

    #[inline]
    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.expecting(formatter)
    }

    #[inline]
    fn visit_str<E>(self, v: &str) -> Result<Self::Value, E>
    where
        E: de::Error,
    {
        // alloc-bound: `v` is already-present input, so the copy is at most
        // the input's length.
        self.0.visit_string(v.to_owned())
    }

    #[inline]
    fn visit_string<E>(self, v: String) -> Result<Self::Value, E>
    where
        E: de::Error,
    {
        self.0.visit_string(v)
    }
}

/// Answers a borrowed byte slice with the owned `visit_byte_buf` the wrapped
/// visitor asked for through `deserialize_byte_buf`.
struct OwnedBytes<V>(V);

impl<'de, V> Visitor<'de> for OwnedBytes<V>
where
    V: Visitor<'de>,
{
    type Value = V::Value;

    #[inline]
    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.expecting(formatter)
    }

    #[inline]
    fn visit_bytes<E>(self, v: &[u8]) -> Result<Self::Value, E>
    where
        E: de::Error,
    {
        // alloc-bound: `v` is already-present input, so the copy is at most
        // the input's length.
        self.0.visit_byte_buf(v.to_vec())
    }

    #[inline]
    fn visit_byte_buf<E>(self, v: Vec<u8>) -> Result<Self::Value, E>
    where
        E: de::Error,
    {
        self.0.visit_byte_buf(v)
    }
}

// ---------------------------------------------------------------------------
// Visitor wrapper — performs the depth check and re-wraps children
// ---------------------------------------------------------------------------

/// Wraps a visitor for a value at nesting level `depth`. Scalar visits forward
/// unchanged; recursive visits (`some`/`newtype`/`seq`/`map`/`enum`) reject when
/// `depth >= limit` and otherwise re-wrap the child deserializer/accessor at
/// `depth + 1`.
struct DepthVisitor<'b, V> {
    inner: V,
    depth: usize,
    limits: Limits<'b>,
    /// Whether a sequence or map this visits takes its length from the input
    /// (`deserialize_seq`/`deserialize_map`) rather than from the type, so it
    /// offers no size hint.
    sized_by_input: bool,
}

/// Forwards a scalar `visit_*` (`(self, v: $t)` signature) to the inner visitor.
macro_rules! forward_scalar_visit {
    ($($m:ident($t:ty)),* $(,)?) => {$(
        #[inline]
        fn $m<E>(self, v: $t) -> Result<Self::Value, E>
        where E: de::Error {
            self.inner.$m(v)
        }
    )*};
}

impl<'de, V> Visitor<'de> for DepthVisitor<'_, V>
where
    V: Visitor<'de>,
{
    type Value = V::Value;

    #[inline]
    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.inner.expecting(formatter)
    }

    forward_scalar_visit!(
        visit_bool(bool),
        visit_i8(i8),
        visit_i16(i16),
        visit_i32(i32),
        visit_i64(i64),
        visit_i128(i128),
        visit_u8(u8),
        visit_u16(u16),
        visit_u32(u32),
        visit_u64(u64),
        visit_u128(u128),
        visit_f32(f32),
        visit_f64(f64),
        visit_char(char),
        visit_str(&str),
        visit_string(String),
        visit_bytes(&[u8]),
        visit_byte_buf(Vec<u8>),
    );

    #[inline]
    fn visit_borrowed_str<E>(self, v: &'de str) -> Result<Self::Value, E>
    where
        E: de::Error,
    {
        self.inner.visit_borrowed_str(v)
    }

    #[inline]
    fn visit_borrowed_bytes<E>(self, v: &'de [u8]) -> Result<Self::Value, E>
    where
        E: de::Error,
    {
        self.inner.visit_borrowed_bytes(v)
    }

    #[inline]
    fn visit_none<E>(self) -> Result<Self::Value, E>
    where
        E: de::Error,
    {
        self.inner.visit_none()
    }

    #[inline]
    fn visit_unit<E>(self) -> Result<Self::Value, E>
    where
        E: de::Error,
    {
        self.inner.visit_unit()
    }

    #[inline]
    fn visit_some<D>(self, deserializer: D) -> Result<Self::Value, D::Error>
    where
        D: Deserializer<'de>,
    {
        if self.depth >= self.limits.depth {
            return Err(too_deep(self.limits.depth));
        }
        self.inner.visit_some(DepthDeserializer {
            inner: deserializer,
            depth: self.depth + 1,
            limits: self.limits,
        })
    }

    #[inline]
    fn visit_newtype_struct<D>(self, deserializer: D) -> Result<Self::Value, D::Error>
    where
        D: Deserializer<'de>,
    {
        if self.depth >= self.limits.depth {
            return Err(too_deep(self.limits.depth));
        }
        self.inner.visit_newtype_struct(DepthDeserializer {
            inner: deserializer,
            depth: self.depth + 1,
            limits: self.limits,
        })
    }

    #[inline]
    fn visit_seq<A>(self, seq: A) -> Result<Self::Value, A::Error>
    where
        A: SeqAccess<'de>,
    {
        if self.depth >= self.limits.depth {
            return Err(too_deep(self.limits.depth));
        }
        self.inner.visit_seq(DepthSeqAccess {
            inner: seq,
            depth: self.depth + 1,
            limits: self.limits,
            sized_by_input: self.sized_by_input,
        })
    }

    #[inline]
    fn visit_map<A>(self, map: A) -> Result<Self::Value, A::Error>
    where
        A: MapAccess<'de>,
    {
        if self.depth >= self.limits.depth {
            return Err(too_deep(self.limits.depth));
        }
        self.inner.visit_map(DepthMapAccess {
            inner: map,
            depth: self.depth + 1,
            limits: self.limits,
            sized_by_input: self.sized_by_input,
        })
    }

    #[inline]
    fn visit_enum<A>(self, data: A) -> Result<Self::Value, A::Error>
    where
        A: EnumAccess<'de>,
    {
        if self.depth >= self.limits.depth {
            return Err(too_deep(self.limits.depth));
        }
        self.inner.visit_enum(DepthEnumAccess {
            inner: data,
            depth: self.depth + 1,
            limits: self.limits,
        })
    }
}

// ---------------------------------------------------------------------------
// Access wrappers — propagate `depth + 1` to every child deserialize
// ---------------------------------------------------------------------------

/// Wraps a `SeqAccess`; every element deserializes at the child `depth`.
struct DepthSeqAccess<'b, A> {
    inner: A,
    depth: usize,
    limits: Limits<'b>,
    /// See [`DepthVisitor::sized_by_input`]; when false the inner hint passes
    /// through.
    sized_by_input: bool,
}

impl<'de, A> SeqAccess<'de> for DepthSeqAccess<'_, A>
where
    A: SeqAccess<'de>,
{
    type Error = A::Error;

    #[inline]
    fn next_element_seed<T>(&mut self, seed: T) -> Result<Option<T::Value>, Self::Error>
    where
        T: DeserializeSeed<'de>,
    {
        let element = self.inner.next_element_seed(DepthSeed {
            inner: seed,
            depth: self.depth,
            limits: self.limits,
        })?;
        // #1000: an input-sized sequence yields as many elements as its
        // prefix declares, whatever they cost; charge each one. A type-sized
        // tuple's element count is already bounded by its type.
        if self.sized_by_input && element.is_some() {
            self.limits.entries.draw()?;
        }
        Ok(element)
    }

    #[inline]
    fn size_hint(&self) -> Option<usize> {
        container_size_hint(self.inner.size_hint(), self.sized_by_input)
    }
}

/// Wraps a `MapAccess`; every key and value deserializes at the child `depth`.
struct DepthMapAccess<'b, A> {
    inner: A,
    depth: usize,
    limits: Limits<'b>,
    /// See [`DepthVisitor::sized_by_input`].
    sized_by_input: bool,
}

impl<'de, A> MapAccess<'de> for DepthMapAccess<'_, A>
where
    A: MapAccess<'de>,
{
    type Error = A::Error;

    #[inline]
    fn next_key_seed<K>(&mut self, seed: K) -> Result<Option<K::Value>, Self::Error>
    where
        K: DeserializeSeed<'de>,
    {
        let key = self.inner.next_key_seed(DepthSeed {
            inner: seed,
            depth: self.depth,
            limits: self.limits,
        })?;
        // #1000: one draw per entry, taken with its key (see the sequence
        // case above).
        if self.sized_by_input && key.is_some() {
            self.limits.entries.draw()?;
        }
        Ok(key)
    }

    #[inline]
    fn next_value_seed<Va>(&mut self, seed: Va) -> Result<Va::Value, Self::Error>
    where
        Va: DeserializeSeed<'de>,
    {
        self.inner.next_value_seed(DepthSeed {
            inner: seed,
            depth: self.depth,
            limits: self.limits,
        })
    }

    #[inline]
    fn size_hint(&self) -> Option<usize> {
        container_size_hint(self.inner.size_hint(), self.sized_by_input)
    }
}

/// Wraps an `EnumAccess`. The variant *selector* is an identifier (a scalar that
/// cannot recurse) and is deserialized directly; only the variant *payload*
/// (via [`DepthVariantAccess`]) is depth-tracked.
struct DepthEnumAccess<'b, A> {
    inner: A,
    depth: usize,
    limits: Limits<'b>,
}

impl<'de, 'b, A> EnumAccess<'de> for DepthEnumAccess<'b, A>
where
    A: EnumAccess<'de>,
{
    type Error = A::Error;
    type Variant = DepthVariantAccess<'b, A::Variant>;

    #[inline]
    fn variant_seed<V>(self, seed: V) -> Result<(V::Value, Self::Variant), Self::Error>
    where
        V: DeserializeSeed<'de>,
    {
        let (value, variant) = self.inner.variant_seed(seed)?;
        Ok((
            value,
            DepthVariantAccess {
                inner: variant,
                depth: self.depth,
                limits: self.limits,
            },
        ))
    }
}

/// Wraps a `VariantAccess`; the variant payload deserializes at the child
/// `depth`.
struct DepthVariantAccess<'b, A> {
    inner: A,
    depth: usize,
    limits: Limits<'b>,
}

impl<'de, A> VariantAccess<'de> for DepthVariantAccess<'_, A>
where
    A: VariantAccess<'de>,
{
    type Error = A::Error;

    #[inline]
    fn unit_variant(self) -> Result<(), Self::Error> {
        self.inner.unit_variant()
    }

    #[inline]
    fn newtype_variant_seed<T>(self, seed: T) -> Result<T::Value, Self::Error>
    where
        T: DeserializeSeed<'de>,
    {
        self.inner.newtype_variant_seed(DepthSeed {
            inner: seed,
            depth: self.depth,
            limits: self.limits,
        })
    }

    #[inline]
    fn tuple_variant<V>(self, len: usize, visitor: V) -> Result<V::Value, Self::Error>
    where
        V: Visitor<'de>,
    {
        self.inner.tuple_variant(
            len,
            DepthVisitor {
                inner: visitor,
                depth: self.depth,
                limits: self.limits,
                sized_by_input: false,
            },
        )
    }

    #[inline]
    fn struct_variant<V>(
        self,
        fields: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, Self::Error>
    where
        V: Visitor<'de>,
    {
        self.inner.struct_variant(
            fields,
            DepthVisitor {
                inner: visitor,
                depth: self.depth,
                limits: self.limits,
                sized_by_input: false,
            },
        )
    }
}

// ---------------------------------------------------------------------------
// Seed wrapper — re-enters the depth-limited deserializer for each child
// ---------------------------------------------------------------------------

/// Wraps a `DeserializeSeed` so the child value is deserialized through a
/// [`DepthDeserializer`] at `depth`.
struct DepthSeed<'b, S> {
    inner: S,
    depth: usize,
    limits: Limits<'b>,
}

impl<'de, S> DeserializeSeed<'de> for DepthSeed<'_, S>
where
    S: DeserializeSeed<'de>,
{
    type Value = S::Value;

    #[inline]
    fn deserialize<D>(self, deserializer: D) -> Result<Self::Value, D::Error>
    where
        D: Deserializer<'de>,
    {
        self.inner.deserialize(DepthDeserializer {
            inner: deserializer,
            depth: self.depth,
            limits: self.limits,
        })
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
