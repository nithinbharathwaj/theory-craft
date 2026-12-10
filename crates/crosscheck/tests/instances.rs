//! Capture instances read from a `trace.v1` document (docs/design/crosscheck.md §7.2, §7.3).
//!
//! `data/trace_captures.json` keeps the header (with the `capture_points` hash of the committed
//! points), calls and the enemy's `perform.exit` capture of the `empty-warrior-l1` trace byte for
//! byte, and adds, in the form `lib/trace.lua` writes them,
//! a player capture whose output is empty, a minion capture with no output, and two `fulldps`
//! passes, the second one occurrence 2.

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic)]

use tc_core::canon::{CanonValue, TypedPath};
use tc_crosscheck::attribution::parse_trace_captures;

const TRACE: &[u8] = include_bytes!("data/trace_captures.json");

#[test]
fn parse_trace_captures_real_trace_reads_every_capture_in_order() {
    let instances = parse_trace_captures(TRACE).unwrap();
    let keys: Vec<String> = instances.iter().map(|i| i.key.to_string()).collect();
    assert_eq!(
        keys,
        [
            "perform.exit|player|MeleeUnarmedPlayer|-|main|1",
            "perform.exit|enemy|MeleeUnarmedPlayer|-|main|1",
            "perform.exit|minion|MeleeUnarmedPlayer|-|main|1",
            "perform.exit|player|MeleeUnarmedPlayer|-|fulldps|1",
            "perform.exit|player|MeleeUnarmedPlayer|-|fulldps|2",
        ]
    );
    assert_eq!(instances[0].output, Some(Default::default()));
    let enemy = instances[1].output.as_ref().unwrap();
    assert_eq!(enemy.len(), 41);
    let blood = TypedPath::parse("/BloodCharges").unwrap();
    assert_eq!(enemy.get(&blood), Some(&CanonValue::Number(5.0)));
    assert_eq!(instances[2].output, None);
    let life = TypedPath::parse("/Life").unwrap();
    let second = instances[4].output.as_ref().unwrap();
    assert_eq!(second.get(&life), Some(&CanonValue::Number(15.0)));
}

#[test]
fn parse_trace_captures_reads_a_committed_trace_with_its_capture_points_hash() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/crosscheck/golden/L4/empty-warrior-l1/trace.json"
    );
    let trace = std::fs::read(path).unwrap();
    assert!(String::from_utf8_lossy(&trace).contains(r#""capture_points":""#));
    let instances = parse_trace_captures(&trace).unwrap();
    let last = instances.last().map(|i| i.key.to_string());
    assert_eq!(
        last.as_deref(),
        Some("perform.exit|enemy|MeleeUnarmedPlayer|-|main|1")
    );
}
