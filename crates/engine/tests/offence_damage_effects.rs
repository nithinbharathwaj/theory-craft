//! PLAN M3-15: `offence.damage_effects` injected at every entry instance of the committed
//! `M3-15-damage-effects-*` slices, against each slice's keys at `offence.hit_damage`.

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use std::collections::BTreeMap;

use tc_engine::offence::damage_effects::DamageEffects;

use common::DATA;
use common::pass_slice::{self, Outcome, calc_env};

#[test]
fn damage_effects_match_every_injected_slice_instance() {
    let cases = pass_slice::run("M3-15-damage-effects-", |env| {
        DamageEffects::new(&DATA, calc_env(env).buffs).unwrap()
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
        "offence.damage_effects: {passed:?} of {} instances",
        cases.len()
    );
    let passed: Vec<(&str, u64)> = (passed.into_iter())
        .map(|(slice, count)| (slice, u64::try_from(count).unwrap()))
        .collect();
    let known = tc_crosscheck::pin_divergences::PinDivergences::committed().unwrap();
    let check = known.check("offence.damage_effects").unwrap();
    if let Err(drift) = (check.verify(&failures)).and(check.verify_counts(&passed)) {
        panic!("{drift}");
    }
}
