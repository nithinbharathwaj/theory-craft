//! Golden vectors and errors for the flattened form (crosscheck §3.4), including every collision
//! case the section lists.

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic)]

use std::collections::BTreeMap;

use tc_core::canon::Error;
use tc_core::canon::{self, CanonKey, CanonValue, IntKey, MAX_DEPTH, NonCanonicalKind, TypedPath};

#[cfg(not(target_arch = "wasm32"))]
mod canon_lua;

const TWO_53: i64 = 1 << 53;

fn int(k: i64) -> CanonKey {
    CanonKey::Int(IntKey::try_from(k).unwrap())
}

fn key(k: &str) -> CanonKey {
    CanonKey::Str(k.to_owned())
}

fn num(x: f64) -> CanonValue {
    CanonValue::Number(x)
}

fn table<const N: usize>(entries: [(CanonKey, CanonValue); N]) -> CanonValue {
    CanonValue::Object(BTreeMap::from(entries))
}

/// Each vector is a table and its exact flattened bytes.
#[expect(clippy::too_many_lines, reason = "one row per golden vector")]
fn vectors() -> [(&'static str, CanonValue, &'static str); 13] {
    let skill = table([(key("dps"), num(2.5))]);
    [
        (
            "spec paths",
            table([
                (key("MainHand"), table([(key("PhysicalMin"), num(1.0))])),
                (key("SkillDPS"), CanonValue::Array(vec![skill])),
            ]),
            r##"{"/MainHand/PhysicalMin":1,"/SkillDPS/#1/dps":2.5}"##,
        ),
        (
            "string 1 versus index 1",
            table([(key("1"), num(1.0)), (int(1), num(2.0))]),
            r##"{"/#1":2,"/1":1}"##,
        ),
        (
            "string #1 versus index 1",
            table([(key("#1"), num(1.0)), (int(1), num(2.0))]),
            r##"{"/#1":2,"/~21":1}"##,
        ),
        (
            "string a/b versus nested a.b",
            table([
                (key("a/b"), num(1.0)),
                (key("a"), table([(key("b"), num(2.0))])),
            ]),
            r#"{"/a/b":2,"/a~1b":1}"#,
        ),
        (
            "tilde, tilde 1 and slash",
            table([
                (key("~"), num(1.0)),
                (key("~1"), num(2.0)),
                (key("/"), num(3.0)),
            ]),
            r#"{"/~0":1,"/~01":2,"/~1":3}"#,
        ),
        (
            "string $f versus a marker",
            table([
                (key("$f"), CanonValue::Str("-0".to_owned())),
                (key("x"), num(-0.0)),
            ]),
            r#"{"/x":{"$f":"-0"},"/~3f":"-0"}"#,
        ),
        (
            "empty table nested at depth",
            table([(key("a"), table([(key("b"), CanonValue::Empty)]))]),
            r#"{"/a/b":{"$t":"empty"}}"#,
        ),
        (
            "mixed array and hash",
            table([
                (int(1), num(1.0)),
                (int(2), num(2.0)),
                (key("x"), CanonValue::Array(vec![num(3.0)])),
            ]),
            r##"{"/#1":1,"/#2":2,"/x/#1":3}"##,
        ),
        (
            "keys at plus and minus 2^53",
            table([(int(TWO_53), num(1.0)), (int(-TWO_53), num(2.0))]),
            r##"{"/#-9007199254740992":2,"/#9007199254740992":1}"##,
        ),
        (
            "empty string keys",
            table([(key(""), table([(key(""), num(1.0))]))]),
            r#"{"//":1}"#,
        ),
        (
            "paths sort by bytes, not depth",
            table([
                (key("a"), table([(key("b"), num(1.0))])),
                (key("a!"), num(2.0)),
            ]),
            r#"{"/a!":2,"/a/b":1}"#,
        ),
        (
            "paths sort before json escaping",
            table([
                (key("a#"), num(4.0)),
                (key("a\""), num(3.0)),
                (key("\t"), num(2.0)),
                (key("\u{1}"), num(1.0)),
            ]),
            r##"{"/\u0001":1,"/\t":2,"/a\"":3,"/a#":4}"##,
        ),
        (
            "root array",
            CanonValue::Array(vec![num(1.0)]),
            r##"{"/#1":1}"##,
        ),
    ]
}

#[test]
fn flat_vectors_encode_decode_and_round_trip_exactly() {
    for (name, value, bytes) in vectors() {
        assert_eq!(canon::encode_flat(&value).unwrap(), bytes, "encode: {name}");
        let decoded = canon::decode_flat(bytes.as_bytes()).unwrap();
        let nested = canon::encode(&value);
        assert_eq!(canon::encode(&decoded), nested, "decode: {name}");
        assert_eq!(
            canon::encode_flat(&decoded).unwrap(),
            bytes,
            "round trip: {name}"
        );
    }
}

#[test]
#[cfg(not(target_arch = "wasm32"))]
#[ignore = "needs Docker and `cargo xtask pob fetch`"]
fn flat_vectors_round_trip_through_lua_byte_identically() {
    let values = vectors().map(|(_, value, _)| value);
    canon_lua::assert_round_trips("flat_vectors", &canon_lua::lines(&values));
}

#[test]
fn flatten_lists_leaves_by_typed_path() {
    let value = table([
        (
            key("b"),
            CanonValue::Array(vec![num(1.0), CanonValue::Empty]),
        ),
        (key("a"), num(2.0)),
    ]);
    let paths: Vec<String> = canon::flatten(&value)
        .unwrap()
        .keys()
        .map(ToString::to_string)
        .collect();
    assert_eq!(paths, ["/a", "/b/#1", "/b/#2"]);
}

