use super::*;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

fn bincode_config() -> impl bincode::config::Config {
    bincode::config::standard()
        .with_little_endian()
        .with_fixed_int_encoding()
}

fn encode<T: Serialize>(value: &T) -> Vec<u8> {
    bincode::serde::encode_to_vec(value, bincode_config()).expect("encode")
}

/// Decode through the depth-limited wrapper at `limit`.
fn decode_depth_limited<T: DeserializeOwned>(
    bytes: &[u8],
    limit: usize,
) -> Result<T, bincode::error::DecodeError> {
    let mut decoder = bincode::serde::BorrowedSerdeDecoder::from_slice(bytes, bincode_config(), ());
    deserialize_depth_limited::<T, _>(
        decoder.as_deserializer(),
        limit,
        entry_budget_for(bytes.len()),
    )
    .map(|(value, _drawn)| value)
}

/// Decode WITHOUT the wrapper — the control for non-vacuity (proves a
/// rejection comes from the depth guard, not malformed bytes).
fn decode_plain<T: DeserializeOwned>(bytes: &[u8]) -> Result<T, bincode::error::DecodeError> {
    bincode::serde::decode_from_slice(bytes, bincode_config()).map(|(v, _)| v)
}

// A type exercising every serde container kind so a missing forward or
// accessor bug in the wrapper would corrupt the round-trip.
#[derive(Serialize, Deserialize, PartialEq, Debug, Clone)]
struct Inner {
    x: u32,
    next: Option<Box<Self>>, // recursive + option + newtype
}

#[derive(Serialize, Deserialize, PartialEq, Debug, Clone)]
enum Choice {
    Unit,
    Newtype(i64),
    Tuple(u8, bool),
    Struct { values: Vec<u8> },
}

#[derive(Serialize, Deserialize, PartialEq, Debug, Clone)]
struct Rich {
    flag: bool,
    nums: Vec<i64>,
    name: String,
    maybe: Option<u32>,
    pair: (u8, i16),
    map: BTreeMap<String, u64>,
    raw: Vec<u8>,
    nested: Vec<Inner>,
    choices: Vec<Choice>,
    unit: (),
}

fn sample_rich() -> Rich {
    let mut map = BTreeMap::new();
    map.insert("a".to_owned(), 1u64);
    map.insert("bb".to_owned(), 22u64);
    Rich {
        flag: true,
        nums: vec![-1, 0, 7, i64::MAX, i64::MIN],
        name: "fortress".to_owned(),
        maybe: Some(99),
        pair: (3, -300),
        map,
        raw: vec![0, 1, 2, 250, 255],
        nested: vec![
            Inner { x: 1, next: None },
            Inner {
                x: 2,
                next: Some(Box::new(Inner { x: 3, next: None })),
            },
        ],
        choices: vec![
            Choice::Unit,
            Choice::Newtype(-5),
            Choice::Tuple(9, true),
            Choice::Struct {
                values: vec![4, 5, 6],
            },
        ],
        unit: (),
    }
}

/// The wrapper is transparent: any value within the depth limit decodes
/// byte-for-byte identically to a plain decode (catches a missing `visit_*`
/// forward or a broken access wrapper).
#[test]
fn depth_limited_decode_is_transparent_for_diverse_types() {
    let value = sample_rich();
    let bytes = encode(&value);

    let via_wrapper: Rich =
        decode_depth_limited(&bytes, MAX_DECODE_DEPTH).expect("decode within limit");
    assert_eq!(
        via_wrapper, value,
        "wrapper must not alter the decoded value"
    );

    // And identical to a plain (unwrapped) decode.
    let via_plain: Rich = decode_plain(&bytes).expect("plain decode");
    assert_eq!(
        via_wrapper, via_plain,
        "wrapper must match an unwrapped decode"
    );
}

/// Scalars and an empty/shallow value are unaffected.
#[test]
fn depth_limited_decode_handles_scalars_and_empty_containers() {
    for limit in [1usize, 2, MAX_DECODE_DEPTH] {
        let n = encode(&123_456_789u64);
        assert_eq!(decode_depth_limited::<u64>(&n, limit).unwrap(), 123_456_789);

        let empty: Vec<u32> = Vec::new();
        let e = encode(&empty);
        assert_eq!(decode_depth_limited::<Vec<u32>>(&e, limit).unwrap(), empty);
    }
}

