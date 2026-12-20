use super::*;
use serde::ser::Error as _;

struct RejectSerialization;

impl Serialize for RejectSerialization {
    fn serialize<S>(&self, _serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        Err(S::Error::custom("injected JSON failure"))
    }
}

#[test]
fn compact_and_pretty_output_match_serde_json() {
    let value = ["quoted: \"", "newline:\n"];
    assert_eq!(
        serialize_json(&value, JsonStyle::Compact).unwrap(),
        serde_json::to_string(&value).unwrap()
    );
    assert_eq!(
        serialize_json(&value, JsonStyle::Pretty).unwrap(),
        serde_json::to_string_pretty(&value).unwrap()
    );
}

#[test]
fn serializer_failure_retains_source() {
    let error = serialize_json(&RejectSerialization, JsonStyle::Compact)
        .expect_err("injected serializer failure must be observable");
    assert!(matches!(
        error,
        JsonSerializationError::Serialization { .. }
    ));
    assert!(error.source().is_some());
    assert!(error.to_string().contains("injected JSON failure"));
}

#[test]
fn allocation_failure_is_not_valid_empty_output() {
    let error = serialize_json_with_reserve(&[1_u8, 2, 3], JsonStyle::Compact, |_, _| {
        Vec::<u8>::new().try_reserve(usize::MAX)
    })
    .expect_err("injected allocation refusal must be observable");
    assert!(matches!(
        error,
        JsonSerializationError::Allocation {
            requested_bytes: 7,
            ..
        }
    ));
    assert!(error.source().is_some());
}