#[test]
fn flat_root_that_is_not_a_non_empty_table_fails_closed() {
    for (name, value) in [
        ("number", num(1.0)),
        ("empty table", CanonValue::Empty),
        ("empty array", CanonValue::Array(vec![])),
    ] {
        assert!(
            matches!(canon::encode_flat(&value), Err(Error::FlatRoot)),
            "encode: {name}"
        );
    }
    for (name, json) in [("number", "1"), ("array", "[1]"), ("empty object", "{}")] {
        let result = canon::decode_flat(json.as_bytes());
        assert!(
            matches!(result, Err(Error::FlatRoot)),
            "decode: {name}: {result:?}"
        );
    }
}

/// The path and rule of the `NonCanonical` error that decoding flat `json` fails with.
fn problem(json: &str) -> (String, NonCanonicalKind) {
    match canon::decode_flat(json.as_bytes()) {
        Err(Error::NonCanonical { path, problem }) => (path.to_string(), problem),
        other => panic!("{json:.80}: {other:?}"),
    }
}

#[test]
fn decode_flat_malformed_paths_and_leaves_fail_with_their_rule() {
    use NonCanonicalKind::{DuplicateKey, InvalidKey, InvalidPath, PathConflict, TableAsLeaf};
    let cases = [
        ("no leading slash", r#"{"a":1}"#, "", InvalidPath),
        ("empty path", r#"{"":1}"#, "", InvalidPath),
        ("malformed key", r#"{"/a/~4":1}"#, "/a", InvalidKey),
        ("raw leading dollar", r#"{"/$f":1}"#, "", InvalidKey),
        ("array leaf", r#"{"/a":[1]}"#, "/a", TableAsLeaf),
        ("object leaf", r#"{"/a":{"b":1}}"#, "/a", TableAsLeaf),
        (
            "leaf then deeper",
            r#"{"/a":1,"/a/b":2}"#,
            "/a",
            PathConflict,
        ),
        (
            "deeper then leaf",
            r#"{"/a/b":2,"/a":1}"#,
            "/a",
            PathConflict,
        ),
        (
            "empty then deeper",
            r#"{"/a":{"$t":"empty"},"/a/b":1}"#,
            "/a",
            PathConflict,
        ),
        ("same path twice", r#"{"/a":1,"/a":2}"#, "/a", DuplicateKey),
    ];
    for (name, json, path, kind) in cases {
        assert_eq!(problem(json), (path.to_owned(), kind), "{name}");
    }
}

#[test]
fn decode_flat_depth_agrees_with_nested_decode() {
    let flat = |keys: usize, leaf: &str| format!(r#"{{"{}":{leaf}}}"#, "/a".repeat(keys));
    let marker = r#"{"$f":"-0"}"#;
    for json in [flat(MAX_DEPTH, "1"), flat(MAX_DEPTH - 1, marker)] {
        let table = canon::decode_flat(json.as_bytes()).unwrap();
        assert!(canon::decode(canon::encode(&table).as_bytes()).is_ok());
    }
    let deepest = ("/a".repeat(MAX_DEPTH), NonCanonicalKind::TooDeep);
    let cases = [
        ("one key too many", flat(MAX_DEPTH + 1, "1")),
        ("a marker leaf counts as a level", flat(MAX_DEPTH, marker)),
        ("far too deep", flat(100_000, "1")),
    ];
    for (name, json) in cases {
        assert_eq!(problem(&json), deepest, "{name}");
    }
}

#[test]
fn typed_path_parse_round_trips_every_vector_path() {
    for (name, value, _) in vectors() {
        for path in canon::flatten(&value).unwrap().keys() {
            assert_eq!(TypedPath::parse(path.as_str()).unwrap(), *path, "{name}");
        }
    }
    let deepest = "/a".repeat(MAX_DEPTH);
    assert_eq!(TypedPath::parse(&deepest).unwrap().as_str(), deepest);
}

#[test]
fn typed_path_parse_rejects_what_join_never_writes() {
    use NonCanonicalKind::{InvalidKey, InvalidPath, TooDeep};
    let cases = [
        ("empty path", "", "", InvalidPath),
        ("no leading slash", "a", "", InvalidPath),
        ("malformed escape", "/a/~4", "/a", InvalidKey),
        ("trailing tilde", "/a~", "", InvalidKey),
        ("tilde 2 after the first character", "/a~2", "", InvalidKey),
        ("raw leading dollar", "/$f", "", InvalidKey),
        ("leading zero", "/#01", "", InvalidKey),
        ("plus sign", "/#+1", "", InvalidKey),
        ("negative zero", "/#-0", "", InvalidKey),
        ("empty integer", "/#", "", InvalidKey),
        (
            "too deep",
            &"/a".repeat(MAX_DEPTH + 1),
            &"/a".repeat(MAX_DEPTH),
            TooDeep,
        ),
    ];
    for (name, text, at, kind) in cases {
        match TypedPath::parse(text) {
            Err(Error::NonCanonical { path, problem }) => {
                assert_eq!((path.as_str(), problem), (at, kind), "{name}");
            }
            other => panic!("{name}: {other:?}"),
        }
    }
    let beyond = format!("/#{}", TWO_53 + 1);
    assert!(matches!(
        TypedPath::parse(&beyond),
        Err(Error::IntKeyOutOfRange)
    ));
}
