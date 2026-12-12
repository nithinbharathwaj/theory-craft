use std::collections::BTreeMap;

use tc_judge::baseline::Blocker;
use tc_judge::inventory::{InventoryDiff, ItemChange, Sha256};
use tc_judge::records::{Actor, Level, Mode};

use super::*;

/// The ratchet of a run with no record and no change.
pub(crate) fn empty() -> Ratcheted {
    let records = Records::default();
    let selection = Selection::Once(Vec::new());
    let runs = Runs::Once(Records::default());
    let diff = InventoryDiff::default();
    let ratchet = Ratchet::evaluate(
        &records,
        &selection,
        &runs,
        diff,
        &BTreeMap::new(),
        PrKind::Ordinary,
    )
    .unwrap();
    Ratcheted {
        ratchet,
        unscored: Vec::new(),
    }
}

fn key(item: &str, assertion: &str) -> RecordKey {
    RecordKey {
        mode: Mode::Oracle,
        level: Level::L4,
        item: item.parse().unwrap(),
        actor: Actor::Player,
        assertion: assertion.parse().unwrap(),
    }
}

fn records(list: &[(&str, &str, Status)]) -> Records {
    let mut records = Records::default();
    for (item, assertion, status) in list {
        records.insert(key(item, assertion), *status).unwrap();
    }
    records
}

#[test]
fn render_lists_regressions_changes_and_stale_files_in_code_spans() {
    let hostile = "x`y";
    let base = records(&[
        ("a", "/Life", Status::Pass),
        (hostile, "/Life", Status::Pass),
    ]);
    let now = records(&[
        ("a", "/Life", Status::Fail),
        (hostile, "/Life", Status::Missing),
    ]);
    let fixture = ItemRef {
        level: Level::L4,
        id: "b".parse().unwrap(),
    };
    let mut diff = InventoryDiff::default();
    diff.items.insert(fixture.clone(), ItemChange::Added);
    let selection = Selection::Twice {
        regression: vec![
            ItemRef {
                level: Level::L4,
                id: "a".parse().unwrap(),
            },
            ItemRef {
                level: Level::L4,
                id: hostile.parse().unwrap(),
            },
        ],
        proposed: vec![fixture],
    };
    let proposed = records(&[("b", "/Life", Status::Pass)]);
    let runs = Runs::Twice {
        regression: now,
        proposed,
    };
    let committed = BTreeMap::from([("oracle/L4.tsv".to_owned(), b"x".to_vec())]);
    let ratchet =
        Ratchet::evaluate(&base, &selection, &runs, diff, &committed, PrKind::Ordinary).unwrap();
    let hash = ratchet.regressions.hash();
    let unscored = vec![ItemRef {
        level: Level::L4,
        id: "c".parse().unwrap(),
    }];
    let mut out = String::new();
    render(&mut out, &Ratcheted { ratchet, unscored });
    assert!(
        out.contains(&format!("Regressions, set hash `{hash}`:")),
        "{out}"
    );
    assert!(
        out.contains("- oracle L4 `a` player `/Life`: PASS → FAIL\n"),
        "{out}"
    );
    assert!(out.contains("Inventory changes:\n"), "{out}");
    assert!(out.contains("- item L4 `b`: Added\n"), "{out}");
    assert!(
        out.contains("- record oracle L4 `b` player `/Life`: regression ABSENT, proposed PASS\n"),
        "{out}"
    );
    assert!(out.contains("- `oracle/L4.tsv`: differs\n"), "{out}");
    assert!(
        out.contains("- oracle L4 `x?y` player `/Life`: PASS → MISSING\n"),
        "{out}"
    );
    assert!(
        out.contains("Selected fixtures with no oracle record:\n\n- L4 `c`\n"),
        "{out}"
    );
    assert!(!out.contains(hostile));
}

#[test]
fn render_quiet_ratchet_shows_only_the_counts_and_long_lists_are_capped() {
    let mut out = String::new();
    render(&mut out, &empty());
    assert_eq!(
        out,
        "\n### L4 records\n\n- Improvements: 0; new passing records: 0\n"
    );
    let mut long = String::new();
    list(&mut long, (0..53).map(|n| n.to_string()));
    assert_eq!(long.lines().count(), 51);
    assert!(long.ends_with("- 49\n- … and 3 more\n"), "{long}");
}

#[test]
fn render_lists_a_game_data_change_and_the_records_it_moves() {
    let (old, new) = (Sha256::of(b"d"), Sha256::of(b"d2"));
    let fixture = ItemRef {
        level: Level::L4,
        id: "a".parse().unwrap(),
    };
    let diff = InventoryDiff {
        data: Some((old, new)),
        ..InventoryDiff::default()
    };
    let selection = Selection::Twice {
        regression: vec![fixture.clone()],
        proposed: vec![fixture],
    };
    let runs = Runs::Twice {
        regression: records(&[("a", "/Life", Status::Pass)]),
        proposed: records(&[("a", "/Life", Status::Fail)]),
    };
    let base = records(&[("a", "/Life", Status::Pass)]);
    let ratchet = Ratchet::evaluate(
        &base,
        &selection,
        &runs,
        diff,
        &BTreeMap::new(),
        PrKind::Ordinary,
    )
    .unwrap();
    let mut out = String::new();
    let ratcheted = Ratcheted {
        ratchet,
        unscored: Vec::new(),
    };
    render(&mut out, &ratcheted);
    assert!(
        out.contains(&format!("- game data: BASE `{old}`, PR `{new}`\n")),
        "{out}"
    );
    assert!(
        out.contains("- record oracle L4 `a` player `/Life`: regression PASS, proposed FAIL\n"),
        "{out}"
    );
    let blockers = ratcheted.ratchet.blockers(&Default::default());
    assert!(
        blockers.contains(&Blocker::UnapprovedInventory),
        "{blockers:?}"
    );
}

#[test]
fn render_lists_changed_records_even_without_an_inventory_change() {
    let mut set = empty();
    let Changes::Inventory(changes) = &mut set.ratchet.changes else {
        panic!("an ordinary ratchet");
    };
    let statuses = tc_judge::baseline::RunStatuses {
        regression: Some(Status::Pass),
        proposed: Some(Status::Fail),
    };
    changes.records.insert(key("a", "/Life"), statuses);
    let mut out = String::new();
    render(&mut out, &set);
    assert!(
        out.contains("- record oracle L4 `a` player `/Life`: regression PASS, proposed FAIL\n"),
        "{out}"
    );
}
