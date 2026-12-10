//! The gate report from synthetic records and capture instances (docs/design/crosscheck.md
//! §9.8, PLAN M0-09).

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic)]

mod common;

use std::collections::BTreeMap;

use tc_crosscheck::baseline::{Approvals, Ratchet};
use tc_crosscheck::inventory::Sha256;
use tc_crosscheck::report::{Header, Report};

fn header() -> Header {
    Header::new(&"b".repeat(40), &"c".repeat(40), Sha256::of(b"comparator")).unwrap()
}

#[test]
fn report_failing_gate_snapshots() {
    let (ratchet, attributions) = common::scenario();
    let header = header();
    let report = Report::new(&header, &ratchet, &Approvals::default(), &attributions);
    insta::assert_snapshot!("report_json", report.to_json());
}

#[test]
fn report_with_every_approval_passes_unless_the_baseline_is_stale() {
    let (ratchet, attributions) = common::scenario();
    let header = header();
    let approvals = Approvals {
        inventory: true,
        regression: Some(ratchet.regressions.hash()),
    };
    let report = Report::new(&header, &ratchet, &approvals, &attributions);
    let json: serde_json::Value = serde_json::from_str(&report.to_json()).unwrap();
    assert_eq!(json["verdict"], "fail");
    assert_eq!(json["blockers"], serde_json::json!(["stale-baseline"]));
    let fresh = Ratchet {
        stale_baseline: BTreeMap::new(),
        ..ratchet
    };
    let report = Report::new(&header, &fresh, &approvals, &attributions);
    let json: serde_json::Value = serde_json::from_str(&report.to_json()).unwrap();
    assert_eq!(json["verdict"], "pass");
    assert_eq!(json["blockers"], serde_json::json!([]));
}
