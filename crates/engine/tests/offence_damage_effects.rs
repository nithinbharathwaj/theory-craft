//! The damage effects stage on PoB's state: every `offence.damage_effects` capture of the L4
//! traces that record the skill's state, run from the state and compared with PoB's outputs at
//! `offence.hit_damage`.

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use tc_engine::offence::BuffMode;
use tc_engine::offence::damage_effects::DamageEffects;

use common::DATA;
use common::pass_slice::{self, Outcome, PassSlice};

const SLICE: PassSlice<'static> = PassSlice {
    entry: "offence.damage_effects",
    exit: "offence.hit_damage",
    pass: &[
        "TripleDamageChanceOnCrit",
        "TripleDamageChance",
        "TripleDamageEffect",
        "DoubleDamageChanceOnCrit",
        "DoubleDamageChance",
        "DoubleDamageEffect",
        "ScaledDamageEffect",
        "DpsMultiplier",
    ],
    actor: &["TriggerOverlaps", "CullPercent", "CullMultiplier"],
};

const BLOCKED_BY_SOURCE_SLOT: [&str; 14] = [
    "port-attacks-crit-damage-ranger-l50",
    "port-attacks-crit-damage-static-ranger-l50",
    "port-attacks-drillneck-pierce-ranger-l50",
    "port-attacks-garukhan-bifurcated-monk-l50",
    "port-attacks-garukhan-normal-monk-l50",
    "port-attacks-heavy-bow-crit-damage-ranger-l50",
    "port-attacks-inevitable-crit-bifurcated-ranger-l50",
    "port-attacks-inevitable-crit-ranger-l50",
    "port-attacks-inevitable-crit-zero-chance-ranger-l50",
    "port-attacks-life-added-chaos-warrior-l50",
    "port-attacks-local-crit-spell-local-monk-l50",
    "port-attacks-spell-damage-to-attacks-witch-l50",
    "port-offence-conversion-fractional-sorceress-l50",
    "port-offence-conversion-rounding-sorceress-l50",
];

const BLOCKED_BY_PRELUDE_DPS_MOD: [&str; 7] = [
    "pass-dual-wield-maces-warrior-l50 player|BoneshatterPlayer|fulldps|1|MainHand",
    "pass-dual-wield-maces-warrior-l50 player|BoneshatterPlayer|fulldps|1|OffHand",
    "pass-dual-wield-maces-warrior-l50 player|BoneshatterPlayer|main|1|MainHand",
    "pass-dual-wield-maces-warrior-l50 player|BoneshatterPlayer|main|1|OffHand",
    "port-attacks-dual-wield-double-warrior-l50 player|BoneshatterPlayer|main|1|MainHand",
    "port-attacks-dual-wield-double-warrior-l50 player|BoneshatterPlayer|main|1|OffHand",
    "port-skills-barrage-ice-shot-ranger-l50 player|IceShotPlayer|main|1|MainHand",
];

#[test]
fn damage_effects_match_pob_at_every_stateful_l4_capture() {
    let stage = DamageEffects::new(&DATA, BuffMode::Effective).unwrap();
    let mut passed = 0;
    let (mut source_slot, mut prelude, mut failures) = (Vec::new(), Vec::new(), Vec::new());
    for case in pass_slice::run(&SLICE, &stage) {
        let label = format!("{} {}", case.fixture, case.label);
        match case.outcome {
            Outcome::Passed => passed += 1,
            Outcome::Undecodable(err) if err.contains("sourceSlot") => {
                if !source_slot.contains(&case.fixture) {
                    source_slot.push(case.fixture);
                }
            }
            Outcome::Failed(diffs)
                if diffs.len() == 1 && diffs[0].contains("/DpsMultiplier: Fail") =>
            {
                prelude.push(label);
            }
            Outcome::Undecodable(err) => failures.push(format!("{label}: {err}")),
            Outcome::Failed(diffs) => failures.push(format!("{label}: {}", diffs.join("; "))),
        }
    }
    println!(
        "offence.damage_effects: {passed} passed, {} blocked by prelude DPS mods; {} fixtures \
         blocked by sourceSlot",
        prelude.len(),
        source_slot.len()
    );
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    prelude.sort();
    assert_eq!(prelude, BLOCKED_BY_PRELUDE_DPS_MOD);
    assert_eq!(source_slot, BLOCKED_BY_SOURCE_SLOT);
    assert_eq!(passed, 56);
}
