//! Decoding rules beyond the golden vectors: correct rounding, accepted JSON spellings, and the
//! errors for input that is not JSON or not canonical.

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic)]

use tc_core::canon::Error;
use tc_core::canon::{self, CanonValue, MAX_DEPTH, NonCanonicalKind};

/// Exactly halfway between 1 and the next double, 1 + 2^-52.
const HALFWAY: &str = "1.00000000000000011102230246251565404236316680908203125";

#[test]
fn decode_correctly_rounds_hard_cases() {
    let cases = [
        ("halfway above 1 ties to even", HALFWAY.to_owned(), 1.0),
        (
            "above halfway rounds up",
            format!("{HALFWAY}1"),
            1.0 + f64::EPSILON,
        ),
        (
            "2^53 + 1 ties to even",
            "9007199254740993".into(),
            9_007_199_254_740_992.0,
        ),
        ("-(2^24 + 1) is exact", "-16777217".into(), -16_777_217.0),
        (
            "-(2^53 + 1) ties to even",
            "-9007199254740993".into(),
            -9_007_199_254_740_992.0,
        ),
        (
            "2^64 + 1 rounds to 2^64",
            "18446744073709551617".into(),
            18_446_744_073_709_551_616.0,
        ),
    ];
    for (name, json, want) in cases {
        let CanonValue::Number(x) = canon::decode(json.as_bytes()).unwrap() else {
            panic!("{name}: not a number");
        };
        assert_eq!(x.to_bits(), f64::to_bits(want), "{name}");
    }
}

