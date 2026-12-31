//! PLAN M3-15: `offence.average_dps` injected at every entry instance of the committed DPS
//! slices, then `offence.combine_dps` for a pass that leaves at `offence.combine_leech`, against
//! each slice's keys at its exit.

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use std::collections::BTreeMap;

use tc_engine::Stage;
use tc_engine::offence::average_dps::{AverageDps, CombineDps, PvpScaling};
use tc_engine::testkit::{ConfigValue, EnvCheckpoint};

use common::DATA;
use common::pass_slice::{self, Outcome};

const SLICES: [&str; 7] = [
    "M3-15-main-hand",
    "M3-15-main-hand-bifurcated",
    "M3-15-main-hand-dual-wield",
    "M3-15-minion",
    "M3-15-off-hand",
    "M3-15-skill",
    "M3-15-skill-dual-wield",
];

/// `configInput.PvpScaling`, set when Lua takes it as true.
fn pvp(env: Option<&EnvCheckpoint>) -> PvpScaling {
    let config = env.map(|env| env.config.as_slice()).unwrap_or_default();
    let input = config.iter().find(|(name, _)| &**name == "PvpScaling");
    match input {
        None | Some((_, ConfigValue::Boolean(false))) => PvpScaling::Off,
        Some(_) => PvpScaling::On,
    }
}

#[test]
fn average_dps_and_combine_dps_match_every_injected_slice_instance() {
    let cases = pass_slice::run_stages(
        |slice| SLICES.contains(&slice),
        |env, exit| {
            let mut stages: Vec<Box<dyn Stage>> = vec![Box::new(AverageDps::new(pvp(env)))];
            if exit.as_str() == "offence.combine_leech" {
                stages.push(Box::new(CombineDps::new(&DATA)));
            }
            stages
        },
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
        "offence.average_dps and offence.combine_dps: {passed:?} of {} instances",
        cases.len()
    );
    let passed: Vec<(&str, u64)> = (passed.into_iter())
        .map(|(slice, count)| (slice, u64::try_from(count).unwrap()))
        .collect();
    let known = tc_crosscheck::pin_divergences::PinDivergences::committed().unwrap();
    let check = known.check("offence.average_dps").unwrap();
    if let Err(drift) = (check.verify(&failures)).and(check.verify_counts(&passed)) {
        panic!("{drift}");
    }
}
