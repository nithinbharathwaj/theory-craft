//! `todo.jsonl` from synthetic records and capture instances (docs/design/crosscheck.md §9.8,
//! PLAN M0-09).

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic)]

mod common;

use std::collections::BTreeMap;

use tc_crosscheck::records::{Actor, Mode, Status};
use tc_crosscheck::todo::{self, Target};

#[test]
fn todo_clusters_rank_by_record_count_snapshot() {
    let (_, mut attributions) = common::scenario();
    let ours = BTreeMap::from([(3, r#"{"/FireResist":-50,"/Life":119,"/Str":22}"#)]);
    let (pob, mine) = common::runs(common::POB, &ours);
    let coupled = common::attribute(&pob, &mine, &["/Life"]);
    attributions.insert((Mode::Oracle, common::item(common::HOSTILE)), coupled);
    let clusters = todo::clusters(&common::proposed(), &attributions);
    insta::assert_snapshot!("todo_jsonl", todo::to_jsonl(&clusters));
}

#[test]
fn todo_unmapped_keys_cluster_by_declared_writers_or_stay_unattributed() {
    let (pob, ours) = common::runs(common::POB, &BTreeMap::new());
    let attribution = common::attribute(&pob, &ours, &["/Life", "/Unknown"]);
    let attributions = BTreeMap::from([((Mode::Oracle, common::item("fx")), attribution)]);
    let records = common::records(&[
        ("fx", "/Life", Status::Fail),
        ("fx", "/Unknown", Status::Present),
        ("fx", "/Mana", Status::Pass),
    ]);
    let got: Vec<(Target, usize)> = todo::clusters(&records, &attributions)
        .into_iter()
        .map(|cluster| (cluster.target, cluster.records.len()))
        .collect();
    let pools = vec!["defence.pools".parse().unwrap()];
    assert_eq!(
        got,
        [(Target::Candidates(pools), 1), (Target::Unattributed, 1)]
    );
}

#[test]
fn todo_first_divergence_of_another_actor_does_not_claim_the_record() {
    let (pob, ours) = common::runs(common::POB, &BTreeMap::from([(2, r#"{"/Str":20}"#)]));
    let mut attribution = common::attribute(&pob, &ours, &["/Life"]);
    let first = attribution.first.as_mut().unwrap();
    first.actor = Actor::Minion;
    let attributions = BTreeMap::from([((Mode::Oracle, common::item("fx")), attribution)]);
    let mut minion = common::key("fx", "/Str");
    minion.actor = Actor::Minion;
    let mut records = common::records(&[("fx", "/Life", Status::Fail)]);
    records.insert(minion, Status::Fail).unwrap();
    let got: Vec<(Target, usize)> = todo::clusters(&records, &attributions)
        .into_iter()
        .map(|cluster| (cluster.target, cluster.records.len()))
        .collect();
    let checkpoint = Target::Checkpoint {
        checkpoint: "AfterAttributes".parse().unwrap(),
        stages: vec!["perform.attributes".parse().unwrap()],
    };
    let pools = vec!["defence.pools".parse().unwrap()];
    assert_eq!(got, [(checkpoint, 1), (Target::Candidates(pools), 1)]);
}
