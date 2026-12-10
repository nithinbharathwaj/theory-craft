//! `score.json` from synthetic records (docs/design/crosscheck.md §9.8, PLAN M0-09).

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic)]

mod common;

use tc_crosscheck::inventory::Sha256;
use tc_crosscheck::records::{Mode, Status};
use tc_crosscheck::score::Score;

#[test]
fn score_counts_every_status_per_mode_and_level_snapshot() {
    let mut records = common::proposed();
    let mut production = common::key("fx-a", "/Life");
    production.mode = Mode::Production;
    records.insert(production, Status::Fail).unwrap();
    let mut parser = common::key("fx-b", "/Life");
    parser.mode = Mode::Parser;
    records.insert(parser, Status::Pass).unwrap();
    let score = Score::new(&"d".repeat(40), Sha256::of(b"comparator"), &records).unwrap();
    insta::assert_snapshot!("score_json", score.to_json());
}

#[test]
fn score_skipped_and_excluded_records_do_not_fail_their_item() {
    let records = common::records(&[
        ("fx-a", "/Life", Status::Pass),
        ("fx-a", "/Mana", Status::Skip),
        ("fx-b", "/Life", Status::Excluded),
        ("fx-c", "/Life", Status::Missing),
    ]);
    let score = Score::new(&"d".repeat(40), Sha256::of(b"comparator"), &records).unwrap();
    let json: serde_json::Value = serde_json::from_str(&score.to_json()).unwrap();
    let group = &json["groups"][0];
    assert_eq!(
        (&group["items"], &group["items_passing"]),
        (&3.into(), &2.into())
    );
}