// A linearly-recursive type so we can dial nesting depth precisely.
#[derive(Serialize, Deserialize, PartialEq, Debug, Clone)]
enum Nest {
    Leaf(u32),
    Node(Box<Self>),
}

fn build_nest(nodes: usize) -> Nest {
    let mut n = Nest::Leaf(7);
    for _ in 0..nodes {
        n = Nest::Node(Box::new(n));
    }
    n
}

/// The guard rejects nesting at/above the limit with a recoverable error and
/// accepts nesting below it — and is NON-VACUOUS: the rejected blob decodes
/// fine WITHOUT the guard, so the `Err` is the guard, not malformed bytes.
#[test]
fn depth_limited_decode_rejects_beyond_limit_accepts_below() {
    let limit = 5usize;

    // `build_nest(d)` reaches serde nesting depth `d`; the guard fires when
    // depth reaches `limit`, so `d < limit` is accepted and `d >= limit` is
    // rejected.
    let shallow = encode(&build_nest(limit - 1));
    assert_eq!(
        decode_depth_limited::<Nest>(&shallow, limit).unwrap(),
        build_nest(limit - 1),
        "nesting just below the limit must decode"
    );

    let deep = encode(&build_nest(limit));
    let err = decode_depth_limited::<Nest>(&deep, limit);
    assert!(
        err.is_err(),
        "nesting at the limit must be rejected with an error, not accepted"
    );

    // Non-vacuity: the same bytes decode fine without the guard.
    assert_eq!(
        decode_plain::<Nest>(&deep).unwrap(),
        build_nest(limit),
        "control: the rejected blob is well-formed (rejection is the guard)"
    );

    // A much deeper blob is also rejected (not an abort) — the whole point.
    let very_deep = encode(&build_nest(limit + 500));
    assert!(
        decode_depth_limited::<Nest>(&very_deep, limit).is_err(),
        "far-too-deep nesting must be a recoverable Err, never a stack-overflow abort"
    );
}

// Recursion through a MAP (value type is `Self`) — exercises the
// `DepthMapAccess` path, distinct from the seq/enum path `Nest` uses.
#[derive(Serialize, Deserialize, PartialEq, Debug, Clone, Default)]
struct MapNest(BTreeMap<u8, Self>);

fn build_map_nest(depth: usize) -> MapNest {
    let mut n = MapNest::default();
    for _ in 0..depth {
        let mut m = BTreeMap::new();
        m.insert(0u8, n);
        n = MapNest(m);
    }
    n
}

// Recursion through a STRUCT-VARIANT payload — exercises
// `DepthVariantAccess::struct_variant`, distinct again.
#[derive(Serialize, Deserialize, PartialEq, Debug, Clone)]
enum StructVariantNest {
    Leaf,
    Node { child: Box<Self> },
}

fn build_struct_variant_nest(depth: usize) -> StructVariantNest {
    let mut n = StructVariantNest::Leaf;
    for _ in 0..depth {
        n = StructVariantNest::Node { child: Box::new(n) };
    }
    n
}

/// The guard also bounds recursion that flows through the MAP and
/// STRUCT-VARIANT accessors (not just the seq/enum path the other tests use),
/// each proven non-vacuous by a successful unguarded control decode. This
/// locks in `DepthMapAccess` and `DepthVariantAccess::struct_variant` against
/// a future refactor that forgot to re-wrap one of those child paths.
#[test]
fn depth_limit_covers_map_and_struct_variant_recursion() {
    let limit = 5usize;

    let deep_map = encode(&build_map_nest(limit + 10));
    assert!(
        decode_depth_limited::<MapNest>(&deep_map, limit).is_err(),
        "map-value recursion past the limit must be rejected (DepthMapAccess)"
    );
    assert!(
        decode_plain::<MapNest>(&deep_map).is_ok(),
        "control: the deep map blob is well-formed (rejection is the guard)"
    );

    let deep_sv = encode(&build_struct_variant_nest(limit + 10));
    assert!(
        decode_depth_limited::<StructVariantNest>(&deep_sv, limit).is_err(),
        "struct-variant payload recursion past the limit must be rejected (DepthVariantAccess)"
    );
    assert!(
        decode_plain::<StructVariantNest>(&deep_sv).is_ok(),
        "control: the deep struct-variant blob is well-formed (rejection is the guard)"
    );

    // And a shallow value of each still round-trips unchanged under the
    // production limit. (Each logical level of these types costs ~2 serde
    // nesting levels — the newtype-struct/enum wrapper plus the map/struct —
    // so the guard is conservatively stricter than the logical depth; use
    // the generous production limit here to show shallow values are fine.)
    let shallow_map = encode(&build_map_nest(2));
    assert_eq!(
        decode_depth_limited::<MapNest>(&shallow_map, MAX_DECODE_DEPTH).unwrap(),
        build_map_nest(2),
    );
    let shallow_sv = encode(&build_struct_variant_nest(2));
    assert_eq!(
        decode_depth_limited::<StructVariantNest>(&shallow_sv, MAX_DECODE_DEPTH).unwrap(),
        build_struct_variant_nest(2),
    );
}

