//! PLAN M3-15: `offence.hand_buffs` injected at every entry instance of the committed
//! `M3-15-hand-buffs-*` slices, against each slice's keys at `offence.crit`.

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use std::collections::BTreeMap;

use tc_core::calc::hand_buffs::RuthlessMode;
use tc_engine::offence::hand_buffs::HandBuffs;
use tc_engine::testkit::{ConfigValue, EnvCheckpoint};

use common::DATA;
use common::pass_slice::{self, Outcome, buff_mode};

fn ruthless(env: Option<&EnvCheckpoint>) -> Option<RuthlessMode> {
    let config = env.map(|env| env.config.as_slice()).unwrap_or_default();
    let input = config
        .iter()
        .find(|(name, _)| &**name == "ruthlessSupportMode");
    let text = input.map(|(_, value)| match value {
        ConfigValue::Text(text) => text.as_str(),
        other => panic!("ruthlessSupportMode {other:?}"),
    });
    RuthlessMode::from_input(text)
}

#[test]
fn hand_buffs_match_every_injected_slice_instance() {
    let cases = pass_slice::run("M3-15-hand-buffs-", |env| {
        HandBuffs::new(&DATA, buff_mode(env), ruthless(env)).unwrap()
    });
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
        "offence.hand_buffs: {passed:?} of {} instances",
        cases.len()
    );
    let passed: Vec<(&str, u64)> = (passed.into_iter())
        .map(|(slice, count)| (slice, u64::try_from(count).unwrap()))
        .collect();
    let known = tc_crosscheck::pin_divergences::PinDivergences::committed().unwrap();
    let check = known.check("offence.hand_buffs").unwrap();
    if let Err(drift) = (check.verify(&failures)).and(check.verify_counts(&passed)) {
        panic!("{drift}");
    }
}
