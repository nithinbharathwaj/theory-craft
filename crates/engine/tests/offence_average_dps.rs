//! PLAN M3-15: `offence.average_dps` injected at every entry instance of the committed DPS
//! slices that leave before the hands combine, against each slice's keys at its exit.

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use std::collections::BTreeMap;

use tc_engine::Stage;
use tc_engine::offence::average_dps::AverageDps;

use common::pass_slice::{self, Outcome};

const SLICES: [&str; 1] = ["M3-15-main-hand-dual-wield"];

#[test]
fn average_dps_matches_every_injected_slice_instance() {
    let cases = pass_slice::run_stages(
        |slice| SLICES.contains(&slice),
        |_, _| vec![Box::new(AverageDps::new()) as Box<dyn Stage>],
    );
    let mut passed: BTreeMap<&str, usize> = BTreeMap::new();
    let mut failures = Vec::new();
    for case in &cases {
        match &case.outcome {
            Outcome::Passed => *passed.entry(case.slice.as_str()).or_default() += 1,
            Outcome::Undecodable(err) => {
                failures.push(format!(
                    "{} {} {}: {err}",
                    case.slice, case.fixture, case.entry
                ));
            }
            Outcome::Failed(diffs) => failures.push(format!(
                "{} {} {}: {}",
                case.slice,
                case.fixture,
                case.entry,
                diffs.join("; ")
            )),
        }
    }
    println!(
        "offence.average_dps: {passed:?} of {} instances",
        cases.len()
    );
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    let want = [("M3-15-main-hand-dual-wield", 3)];
    assert_eq!(passed, BTreeMap::from(want));
}
