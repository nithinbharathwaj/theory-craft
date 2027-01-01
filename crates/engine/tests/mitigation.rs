//! The mitigation stage on hand-built ModDbs. The slice goldens check it on real builds
//! (`tc-crosscheck`'s `m1_slices` test, slice `M5-06`).

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic)]

mod common;

use tc_core::RequestBudget;
use tc_core::budget::{BudgetLimits, Counter};
use tc_core::model::Modifier;
use tc_engine::perform::Mitigation;
use tc_engine::{CalcError, OutStat, State};

use common::DATA;
use common::stage::{PLAYER, modifier, mods, number, run, run_in, stats, unsupported};

fn run_mitigation(mods: Vec<Modifier>) -> State {
    run(&[&Mitigation::new(&DATA)], mods)
}

fn flag(name: &str) -> Modifier {
    modifier(name, "FLAG", "true", "")
}

const PHYSICAL: [OutStat; 3] = [
    OutStat::PhysicalDamageReductionMax,
    OutStat::BasePhysicalDamageReduction,
    OutStat::BasePhysicalDamageReductionWhenHit,
];
const LIGHTNING: [OutStat; 3] = [
    OutStat::LightningDamageReductionMax,
    OutStat::BaseLightningDamageReduction,
    OutStat::BaseLightningDamageReductionWhenHit,
];
const COLD: [OutStat; 3] = [
    OutStat::ColdDamageReductionMax,
    OutStat::BaseColdDamageReduction,
    OutStat::BaseColdDamageReductionWhenHit,
];
const FIRE: [OutStat; 3] = [
    OutStat::FireDamageReductionMax,
    OutStat::BaseFireDamageReduction,
    OutStat::BaseFireDamageReductionWhenHit,
];
const CHAOS: [OutStat; 3] = [
    OutStat::ChaosDamageReductionMax,
    OutStat::BaseChaosDamageReduction,
    OutStat::BaseChaosDamageReductionWhenHit,
];

#[test]
fn damage_reduction_without_mods_is_zero_under_the_data_cap() {
    let state = run_mitigation(vec![]);
    assert_eq!(stats(&state, [OutStat::DamageReductionMax]), [Some(90.0)]);
    for kind in [PHYSICAL, LIGHTNING, COLD, FIRE, CHAOS] {
        assert_eq!(stats(&state, kind), [Some(90.0), Some(0.0), Some(0.0)]);
    }
    assert_eq!(
        mods(&state, PLAYER, "ArmourAppliesToPhysicalDamageTaken").as_deref(),
        Some(
            r#"[{"flags":0,"keywordFlags":0,"name":"ArmourAppliesToPhysicalDamageTaken","type":"BASE","value":100}]"#
        )
    );
}

#[test]
fn damage_reduction_caps_each_type_at_its_maximum_within_the_global_maximum() {
    let state = run_mitigation(vec![
        number("DamageReductionMax", "MAX", 75.0),
        number("PhysicalDamageReduction", "BASE", 30.0),
        number("PhysicalDamageReductionWhenHit", "BASE", 10.0),
        number("ElementalDamageReduction", "BASE", 20.0),
        number("ColdDamageReductionMax", "MAX", 10.0),
        number("FireDamageReductionMax", "MAX", 95.0),
        number("FireDamageReduction", "BASE", 80.0),
        number("ChaosDamageReduction", "BASE", -5.0),
        number("ChaosDamageReductionWhenHit", "BASE", -3.0),
    ]);
    assert_eq!(stats(&state, [OutStat::DamageReductionMax]), [Some(75.0)]);
    assert_eq!(
        stats(&state, PHYSICAL),
        [Some(75.0), Some(30.0), Some(40.0)]
    );
    assert_eq!(
        stats(&state, LIGHTNING),
        [Some(75.0), Some(20.0), Some(20.0)],
        "the elemental reduction applies to each element"
    );
    assert_eq!(stats(&state, COLD), [Some(10.0), Some(10.0), Some(10.0)]);
    assert_eq!(
        stats(&state, FIRE),
        [Some(75.0), Some(75.0), Some(75.0)],
        "80 + 20 capped at the global maximum, which also caps the type's own"
    );
    assert_eq!(
        stats(&state, CHAOS),
        [Some(75.0), Some(0.0), Some(-3.0)],
        "the base reduction floors at 0, the reduction from hits does not"
    );
}