// #1008: one serde path per nesting level, so each `depth + 1` is pinned on
// its own. Most chains above cross two paths per level and nest well past
// the limit, so one path that stopped counting went unnoticed (`Nest` is
// the exception: it already pins the enum path's exact boundary).
#[derive(Serialize, Deserialize, PartialEq, Debug, Clone)]
#[serde(transparent)]
struct OptionChain(Option<Box<Self>>);

#[derive(Serialize, Deserialize, PartialEq, Debug, Clone)]
#[serde(transparent)]
struct SeqChain(Vec<Self>);

#[derive(Serialize, Deserialize, PartialEq, Debug, Clone)]
#[serde(transparent)]
struct MapChain(BTreeMap<u8, Self>);

/// A named newtype around an option: each level costs the newtype and
/// the option, so it pins the newtype increment against `OptionChain`.
#[derive(Serialize, Deserialize, PartialEq, Debug, Clone)]
struct NewtypeChain(Option<Box<Self>>);

fn option_chain(levels: usize) -> OptionChain {
    (0..levels).fold(OptionChain(None), |inner, _| {
        OptionChain(Some(Box::new(inner)))
    })
}

fn seq_chain(levels: usize) -> SeqChain {
    (0..levels).fold(SeqChain(Vec::new()), |inner, _| SeqChain(vec![inner]))
}

fn map_chain(levels: usize) -> MapChain {
    (0..levels).fold(MapChain(BTreeMap::new()), |inner, _| {
        MapChain(BTreeMap::from([(0, inner)]))
    })
}

fn newtype_chain(levels: usize) -> NewtypeChain {
    (0..levels).fold(NewtypeChain(None), |inner, _| {
        NewtypeChain(Some(Box::new(inner)))
    })
}

/// Asserts that `build(accepted)` decodes under `limit` and
/// `build(accepted + 1)` is rejected by the guard, not by malformed bytes.
#[track_caller]
fn assert_depth_boundary<T>(build: fn(usize) -> T, limit: usize, accepted: usize)
where
    T: Serialize + DeserializeOwned + PartialEq + fmt::Debug,
{
    let at_limit = encode(&build(accepted));
    assert_eq!(
        decode_depth_limited::<T>(&at_limit, limit).expect("the deepest accepted value"),
        build(accepted)
    );
    let past_limit = encode(&build(accepted + 1));
    assert!(
        decode_depth_limited::<T>(&past_limit, limit).is_err(),
        "one level past the boundary must be rejected"
    );
    assert_eq!(
        decode_plain::<T>(&past_limit).expect("control: the rejected blob is well formed"),
        build(accepted + 1)
    );
}

/// #1008: each of `visit_some`, `visit_seq`, `visit_map` and
/// `visit_newtype_struct` charges exactly one level.
#[test]
fn each_nesting_path_charges_one_level() {
    let limit = 6;
    // The innermost `None` is not a visit that is charged, so `limit`
    // option wrappers pass; the innermost empty sequence or map is visited
    // and charged, so `limit - 1` of those pass.
    assert_depth_boundary(option_chain, limit, limit);
    assert_depth_boundary(seq_chain, limit, limit - 1);
    assert_depth_boundary(map_chain, limit, limit - 1);
    // Each newtype level charges the newtype and the option, and the
    // innermost newtype is visited too, so `(limit - 1) / 2` levels pass.
    assert_depth_boundary(newtype_chain, limit, (limit - 1) / 2);
}

