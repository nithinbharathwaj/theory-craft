//! The resistance stage on hand-built ModDbs (design note 0004 §7). The slice goldens check it
//! on real builds (`tc-crosscheck`'s `m1_slices` test).

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use tc_core::RequestBudget;
use tc_core::budget::{BudgetLimits, Counter};
use tc_core::model::{ModFlags, Modifier};
use tc_engine::perform::Resistances;
use tc_engine::{CalcError, OutStat, State};

use common::DATA;
use common::stage::{modifier, number, run_in, stats, unsupported};

fn run(mods: Vec<Modifier>) -> State {
    common::stage::run(&[&Resistances::new(&DATA)], mods)
}

fn fire(state: &State) -> [Option<f64>; 6] {
    stats(
        state,
        [
            OutStat::FireResist,
            OutStat::FireResistTotal,
            OutStat::FireResistOverCap,
            OutStat::FireResistOver75,
            OutStat::MissingFireResist,
            OutStat::FireResistOverTime,
        ],
    )
}

#[test]
fn resistance_truncates_the_total_and_caps_it_at_the_maximum() {
    let state = run(vec![
        number("FireResist", "BASE", 80.5),
        number("ElementalResist", "BASE", 10.0),
        number("FireResistMax", "BASE", 75.0),
        number("ElementalResistMax", "BASE", 1.0),
        number("ChaosResist", "BASE", -30.5),
        number("ChaosResistMax", "BASE", 75.0),
    ]);
    let total = [
        Some(76.0),
        Some(90.0),
        Some(14.0),
        Some(1.0),
        Some(0.0),
        Some(76.0),
    ];
    assert_eq!(fire(&state), total);
    let chaos = stats(
        &state,
        [
            OutStat::ChaosResist,
            OutStat::ChaosResistTotal,
            OutStat::MissingChaosResist,
            OutStat::PhysicalResist,
        ],
    );
    assert_eq!(chaos, [Some(-30.0), Some(-30.0), Some(105.0), Some(0.0)]);
    assert!(unsupported(&state).is_empty());
}

#[test]
fn resistance_floors_the_modifier_at_zero_and_the_maximum_at_the_data_cap() {
    let state = run(vec![
        number("ColdResist", "BASE", 50.0),
        number("ColdResist", "INC", -200.0),
        number("ColdResistMax", "BASE", 120.0),
        number("LightningResist", "BASE", -500.0),
    ]);
    let cold = stats(&state, [OutStat::ColdResist, OutStat::MissingColdResist]);
    assert_eq!(cold, [Some(0.0), Some(90.0)]);
    let lightning = stats(&state, [OutStat::LightningResist]);
    assert_eq!(lightning, [Some(-200.0)]);
}

#[test]
fn resistance_over_time_adds_damage_over_time_mods_unless_overridden() {
    let mut dot = number("FireResist", "BASE", 10.0);
    dot.flags = ModFlags::DOT;
    let state = run(vec![
        number("FireResist", "BASE", 20.0),
        dot.clone(),
        number("FireResistMax", "BASE", 75.0),
    ]);
    assert_eq!(fire(&state)[5], Some(30.0));
    assert_eq!(fire(&state)[1], Some(20.0));

    let state = run(vec![
        number("FireResist", "OVERRIDE", 33.0),
        dot,
        number("FireResistMax", "BASE", 75.0),
    ]);
    assert_eq!(fire(&state)[1], Some(33.0));
    assert_eq!(fire(&state)[5], Some(33.0));
}

#[test]
fn totem_resistance_reads_the_totem_mods_only() {
    let state = run(vec![
        number("TotemFireResist", "BASE", 50.0),
        number("TotemElementalResist", "BASE", 30.0),
        number("TotemFireResistMax", "BASE", 70.0),
        number("TotemElementalResistMax", "BASE", 5.0),
        number("FireResist", "BASE", 5.0),
    ]);
    let totem = stats(
        &state,
        [
            OutStat::TotemFireResist,
            OutStat::TotemFireResistTotal,
            OutStat::TotemFireResistOverCap,
            OutStat::MissingTotemFireResist,
        ],
    );
    assert_eq!(totem, [Some(75.0), Some(80.0), Some(5.0), Some(0.0)]);
}

