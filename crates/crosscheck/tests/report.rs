//! The gate report from synthetic records and capture instances (docs/design/crosscheck.md
//! §9.8, PLAN M0-09).

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic)]

mod common;

use std::collections::BTreeMap;

use tc_core::canon::TypedPath;
use tc_crosscheck::attribution::{Attribution, Candidates};
use tc_crosscheck::baseline::{Approvals, ChangeSet, Changes, Ratchet, RegressionSet};
use tc_crosscheck::inventory::Sha256;
use tc_crosscheck::records::{Actor, Mode};
use tc_crosscheck::report::{Attributions, Header, MARKDOWN_BUDGET, MARKDOWN_ROWS, Report};

fn header() -> Header {
    Header::new(&"b".repeat(40), &"c".repeat(40), Sha256::of(b"comparator")).unwrap()
}

#[test]
fn report_failing_gate_snapshots() {
    let (ratchet, attributions) = common::scenario();
    let header = header();
    let report = Report::new(&header, &ratchet, &Approvals::default(), &attributions);
    insta::assert_snapshot!("report_md", report.to_markdown());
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
    let markdown = report.to_markdown();
    assert!(markdown.starts_with("## Crosscheck gate: FAIL\n"));
    let fresh = Ratchet {
        stale_baseline: BTreeMap::new(),
        ..ratchet
    };
    let report = Report::new(&header, &fresh, &approvals, &attributions);
    let json: serde_json::Value = serde_json::from_str(&report.to_json()).unwrap();
    assert_eq!(json["verdict"], "pass");
    assert_eq!(json["blockers"], serde_json::json!([]));
    let markdown = report.to_markdown();
    assert!(markdown.starts_with("## Crosscheck gate: PASS\n"));
}

#[test]
fn report_markdown_cuts_long_lists_and_json_keeps_them() {
    let improvements = (0..MARKDOWN_ROWS + 3)
        .map(|n| common::key(&format!("fx-{n:03}"), "/Life"))
        .collect();
    let ratchet = Ratchet {
        improvements,
        ..empty_ratchet()
    };
    let header = header();
    let none = Attributions::new();
    let report = Report::new(&header, &ratchet, &Approvals::default(), &none);
    let markdown = report.to_markdown();
    assert_eq!(markdown.matches("| oracle | L4 |").count(), MARKDOWN_ROWS);
    assert!(markdown.contains(&format!("### Improvements ({})", MARKDOWN_ROWS + 3)));
    assert!(markdown.contains("… and 3 more in `report.json`."));
    let json: serde_json::Value = serde_json::from_str(&report.to_json()).unwrap();
    assert_eq!(
        json["improvements"].as_array().unwrap().len(),
        MARKDOWN_ROWS + 3
    );
}

fn empty_ratchet() -> Ratchet {
    Ratchet {
        regressions: RegressionSet::default(),
        improvements: Default::default(),
        new_passes: Default::default(),
        changes: Changes::Inventory(ChangeSet::default()),
        stale_baseline: BTreeMap::new(),
    }
}

#[test]
fn report_markdown_lists_at_most_the_row_cap_of_fixtures() {
    let attributions: Attributions = (0..MARKDOWN_ROWS + 2)
        .map(|n| {
            let key = (Mode::Oracle, common::item(&format!("fx-{n:03}")));
            (key, Attribution::default())
        })
        .collect();
    let header = header();
    let ratchet = empty_ratchet();
    let report = Report::new(&header, &ratchet, &Approvals::default(), &attributions);
    let markdown = report.to_markdown();
    assert_eq!(markdown.matches("#### oracle L4").count(), MARKDOWN_ROWS);
    assert!(markdown.contains("… and 2 more fixtures in `report.json`."));
}

#[test]
fn report_markdown_over_the_budget_is_cut_and_points_to_json() {
    let long = format!("/{}", "k".repeat(180));
    let unmapped: Vec<Candidates> = (0..MARKDOWN_ROWS)
        .map(|n| Candidates {
            actor: Actor::Player,
            path: TypedPath::parse(&format!("{long}{n}")).unwrap(),
            stages: Vec::new(),
            pob_writers: vec!["w".repeat(180)],
        })
        .collect();
    let attribution = Attribution {
        unmapped,
        ..Attribution::default()
    };
    let attributions: Attributions = (0..MARKDOWN_ROWS)
        .map(|n| {
            let key = (Mode::Oracle, common::item(&format!("fx-{n:03}")));
            (key, attribution.clone())
        })
        .collect();
    let header = header();
    let ratchet = empty_ratchet();
    let report = Report::new(&header, &ratchet, &Approvals::default(), &attributions);
    let markdown = report.to_markdown();
    assert!(markdown.len() <= MARKDOWN_BUDGET, "{}", markdown.len());
    assert!(
        markdown.len() > MARKDOWN_BUDGET - 1000,
        "{}",
        markdown.len()
    );
    assert!(markdown.ends_with("\n… the report is cut here; the rest is in `report.json`.\n"));
    assert!(report.to_json().len() > MARKDOWN_BUDGET);
}