/// End-to-end through the production entry point `codec::decode_bounded`
/// (which uses [`MAX_DECODE_DEPTH`]): a deeply-recursive `Config::State`-shaped
/// blob is rejected with a recoverable error instead of aborting, while a
/// realistically-nested one decodes.
#[test]
#[cfg(feature = "hot-join")]
fn decode_bounded_rejects_deeply_nested_state() {
    use crate::network::codec;

    let ok = encode(&build_nest(MAX_DECODE_DEPTH - 1));
    assert_eq!(
        codec::decode_bounded::<Nest>(&ok).expect("within MAX_DECODE_DEPTH"),
        build_nest(MAX_DECODE_DEPTH - 1),
    );

    let too_deep = encode(&build_nest(MAX_DECODE_DEPTH + 50));
    assert!(
        codec::decode_bounded::<Nest>(&too_deep).is_err(),
        "decode_bounded must reject a state nested past MAX_DECODE_DEPTH"
    );
    // Non-vacuity: well-formed bytes (a plain decode succeeds).
    assert_eq!(
        decode_plain::<Nest>(&too_deep).unwrap(),
        build_nest(MAX_DECODE_DEPTH + 50),
    );
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
struct DiscardingRecursiveInput;

impl<'de> Deserialize<'de> for DiscardingRecursiveInput {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let _discarded = Nest::deserialize(deserializer)?;
        Ok(Self)
    }
}

/// Records the size hint its sequence visitor receives, then stops
/// without reading any element.
#[derive(Debug, PartialEq)]
struct HintProbe(Option<usize>);

impl<'de> Deserialize<'de> for HintProbe {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct ProbeVisitor;
        impl<'de> Visitor<'de> for ProbeVisitor {
            type Value = HintProbe;
            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("a sequence")
            }
            fn visit_seq<A>(self, seq: A) -> Result<HintProbe, A::Error>
            where
                A: SeqAccess<'de>,
            {
                Ok(HintProbe(seq.size_hint()))
            }
        }
        deserializer.deserialize_seq(ProbeVisitor)
    }
}

/// #1002: a sequence whose length comes from the input offers no size
/// hint, so no visitor can preallocate from a declared count, whether the
/// container stands alone or nests. (#983 capped the hint's element count
/// by the input length, which still let `count * size_of::<T>()` bytes be
/// reserved before an element arrived.) The count fits a 32-bit `usize`,
/// so the hint is asked for on every target (#1008).
#[test]
fn input_sized_sequences_offer_no_size_hint() {
    use crate::network::codec;

    let declared = u64::from(u32::MAX).to_le_bytes();
    let (probe, consumed) = codec::decode_bounded_prefix_with_consumed::<HintProbe>(&declared)
        .expect("the probe reads only the length");
    assert_eq!(consumed, 8);
    assert_eq!(probe, HintProbe(None));

    let mut blob = 2_u64.to_le_bytes().to_vec();
    blob.extend_from_slice(&u64::from(u32::MAX).to_le_bytes());
    blob.extend_from_slice(&u64::from(u32::MAX).to_le_bytes());
    let (probes, consumed) = codec::decode_bounded_prefix_with_consumed::<Vec<HintProbe>>(&blob)
        .expect("each probe reads only its length");
    assert_eq!(consumed, blob.len());
    assert_eq!(probes, vec![HintProbe(None), HintProbe(None)]);
}

/// Records the size hint before reading each `u8` element, as a visitor
/// that asks repeatedly would see it.
#[derive(Debug, PartialEq)]
struct HintTrace(Vec<Option<usize>>, Vec<u8>);

impl<'de> Deserialize<'de> for HintTrace {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct TraceVisitor;
        impl<'de> Visitor<'de> for TraceVisitor {
            type Value = HintTrace;
            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("a sequence of bytes")
            }
            fn visit_seq<A>(self, mut seq: A) -> Result<HintTrace, A::Error>
            where
                A: SeqAccess<'de>,
            {
                let mut hints = Vec::new();
                let mut values = Vec::new();
                loop {
                    hints.push(seq.size_hint());
                    match seq.next_element::<u8>()? {
                        Some(value) => values.push(value),
                        None => return Ok(HintTrace(hints, values)),
                    }
                }
            }
        }
        deserializer.deserialize_seq(TraceVisitor)
    }
}

