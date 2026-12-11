//! Golden byte vectors for the canonical nested form (crosscheck §3.1 to §3.3).
//!
//! Every vector is checked in both directions: the value encodes to exactly these bytes, the bytes
//! decode to the value, and decode followed by encode gives the bytes back.
//!
//! The `%.17g` strings were confirmed with LuaJIT's `string.format("%.17g", x)` in the pinned
//! harness image.

// Tests may unwrap (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used)]

use std::collections::BTreeMap;

use tc_core::canon::Error;
use tc_core::canon::{self, CanonKey, CanonValue, IntKey, TypedPath};

#[cfg(not(target_arch = "wasm32"))]
mod canon_lua;

const TWO_53: i64 = 1 << 53;

const NUMBERS: [(&str, f64, &str); 21] = [
    ("positive zero", 0.0, "0"),
    ("negative zero", -0.0, r#"{"$f":"-0"}"#),
    ("positive infinity", f64::INFINITY, r#"{"$f":"inf"}"#),
    ("negative infinity", f64::NEG_INFINITY, r#"{"$f":"-inf"}"#),
    ("nan", f64::NAN, r#"{"$f":"nan"}"#),
    ("one tenth", 0.1, "0.10000000000000001"),
    ("one third", 1.0 / 3.0, "0.33333333333333331"),
    ("1e21", 1e21, "1e+21"),
    ("1e-7", 1e-7, "9.9999999999999995e-08"),
    ("smallest subnormal", 5e-324, "4.9406564584124654e-324"),
    (
        "largest subnormal",
        f64::from_bits(0x000f_ffff_ffff_ffff),
        "2.2250738585072009e-308",
    ),
    ("plus 2^53", 9_007_199_254_740_992.0, "9007199254740992"),
    ("minus 2^53", -9_007_199_254_740_992.0, "-9007199254740992"),
    ("f64 max", f64::MAX, "1.7976931348623157e+308"),
    ("negative fraction", -1.5, "-1.5"),
    ("exponent 16 is the last fixed", 1e16, "10000000000000000"),
    ("exponent 17 is exponential", 1e17, "1e+17"),
    ("exponent -4 is the last fixed", 1e-4, "0.0001"),
    ("exponent -5 is exponential", 1e-5, "1.0000000000000001e-05"),
    (
        "rounding tie to even",
        1_234_567_890_123_456.0 + 0.25,
        "1234567890123456.2",
    ),
    (
        "rounding tie up to even",
        1_234_567_890_123_456.0 + 0.75,
        "1234567890123456.8",
    ),
];

/// Strings and their exact JSON text: RFC 8785 escapes, everything else raw.
const STRINGS: [(&str, &str, &str); 12] = [
    ("quote and backslash", "a\"b\\c", r#""a\"b\\c""#),
    ("backspace", "\u{8}", r#""\b""#),
    ("tab", "\t", r#""\t""#),
    ("line feed", "\n", r#""\n""#),
    ("form feed", "\u{c}", r#""\f""#),
    ("carriage return", "\r", r#""\r""#),
    ("nul", "\0", r#""\u0000""#),
    ("other control", "\u{1}", r#""\u0001""#),
    ("vertical tab in lowercase hex", "\u{b}", r#""\u000b""#),
    ("escape in lowercase hex", "\u{1b}", r#""\u001b""#),
    ("last control", "\u{1f}", r#""\u001f""#),
    (
        "slash, delete, separators and non-ascii raw",
        "/\u{7f}\u{2028}\u{e9}",
        "\"/\u{7f}\u{2028}\u{e9}\"",
    ),
];

/// String keys and their encodings, checked as the only key of a table.
const STRING_KEYS: [(&str, &str, &str); 10] = [
    ("string 1 is not index 1", "1", "1"),
    ("leading hash", "#1", "~21"),
    ("slash", "a/b", "a~1b"),
    ("tilde", "~", "~0"),
    ("tilde then 1 is not a slash", "~1", "~01"),
    ("leading dollar is not a marker", "$f", "~3f"),
    ("only a leading hash or dollar is escaped", "a#$", "a#$"),
    ("lone hash", "#", "~2"),
    ("empty", "", ""),
    ("control character", "a\tb", r"a\tb"),
];

fn int(k: i64) -> CanonKey {
    CanonKey::Int(IntKey::try_from(k).unwrap())
}

fn key(k: &str) -> CanonKey {
    CanonKey::Str(k.to_owned())
}

fn num(x: f64) -> CanonValue {
    CanonValue::Number(x)
}

fn text(s: &str) -> CanonValue {
    CanonValue::Str(s.to_owned())
}

fn table<const N: usize>(entries: [(CanonKey, CanonValue); N]) -> CanonValue {
    CanonValue::Object(BTreeMap::from(entries))
}

fn assert_vector(name: &str, value: &CanonValue, bytes: &str) {
    assert_eq!(canon::encode(value), bytes, "encode: {name}");
    let decoded = canon::decode(bytes.as_bytes()).unwrap();
    assert_eq!(
        format!("{decoded:?}"),
        format!("{value:?}"),
        "decode: {name}"
    );
    assert_eq!(canon::encode(&decoded), bytes, "round trip: {name}");
}

#[test]
fn canon_number_vectors_match_exactly() {
    for (name, x, bytes) in NUMBERS {
        assert_vector(name, &num(x), bytes);
    }
}

#[test]
fn canon_string_vectors_match_exactly() {
    for (name, s, bytes) in STRINGS {
        assert_vector(name, &text(s), bytes);
    }
}

#[test]
fn canon_string_key_vectors_match_exactly() {
    for (name, k, encoded) in STRING_KEYS {
        let encoded = format!(r#"{{"{encoded}":1}}"#);
        assert_vector(name, &table([(key(k), num(1.0))]), &encoded);
    }
}

/// The vectors for the other leaf kinds, markers and table shapes.
fn value_and_table_vectors() -> [(&'static str, CanonValue, &'static str); 11] {
    let function = CanonValue::Function {
        site: "Modules/CalcTools.lua:12".to_owned(),
        key: "k".to_owned(),
    };
    let nested_empty = table([(
        key("a"),
        table([(key("b"), CanonValue::Array(vec![CanonValue::Empty]))]),
    )]);
    let sorted = table([
        (key("~"), num(1.0)),
        (key("a"), num(2.0)),
        (key("!"), num(3.0)),
        (int(2), num(4.0)),
        (int(10), num(5.0)),
        (int(-1), num(6.0)),
        (int(0), num(7.0)),
    ]);
    [
        ("true", CanonValue::Bool(true), "true"),
        ("false", CanonValue::Bool(false), "false"),
        ("empty table", CanonValue::Empty, r#"{"$t":"empty"}"#),
        (
            "function",
            function,
            r#"{"$fn":"Modules/CalcTools.lua:12","key":"k"}"#,
        ),
        (
            "sequence",
            CanonValue::Array(vec![num(1.0), text("1")]),
            r#"[1,"1"]"#,
        ),
        (
            "keys sort before json escaping",
            table([
                (key("a#"), num(4.0)),
                (key("a\""), num(3.0)),
                (key("\t"), num(2.0)),
                (key("\u{1}"), num(1.0)),
            ]),
            r##"{"\u0001":1,"\t":2,"a\"":3,"a#":4}"##,
        ),
        (
            "keys sort by encoded bytes",
            sorted,
            r##"{"!":3,"#-1":6,"#0":7,"#10":5,"#2":4,"a":2,"~0":1}"##,
        ),
        (
            "mixed table",
            table([(int(1), num(1.0)), (int(2), num(2.0)), (key("x"), num(3.0))]),
            r##"{"#1":1,"#2":2,"x":3}"##,
        ),
        (
            "gapped integer keys",
            table([(int(1), num(1.0)), (int(3), num(3.0))]),
            r##"{"#1":1,"#3":3}"##,
        ),
        (
            "keys at plus and minus 2^53",
            table([(int(TWO_53), num(1.0)), (int(-TWO_53), num(2.0))]),
            r##"{"#-9007199254740992":2,"#9007199254740992":1}"##,
        ),
        (
            "empty table nested at depth",
            nested_empty,
            r#"{"a":{"b":[{"$t":"empty"}]}}"#,
        ),
    ]
}

#[test]
fn canon_value_and_table_vectors_match_exactly() {
    for (name, value, bytes) in value_and_table_vectors() {
        assert_vector(name, &value, bytes);
    }
}

#[test]
#[cfg(not(target_arch = "wasm32"))]
#[ignore = "needs Docker and `cargo xtask pob fetch`"]
fn canon_vectors_round_trip_through_lua_byte_identically() {
    let numbers = NUMBERS.map(|(_, x, _)| num(x));
    let strings = STRINGS.map(|(_, s, _)| text(s));
    let keys = STRING_KEYS.map(|(_, k, _)| table([(key(k), num(1.0))]));
    let tables = value_and_table_vectors().map(|(_, value, _)| value);
    let values: Vec<CanonValue> = [&numbers[..], &strings, &keys, &tables].concat();
    canon_lua::assert_round_trips("vectors", &canon_lua::lines(&values));
}

#[test]
fn encode_table_shape_follows_keys_not_variant() {
    let empty = r#"{"$t":"empty"}"#;
    let cases = [
        ("empty array", CanonValue::Array(vec![]), empty),
        ("empty object", CanonValue::Object(BTreeMap::new()), empty),
        (
            "object with keys 1..n",
            table([(int(2), text("b")), (int(1), text("a"))]),
            r#"["a","b"]"#,
        ),
    ];
    for (name, value, bytes) in cases {
        assert_eq!(canon::encode(&value), bytes, "{name}");
    }
}

#[test]
fn int_key_try_from_accepts_exactly_plus_minus_2_53() {
    assert_eq!(IntKey::try_from(TWO_53).unwrap().get(), TWO_53);
    assert_eq!(IntKey::try_from(-TWO_53).unwrap().get(), -TWO_53);
    for k in [TWO_53 + 1, -TWO_53 - 1] {
        assert!(
            matches!(IntKey::try_from(k), Err(Error::IntKeyOutOfRange)),
            "{k}"
        );
    }
}

#[test]
fn typed_path_join_encodes_each_key() {
    let path = TypedPath::default()
        .join(&key("Skill/DPS"))
        .join(&int(1))
        .join(&key("#dps"));
    assert_eq!(path.as_str(), "/Skill~1DPS/#1/~2dps");
    assert_eq!(path.to_string(), path.as_str());
}