#[test]
fn decode_any_json_spelling_reencodes_canonically() {
    let cases = [
        (
            "unsorted function marker",
            r#" { "key" : "k" , "$fn" : "x:1" } "#,
            r#"{"$fn":"x:1","key":"k"}"#,
        ),
        (
            "number spellings and escapes",
            r#"{ "b": 1.0, "a": [1E0, -0, "A\/"] }"#,
            r#"{"a":[1,{"$f":"-0"},"A/"],"b":1}"#,
        ),
        ("underflow to zero", "1e-400", "0"),
        (
            "negative underflow to negative zero",
            "-1e-400",
            r#"{"$f":"-0"}"#,
        ),
        ("zero with a huge exponent", "0e9999999", "0"),
        ("huge negative exponent", "-1e-9999999", r#"{"$f":"-0"}"#),
    ];
    for (name, json, canonical) in cases {
        let value = canon::decode(json.as_bytes()).unwrap();
        assert_eq!(canon::encode(&value), canonical, "{name}");
    }
}

#[test]
fn decode_invalid_json_fails_with_syntax_error() {
    let cases: [(&str, Vec<u8>); 7] = [
        ("unterminated object", b"{".to_vec()),
        ("trailing data", b"1 2".to_vec()),
        ("number beyond f64", b"1e400".to_vec()),
        ("huge exponent", b"1e9999999".to_vec()),
        ("huge exponent inside an array", b"[1,1e9999999,3]".to_vec()),
        ("invalid utf-8", b"\"\xff\"".to_vec()),
        ("lone surrogate escape", br#""\ud800""#.to_vec()),
    ];
    for (name, bytes) in cases {
        let result = canon::decode(&bytes);
        assert!(
            matches!(result, Err(Error::CanonSyntax { .. })),
            "{name}: {result:?}"
        );
    }
}

/// The path and rule of the `NonCanonical` error that decoding `json` fails with.
fn problem(json: &str) -> (String, NonCanonicalKind) {
    match canon::decode(json.as_bytes()) {
        Err(Error::NonCanonical { path, problem }) => (path.to_string(), problem),
        other => panic!("{json:.80}: {other:?}"),
    }
}

#[test]
fn decode_nesting_beyond_max_depth_fails_too_deep() {
    let nest = |levels, inner| format!("{}{inner}{}", "[".repeat(levels), "]".repeat(levels));
    let marker = r#"{"$f":"-0"}"#;
    assert!(canon::decode(nest(MAX_DEPTH, "1").as_bytes()).is_ok());
    assert!(canon::decode(nest(MAX_DEPTH - 1, marker).as_bytes()).is_ok());
    let deepest = ("/#1".repeat(MAX_DEPTH), NonCanonicalKind::TooDeep);
    let cases = [
        ("one array too many", nest(MAX_DEPTH + 1, "1")),
        ("a marker counts as a level", nest(MAX_DEPTH, marker)),
        ("far too deep", nest(100_000, "1")),
    ];
    for (name, json) in cases {
        assert_eq!(problem(&json), deepest, "{name}");
    }
}

#[test]
fn decode_non_canonical_error_names_the_path() {
    use NonCanonicalKind::{InvalidKey, Null};
    let cases = [
        (
            "value in a nested array",
            r#"{"a":[1,{"b":null}]}"#,
            "/a/#2/b",
            Null,
        ),
        ("key at the root", r#"{"a/b":{"~4":1}}"#, "", InvalidKey),
        (
            "key in a nested table",
            r#"{"a~1b":{"~4":1}}"#,
            "/a~1b",
            InvalidKey,
        ),
    ];
    for (name, json, path, kind) in cases {
        assert_eq!(problem(json), (path.to_owned(), kind), "{name}");
    }
    let error = canon::decode(br#"{"a":[1,{"b":null}]}"#).unwrap_err();
    let display = r#"canon input is not canonical at path "/a/#2/b": null has no encoding"#;
    assert_eq!(error.to_string(), display);
}

#[test]
fn decode_non_canonical_structure_fails_with_its_rule() {
    use NonCanonicalKind::{
        ArrayAsObject, DuplicateKey, EmptyContainer, InvalidKey, InvalidMarker, Null,
    };
    let cases = [
        ("null", "null", Null),
        ("empty array", "[]", EmptyContainer),
        ("empty object", "{}", EmptyContainer),
        ("key #1 only", r##"{"#1":1}"##, ArrayAsObject),
        ("keys #1 and #2", r##"{"#2":2,"#1":1}"##, ArrayAsObject),
        ("unescaped slash", r#"{"a/b":1}"#, InvalidKey),
        ("bare tilde", r#"{"a~":1}"#, InvalidKey),
        ("unknown escape", r#"{"~4":1}"#, InvalidKey),
        ("~2 not leading", r#"{"a~2":1}"#, InvalidKey),
        ("~3 not leading", r#"{"a~3":1}"#, InvalidKey),
        ("hash without digits", r##"{"#":1}"##, InvalidKey),
        ("leading zero", r##"{"#01":1}"##, InvalidKey),
        ("negative zero", r##"{"#-0":1}"##, InvalidKey),
        ("plus sign", r##"{"#+1":1}"##, InvalidKey),
        ("fraction", r##"{"#1.5":1}"##, InvalidKey),
        ("same string key", r#"{"a":1,"a":2}"#, DuplicateKey),
        ("same int key", r##"{"#2":1,"#2":2}"##, DuplicateKey),
        ("unknown $f tag", r#"{"$f":"0"}"#, InvalidMarker),
        ("non-string $f", r#"{"$f":1}"#, InvalidMarker),
        ("unknown $t tag", r#"{"$t":"full"}"#, InvalidMarker),
        ("marker and key", r#"{"$f":"-0","a":1}"#, InvalidMarker),
        ("$fn without key", r#"{"$fn":"x:1"}"#, InvalidMarker),
        ("$fn numeric key", r#"{"$fn":"x:1","key":1}"#, InvalidMarker),
        (
            "$fn with site",
            r#"{"$fn":"x:1","site":"k"}"#,
            InvalidMarker,
        ),
        ("unknown marker", r#"{"$x":"y"}"#, InvalidMarker),
    ];
    for (name, json, kind) in cases {
        assert_eq!(problem(json).1, kind, "{name}");
    }
}

#[test]
fn decode_integer_key_beyond_2_53_fails_out_of_range() {
    let cases = [
        ("2^53 + 1", r##"{"#9007199254740993":1}"##),
        ("-(2^53 + 1)", r##"{"#-9007199254740993":1}"##),
        ("beyond i64", r##"{"#99999999999999999999":1}"##),
    ];
    for (name, json) in cases {
        let result = canon::decode(json.as_bytes());
        assert!(
            matches!(result, Err(Error::IntKeyOutOfRange)),
            "{name}: {result:?}"
        );
    }
}
