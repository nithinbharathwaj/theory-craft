//! PLAN M3-15: `offence.damage_effects` injected at every entry instance of the committed
//! `M3-15-damage-effects-*` slices, against each slice's keys at `offence.hit_damage`.

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use std::collections::BTreeMap;

use tc_engine::offence::damage_effects::DamageEffects;

use common::DATA;
use common::pass_slice::{self, Outcome, buff_mode};

fn at_pin(test: &str, body: fn()) {
    let known = tc_crosscheck::pin_divergences::PinDivergences::committed().unwrap();
    if let Err(drift) = known.run(&format!("{}::{test}", file!()), body) {
        panic!("{drift}");
    }
}

#[test]
fn damage_effects_match_every_injected_slice_instance() {
    at_pin(
        "damage_effects_match_every_injected_slice_instance",
        damage_effects_match_every_injected_slice_instance_at_pin,
    );
}

fn damage_effects_match_every_injected_slice_instance_at_pin() {
    let cases = pass_slice::run("M3-15-damage-effects-", |env| {
        DamageEffects::new(&DATA, buff_mode(env)).unwrap()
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
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    let want = [
        ("M3-15-damage-effects-main-hand", 25),
        ("M3-15-damage-effects-minion", 1),
        ("M3-15-damage-effects-off-hand", 3),
        ("M3-15-damage-effects-skill", 23),
    ];
    assert_eq!(passed, BTreeMap::from(want));
}