/// A visitor that asks for the hint again is never offered one for an
/// input-sized sequence, and still reads every element.
#[test]
fn repeated_size_hints_stay_absent_for_input_sized_sequences() {
    use crate::network::codec;

    let encoded = encode(&vec![7_u8, 8, 9]);
    let (trace, consumed) =
        codec::decode_bounded_prefix_with_consumed::<HintTrace>(&encoded).unwrap();
    assert_eq!(consumed, encoded.len());
    assert_eq!(
        trace,
        HintTrace(vec![None, None, None, None], vec![7, 8, 9])
    );
}

/// Records the size hint of a three-field tuple, whose length comes
/// from the type, then reads its fields.
#[derive(Debug, PartialEq)]
struct TupleHint(Option<usize>);

impl<'de> Deserialize<'de> for TupleHint {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct TupleVisitor;
        impl<'de> Visitor<'de> for TupleVisitor {
            type Value = TupleHint;
            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("a three-byte tuple")
            }
            fn visit_seq<A>(self, mut seq: A) -> Result<TupleHint, A::Error>
            where
                A: SeqAccess<'de>,
            {
                let hint = seq.size_hint();
                for _ in 0..3 {
                    seq.next_element::<u8>()?
                        .ok_or_else(|| de::Error::custom("missing tuple field"))?;
                }
                Ok(TupleHint(hint))
            }
        }
        deserializer.deserialize_tuple(3, TupleVisitor)
    }
}

/// Tuple and struct field counts come from the type, not the input, so
/// their hints pass through exactly beside an input-sized sequence.
#[test]
fn type_sized_hints_pass_through() {
    use crate::network::codec;

    let mut blob = u64::from(u32::MAX).to_le_bytes().to_vec();
    blob.extend_from_slice(&[1, 2, 3]);
    let ((probe, tuple), consumed) =
        codec::decode_bounded_prefix_with_consumed::<(HintProbe, TupleHint)>(&blob).unwrap();
    assert_eq!(consumed, blob.len());
    assert_eq!(probe, HintProbe(None));
    assert_eq!(tuple, TupleHint(Some(3)));
}

/// Accepts only owned strings, as a visitor may: `visit_str` is left at
/// serde's default, which rejects.
#[derive(Debug, PartialEq)]
struct OwnedOnlyString(String);

impl<'de> Deserialize<'de> for OwnedOnlyString {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct OwnedVisitor;
        // Deliberately owned-only: this pins that the wrapper still
        // answers `deserialize_string` with `visit_string`.
        #[allow(clippy::serde_api_misuse)]
        impl Visitor<'_> for OwnedVisitor {
            type Value = OwnedOnlyString;
            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("an owned string")
            }
            fn visit_string<E>(self, v: String) -> Result<OwnedOnlyString, E>
            where
                E: de::Error,
            {
                Ok(OwnedOnlyString(v))
            }
        }
        deserializer.deserialize_string(OwnedVisitor)
    }
}

/// Accepts only owned byte buffers, through `deserialize_byte_buf`.
#[derive(Debug, PartialEq)]
struct OwnedOnlyBytes(Vec<u8>);

impl Serialize for OwnedOnlyBytes {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        serializer.serialize_bytes(&self.0)
    }
}

impl<'de> Deserialize<'de> for OwnedOnlyBytes {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct OwnedVisitor;
        impl Visitor<'_> for OwnedVisitor {
            type Value = OwnedOnlyBytes;
            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("an owned byte buffer")
            }
            fn visit_byte_buf<E>(self, v: Vec<u8>) -> Result<OwnedOnlyBytes, E>
            where
                E: de::Error,
            {
                Ok(OwnedOnlyBytes(v))
            }
        }
        deserializer.deserialize_byte_buf(OwnedVisitor)
    }
}