#[test]
fn recovery_on_block_sums_each_recovery_and_no_life_outside_leech() {
    let recovery = [
        OutStat::LifeOnBlock,
        OutStat::LifeOnSuppress,
        OutStat::ManaOnBlock,
        OutStat::WardOnBlock,
        OutStat::EnergyShieldOnBlock,
        OutStat::EnergyShieldOnSpellBlock,
        OutStat::EnergyShieldOnSuppress,
    ];
    let mods = || {
        let names = [
            "LifeOnBlock",
            "LifeOnSuppress",
            "ManaOnBlock",
            "WardOnBlock",
            "EnergyShieldOnBlock",
            "EnergyShieldOnSpellBlock",
            "EnergyShieldOnSuppress",
        ];
        (1..)
            .zip(names)
            .map(|(value, name)| number(name, "BASE", f64::from(value)))
    };
    let state = run_mitigation(mods().collect());
    assert_eq!(
        stats(&state, recovery),
        [1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0].map(Some)
    );
    let leech_only = mods().chain([flag("CannotRecoverLifeOutsideLeech")]);
    let state = run_mitigation(leech_only.collect());
    assert_eq!(
        stats(&state, recovery),
        [0.0, 0.0, 3.0, 4.0, 5.0, 6.0, 7.0].map(Some)
    );
}

#[test]
fn avoidance_caps_each_chance_and_flags_a_specific_type() {
    let chances = [
        OutStat::AvoidPhysicalDamageChance,
        OutStat::AvoidFireDamageChance,
        OutStat::AvoidProjectilesChance,
        OutStat::AvoidAllDamageFromHitsChance,
    ];
    let state = run_mitigation(vec![
        number("AvoidFireDamageChance", "BASE", 80.0),
        number("AvoidProjectilesChance", "BASE", 10.0),
        number("AvoidAllDamageFromHitsChance", "BASE", 90.0),
    ]);
    assert_eq!(
        stats(&state, chances),
        [Some(0.0), Some(75.0), Some(10.0), Some(75.0)]
    );
    let flag = |state: &State| {
        let stats = state.stats(PLAYER).unwrap();
        stats.flag(OutStat::SpecificTypeAvoidance)
    };
    assert_eq!(flag(&state), Some(true));
    let state = run_mitigation(vec![number("AvoidProjectilesChance", "BASE", 10.0)]);
    assert_eq!(
        flag(&state),
        Some(false),
        "projectiles are not a damage type"
    );
}

#[test]
fn mitigation_reports_a_read_mod_that_reads_an_unmodelled_condition() {
    let cursed = r##""#1":{"type":"Condition","var":"Cursed"},"##;
    let state = run_mitigation(vec![modifier("FireDamageReduction", "BASE", "10", cursed)]);
    assert_eq!(unsupported(&state), ["perform.charges_misc_buffs"]);
}

#[test]
fn mitigation_budget_is_charged_before_any_output_is_written() {
    let stage = Mitigation::new(&DATA);
    let budget = &mut RequestBudget::new(BudgetLimits::default().with(Counter::Iterations, 0));
    let (state, result) = run_in(&[&stage], vec![], budget);
    assert!(
        matches!(&result, Err(CalcError::BudgetExceeded(e)) if e.counter == Counter::Iterations),
        "{result:?}"
    );
    assert_eq!(stats(&state, [OutStat::DamageReductionMax]), [None]);
}