#[test]
fn resistance_total_is_written_before_the_maximum_reads_it() {
    let per_total = r##""#1":{"type":"PerStat","stat":"FireResistTotal","div":10},"##;
    let state = run(vec![
        number("FireResist", "BASE", 50.0),
        number("FireResistMax", "BASE", 75.0),
        modifier("FireResistMax", "BASE", "1", per_total),
    ]);
    assert_eq!(fire(&state)[4], Some(30.0), "maximum 80, resistance 50");
}

#[test]
fn maximum_adds_the_block_maximum_under_max_block_chance_mods_apply_max_resist() {
    let mods = |flag: Option<Modifier>| {
        let mut mods = vec![
            number("FireResist", "BASE", 100.0),
            number("FireResistMax", "BASE", 75.0),
            number("BlockChanceMax", "BASE", 5.0),
        ];
        mods.extend(flag);
        mods
    };
    assert_eq!(fire(&run(mods(None)))[0], Some(75.0));
    let with_flag = mods(Some(modifier(
        "MaxBlockChanceModsApplyMaxResist",
        "FLAG",
        "true",
        "",
    )));
    assert_eq!(fire(&run(with_flag))[0], Some(80.0));
}

#[test]
fn melding_sets_every_elemental_maximum_to_the_highest() {
    let state = run(vec![
        modifier("ElementalResistMaxIsHighestResistMax", "FLAG", "true", ""),
        number("ElementalResistMax", "BASE", 75.0),
        number("ColdResistMax", "BASE", 5.0),
        number("ChaosResistMax", "BASE", 85.0),
        number("FireResist", "BASE", 100.0),
        number("ChaosResist", "BASE", 100.0),
    ]);
    let maxima = stats(&state, [OutStat::FireResist, OutStat::ChaosResist]);
    assert_eq!(maxima, [Some(80.0), Some(85.0)]);
}

#[test]
fn resistance_conversion_is_reported_once() {
    let state = run(vec![
        number("FireResConvertToCold", "BASE", 50.0),
        number("ColdMaxResConvertToLightning", "BASE", 50.0),
    ]);
    assert_eq!(unsupported(&state), ["defence.resist_conversion"]);
}

#[test]
fn resistance_mod_reading_an_unmodelled_var_is_reported() {
    let affected = r##""#1":{"type":"Condition","var":"AffectedByArcaneSurge"},"##;
    let state = run(vec![modifier("ColdResist", "BASE", "1", affected)]);
    assert_eq!(unsupported(&state), ["perform.charges_misc_buffs"]);
}

#[test]
fn override_that_is_not_a_number_is_an_error() {
    let stage = Resistances::new(&DATA);
    let mods = vec![modifier("FireResist", "OVERRIDE", r#""high""#, "")];
    let (_, result) = run_in(&[&stage], mods, &mut RequestBudget::default());
    assert!(
        matches!(
            result,
            Err(CalcError::NotANumber {
                stat: "FireResist",
                ..
            })
        ),
        "{result:?}"
    );
}

#[test]
fn budget_is_charged_before_any_resistance_is_written() {
    let stage = Resistances::new(&DATA);
    let budget = &mut RequestBudget::new(BudgetLimits::default().with(Counter::Iterations, 0));
    let (state, result) = run_in(&[&stage], vec![], budget);
    assert!(
        matches!(&result, Err(CalcError::BudgetExceeded(e)) if e.counter == Counter::Iterations),
        "{result:?}"
    );
    assert_eq!(stats(&state, [OutStat::PhysicalResist]), [None]);
}