/// Owned strings and byte buffers still reach `visit_string` and
/// `visit_byte_buf` with the exact bytes, and a length prefix past the
/// input fails cleanly instead of allocating the declared length.
#[test]
fn owned_strings_and_byte_buffers_decode_exactly() {
    use crate::network::codec;

    let text = encode(&"r\u{e9}sum\u{e9} \u{1F980}".to_owned());
    let (decoded, consumed) =
        codec::decode_bounded_prefix_with_consumed::<OwnedOnlyString>(&text).unwrap();
    assert_eq!(
        decoded,
        OwnedOnlyString("r\u{e9}sum\u{e9} \u{1F980}".to_owned())
    );
    assert_eq!(consumed, text.len());

    let raw = encode(&OwnedOnlyBytes(vec![0, 1, 0xFE, 0xFF]));
    let (decoded, consumed) =
        codec::decode_bounded_prefix_with_consumed::<OwnedOnlyBytes>(&raw).unwrap();
    assert_eq!(decoded, OwnedOnlyBytes(vec![0, 1, 0xFE, 0xFF]));
    assert_eq!(consumed, raw.len());

    let invalid_utf8 = encode(&OwnedOnlyBytes(vec![0xC3, 0x28]));
    assert!(codec::decode_bounded_prefix_with_consumed::<OwnedOnlyString>(&invalid_utf8).is_err());

    // The largest length the 64 MiB limit admits after the prefix, so the
    // error comes from the bytes-present check, not from the limit.
    let declared = (0x0400_0000_u64 - 8).to_le_bytes();
    for error in [
        codec::decode_bounded_prefix_with_consumed::<OwnedOnlyString>(&declared).unwrap_err(),
        codec::decode_bounded_prefix_with_consumed::<OwnedOnlyBytes>(&declared).unwrap_err(),
    ] {
        assert!(error.to_string().contains("UnexpectedEnd"), "{error}");
    }
}

/// A `Copy` result does not make its custom deserializer non-recursive.
/// Exercise the production prefix helper used by replay and peer-input
/// paths so future fast-path refactors cannot remove the shared guard.
#[test]
fn bounded_prefix_rejects_recursion_hidden_by_copy_input() {
    use crate::network::codec;

    let shallow = encode(&build_nest(2));
    let (decoded, consumed) =
        codec::decode_bounded_prefix_with_consumed::<DiscardingRecursiveInput>(&shallow)
            .expect("shallow custom input must decode");
    assert_eq!(decoded, DiscardingRecursiveInput);
    assert_eq!(consumed, shallow.len());

    let too_deep = encode(&build_nest(MAX_DECODE_DEPTH + 50));
    assert!(
        codec::decode_bounded_prefix_with_consumed::<DiscardingRecursiveInput>(&too_deep).is_err(),
        "a Copy input's recursive custom deserializer must be depth-limited"
    );
    assert_eq!(
        decode_plain::<DiscardingRecursiveInput>(&too_deep).unwrap(),
        DiscardingRecursiveInput,
        "control: the rejected bytes are well-formed"
    );
}

thread_local! {
    static UNIT_DECODES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Stops a runaway decode well before it would hang the test: an
/// unbounded sequence reaches this cap, a bounded one never does.
const UNIT_DECODE_CAP: usize = 1 << 20;

/// An empty-encoded element that counts its own decodes.
#[derive(Debug, PartialEq)]
struct CountedUnit;

impl<'de> Deserialize<'de> for CountedUnit {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        <()>::deserialize(deserializer)?;
        let decodes = UNIT_DECODES.with(|count| {
            count.set(count.get() + 1);
            count.get()
        });
        if decodes > UNIT_DECODE_CAP {
            return Err(de::Error::custom("test cap: the decode did not stop"));
        }
        Ok(Self)
    }
}

fn reset_unit_decodes() {
    UNIT_DECODES.with(|count| count.set(0));
}

fn unit_decodes() -> usize {
    UNIT_DECODES.with(std::cell::Cell::get)
}

/// A sequence length claim far past any budget: 2^40 entries, capped at
/// `usize::MAX` so a 32-bit target reaches the budget instead of
/// rejecting the length itself.
fn hostile_entry_claim() -> u64 {
    (1_u64 << 40).min(u64::try_from(usize::MAX).unwrap_or(u64::MAX))
}

/// #1000: a sequence of empty-encoded elements costs no input bytes per
/// element, so a length prefix alone used to drive one decode per
/// declared entry: 2^40 of them from 8 bytes. The production decode
/// paths now charge every input-sized entry against the input length.
#[test]
#[allow(
    clippy::zero_sized_map_values,
    reason = "the map case needs entries whose encoding is empty"
)]
fn empty_encoded_sequence_declared_past_the_input_is_rejected_promptly() {
    use crate::network::codec;

    let hostile = encode(&hostile_entry_claim());
    assert_eq!(hostile.len(), 8);

    reset_unit_decodes();
    let error = codec::decode_bounded_prefix_with_consumed::<Vec<CountedUnit>>(&hostile)
        .expect_err("a 2^40-entry claim in 8 bytes must fail");
    assert!(
        unit_decodes() <= hostile.len() + EMPTY_ENTRY_ALLOWANCE + 1,
        "the decode ran {} element decodes before failing: {error}",
        unit_decodes()
    );
    assert!(error.to_string().contains("entry budget"), "{error}");

    reset_unit_decodes();
    let error = codec::decode_bounded_with_consumed::<Vec<CountedUnit>>(&hostile)
        .expect_err("a 2^40-entry claim in 8 bytes must fail");
    assert!(
        unit_decodes() <= hostile.len() + EMPTY_ENTRY_ALLOWANCE + 1,
        "the decode ran {} element decodes before failing: {error}",
        unit_decodes()
    );

    // A map of empty-encoded keys and values is charged the same way.
    reset_unit_decodes();
    let error = codec::decode_bounded_prefix_with_consumed::<BTreeMap<(), CountedUnit>>(&hostile)
        .expect_err("a 2^40-entry map claim in 8 bytes must fail");
    assert!(error.to_string().contains("entry budget"), "{error}");
    assert!(
        unit_decodes() > EMPTY_ENTRY_ALLOWANCE,
        "the map entries decoded"
    );
    assert!(unit_decodes() <= hostile.len() + EMPTY_ENTRY_ALLOWANCE + 1);
}

#[test]
#[cfg(feature = "hot-join")]
fn bounded_state_decode_rejects_an_empty_encoded_sequence_promptly() {
    use crate::network::codec;

    let hostile = encode(&hostile_entry_claim());
    reset_unit_decodes();
    let error = codec::decode_bounded::<Vec<CountedUnit>>(&hostile)
        .expect_err("a 2^40-entry claim in 8 bytes must fail");
    assert!(
        unit_decodes() <= hostile.len() + EMPTY_ENTRY_ALLOWANCE + 1,
        "the decode ran {} element decodes before failing: {error}",
        unit_decodes()
    );

    // Control: a legitimate run of empty-encoded elements inside the
    // allowance still decodes.
    let fine = vec![(); EMPTY_ENTRY_ALLOWANCE];
    assert_eq!(
        codec::decode_bounded::<Vec<()>>(&encode(&fine)).expect("within the allowance"),
        fine
    );
}

/// Decodes through the wrapper with an explicit entry budget.
fn decode_with_entry_limit<T: DeserializeOwned>(
    bytes: &[u8],
    entry_limit: usize,
) -> Result<T, bincode::error::DecodeError> {
    let mut decoder = bincode::serde::BorrowedSerdeDecoder::from_slice(bytes, bincode_config(), ());
    deserialize_depth_limited::<T, _>(decoder.as_deserializer(), MAX_DECODE_DEPTH, entry_limit)
        .map(|(value, _drawn)| value)
}

/// The budget admits exactly `limit` entries: sequence elements and map
/// keys each draw one, and the call that ends a container draws none.
#[test]
#[allow(
    clippy::zero_sized_map_values,
    reason = "the map case needs entries whose encoding is empty"
)]
fn entry_budget_admits_exactly_its_limit() {
    let units = encode(&vec![(); 3]);
    assert_eq!(
        decode_with_entry_limit::<Vec<()>>(&units, 3).unwrap(),
        vec![(); 3]
    );
    let error = decode_with_entry_limit::<Vec<()>>(&units, 2).unwrap_err();
    assert!(error.to_string().contains("entry budget of 2"), "{error}");

    let map: BTreeMap<u8, ()> = [(1, ()), (2, ())].into_iter().collect();
    let bytes = encode(&map);
    assert_eq!(
        decode_with_entry_limit::<BTreeMap<u8, ()>>(&bytes, 2).unwrap(),
        map
    );
    assert!(decode_with_entry_limit::<BTreeMap<u8, ()>>(&bytes, 1).is_err());

    assert_eq!(entry_budget_for(10), 10 + EMPTY_ENTRY_ALLOWANCE);
    assert_eq!(entry_budget_for(usize::MAX), usize::MAX);
}

/// One budget covers the whole decode, however the containers nest.
#[test]
fn nested_input_sized_containers_share_one_entry_budget() {
    let nested = vec![vec![(); 2], vec![()]];
    let bytes = encode(&nested);
    // Two outer elements plus three inner ones.
    assert_eq!(
        decode_with_entry_limit::<Vec<Vec<()>>>(&bytes, 5).unwrap(),
        nested
    );
    assert!(decode_with_entry_limit::<Vec<Vec<()>>>(&bytes, 4).is_err());

    let in_map: BTreeMap<u8, Vec<()>> = std::iter::once((7, vec![(); 3])).collect();
    let bytes = encode(&in_map);
    assert_eq!(
        decode_with_entry_limit::<BTreeMap<u8, Vec<()>>>(&bytes, 4).unwrap(),
        in_map
    );
    assert!(decode_with_entry_limit::<BTreeMap<u8, Vec<()>>>(&bytes, 3).is_err());
}

/// Tuples and structs take their field count from the type, so their
/// fields draw nothing; only the input-sized sequence around them does.
#[test]
fn type_sized_containers_draw_no_entries() {
    #[derive(Serialize, Deserialize, PartialEq, Debug)]
    struct Units {
        a: (),
        b: ((), (), ()),
        c: [(); 32],
    }
    let value = vec![
        Units {
            a: (),
            b: ((), (), ()),
            c: [(); 32],
        },
        Units {
            a: (),
            b: ((), (), ()),
            c: [(); 32],
        },
    ];
    let bytes = encode(&value);
    assert_eq!(
        decode_with_entry_limit::<Vec<Units>>(&bytes, 2).unwrap(),
        value
    );
    assert!(decode_with_entry_limit::<Vec<Units>>(&bytes, 1).is_err());
}

/// The production budget never rejects a value without empty-encoded
/// entries: each of its entries owns at least one input byte.
#[test]
fn production_entry_budget_admits_dense_values() {
    use crate::network::codec;

    let bytes_vec: Vec<u8> = (0..=255).collect();
    let nested: Vec<Vec<u8>> = vec![Vec::new(); 300];
    let map: BTreeMap<u16, Vec<u8>> = (0..200).map(|k| (k, vec![1])).collect();
    let value = (bytes_vec, nested, map);
    let encoded = encode(&value);
    let (decoded, consumed) = codec::decode_bounded_prefix_with_consumed::<(
        Vec<u8>,
        Vec<Vec<u8>>,
        BTreeMap<u16, Vec<u8>>,
    )>(&encoded)
    .expect("dense values fit the budget");
    assert_eq!(decoded, value);
    assert_eq!(consumed, encoded.len());
    // With the allowance removed, the exact per-byte bound still admits it.
    assert!(
        decode_with_entry_limit::<(Vec<u8>, Vec<Vec<u8>>, BTreeMap<u16, Vec<u8>>)>(
            &encoded,
            encoded.len()
        )
        .is_ok()
    );
}

/// A prefix decode budgets from the remaining stream while it runs, then
/// checks the entries drawn against the bytes the value consumed, so a
/// stream of short values cannot draw the whole stream's budget once per
/// value (quadratic work over a replay file).
#[test]
fn prefix_decode_checks_entries_against_the_bytes_consumed() {
    use crate::network::codec;

    // A `Vec<()>` consumes only its length prefix, so its post-decode
    // budget is the prefix length plus the allowance.
    let boundary = encode(&Vec::<()>::new()).len() + EMPTY_ENTRY_ALLOWANCE;
    let padded = |entries: usize| {
        let mut stream = encode(&vec![(); entries]);
        let value_len = stream.len();
        stream.resize(value_len + 50_000, 0);
        (stream, value_len)
    };

    let (stream, _) = padded(boundary + 1);
    let error = codec::decode_bounded_prefix_with_consumed::<Vec<()>>(&stream)
        .expect_err("one entry above the consumed bytes plus the allowance");
    assert!(error.to_string().contains("entry budget"), "{error}");

    // Exactly at the budget, the same stream shape decodes.
    let (stream, value_len) = padded(boundary);
    let (value, consumed) = codec::decode_bounded_prefix_with_consumed::<Vec<()>>(&stream)
        .expect("exactly at the budget");
    assert_eq!(value.len(), boundary);
    assert_eq!(consumed, value_len);
}
