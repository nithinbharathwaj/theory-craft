//! The base-defence stage on hand-built ModDbs (design note 0004 §7). The slice goldens check it
//! on real builds (`tc-crosscheck`'s `m1_slices` test).

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use tc_core::RequestBudget;
use tc_core::budget::{BudgetLimits, Counter};
use tc_core::canon::{self, CanonKey, CanonValue};
use tc_core::model::Modifier;
use tc_engine::perform::{BaseDefences, Resistances};
use tc_engine::{CalcError, OutStat, State};

use common::DATA;
use common::stage::{PLAYER, modifier, number, run_in, stats, unsupported};

const DEFENCES: [OutStat; 4] = [
    OutStat::Armour,
    OutStat::Evasion,
    OutStat::EnergyShield,
    OutStat::Ward,
];

fn run(mods: Vec<Modifier>) -> State {
    common::stage::run(&[&BaseDefences::new()], mods)
}

fn flag(name: &str) -> Modifier {
    modifier(name, "FLAG", "true", "")
}

/// The player's mods named `name`, in canon.
fn mods(state: &State, name: &str) -> Option<String> {
    let field = |value: &CanonValue, key: &str| match value {
        CanonValue::Object(fields) => fields.get(&CanonKey::Str(key.into())).cloned(),
        _ => None,
    };
    let snapshot = state.mods_snapshot(PLAYER).unwrap();
    let CanonValue::Array(layers) = field(&snapshot, "layers").unwrap() else {
        panic!("{snapshot:?}");
    };
    let mods = field(&layers[0], "mods").unwrap();
    field(&mods, name).map(|list| canon::encode(&list))
}

#[test]
fn defences_scale_their_base_round_and_derive_the_evasion_ratings() {
    let state = run(vec![
        number("Armour", "BASE", 100.0),
        number("ArmourAndEvasion", "INC", 10.0),
        number("Defences", "MORE", 10.0),
        number("ArmourTotal", "BASE", 7.0),
        number("Evasion", "BASE", 50.0),
        number("MeleeEvasion", "INC", 50.0),
        number("EnergyShield", "BASE", 40.0),
        number("EnergyShield", "INC", 10.0),
    ]);
    assert_eq!(
        stats(&state, DEFENCES),
        [Some(128.0), Some(61.0), Some(48.0), Some(0.0)],
        "100 × 1.1 × 1.1 + 7, 50 × 1.1 × 1.1 and 40 × 1.1 × 1.1, rounded"
    );
    let derived = stats(
        &state,
        [
            OutStat::MaximumEnergyShield,
            OutStat::MeleeEvasion,
            OutStat::ProjectileEvasion,
            OutStat::LowestOfArmourAndEvasion,
            OutStat::EnergyShieldRecoveryCap,
            OutStat::ArmourDefense,
            OutStat::RawArmourDefense,
            OutStat::GearArmour,
        ],
    );
    let expected = [48.0, 92.0, 61.0, 61.0, 48.0, 0.0];
    assert_eq!(derived[..6], expected.map(Some));
    assert_eq!(derived[6..], [None, Some(0.0)]);
    assert_eq!(state.stats(PLAYER).unwrap().flag(OutStat::CappingES), None);
    assert!(unsupported(&state).is_empty());
}

#[test]
fn conversion_over_one_hundred_percent_keeps_its_unscaled_rates() {
    let state = run(vec![
        number("Armour", "BASE", 100.0),
        number("ArmourConvertToEvasion", "BASE", 80.0),
        number("ArmourConvertToEnergyShield", "BASE", 80.0),
    ]);
    assert_eq!(
        stats(&state, DEFENCES),
        [Some(0.0), Some(80.0), Some(80.0), Some(0.0)]
    );
}

#[test]
fn conversion_adds_a_later_resources_share_after_an_earlier_one_keeps_its_own() {
    let state = run(vec![
        number("Armour", "BASE", 100.0),
        number("ArmourConvertToEvasion", "BASE", 50.0),
        number("Evasion", "BASE", 10.0),
        number("EvasionGainAsArmour", "BASE", 100.0),
    ]);
    assert_eq!(
        stats(&state, DEFENCES),
        [Some(110.0), Some(60.0), Some(0.0), Some(0.0)],
        "armour keeps 50 and gains 60; evasion is 10 + 50"
    );
}

#[test]
fn conversion_from_life_rounds_its_share_and_into_life_is_reported() {
    let state = run(vec![
        number("Life", "BASE", 110.0),
        number("LifeConvertToEnergyShield", "BASE", 5.0),
        number("EnergyShield", "INC", 100.0),
    ]);
    assert_eq!(
        stats(&state, [OutStat::EnergyShield]),
        [Some(12.0)],
        "5.5 rounds to 6 before it doubles"
    );
    assert_eq!(
        mods(&state, "ExtraLife").unwrap(),
        r#"[{"flags":0,"keywordFlags":0,"name":"ExtraLife","source":"Conversion","type":"BASE","value":0}]"#
    );
    assert!(unsupported(&state).is_empty());

    let state = run(vec![
        number("Armour", "BASE", 100.0),
        number("ArmourGainAsLife", "BASE", 10.0),
    ]);
    assert!(mods(&state, "ExtraLife").unwrap().contains(r#""value":10"#));
    assert_eq!(unsupported(&state), ["defence.pool_conversion"]);
}

#[test]
fn energy_shield_override_and_cannot_have_es_set_the_maximum_and_current() {
    let state = run(vec![
        number("EnergyShield", "BASE", 40.0),
        number("EnergyShield", "OVERRIDE", 15.0),
        flag("CannotHaveES"),
    ]);
    let es = stats(
        &state,
        [
            OutStat::MaximumEnergyShield,
            OutStat::EnergyShield,
            OutStat::EnergyShieldRecoveryCap,
        ],
    );
    assert_eq!(es, [Some(15.0), Some(0.0), Some(0.0)]);
}

#[test]
fn armour_defense_above_zero_writes_the_raw_armour_defense() {
    let state = run(vec![number("ArmourDefense", "MAX", 50.0)]);
    let defense = stats(&state, [OutStat::ArmourDefense, OutStat::RawArmourDefense]);
    assert_eq!(defense, [Some(0.5), Some(150.0)]);
}

#[test]
fn recovery_cap_is_the_lower_defence_below_energy_shield() {
    let cases = [
        (
            "armour cap",
            vec![flag("ArmourESRecoveryCap")],
            Some(true),
            10.0,
        ),
        (
            "evasion cap",
            vec![flag("EvasionESRecoveryCap")],
            Some(true),
            20.0,
        ),
        (
            "both caps",
            vec![flag("ArmourESRecoveryCap"), flag("EvasionESRecoveryCap")],
            Some(true),
            10.0,
        ),
        ("no cap", vec![], None, 50.0),
    ];
    for (name, flags, capping, cap) in cases {
        let mut mods = vec![
            number("Armour", "BASE", 10.0),
            number("Evasion", "BASE", 20.0),
            number("EnergyShield", "BASE", 50.0),
        ];
        mods.extend(flags);
        let state = run(mods);
        let flag = state.stats(PLAYER).unwrap().flag(OutStat::CappingES);
        assert_eq!(flag, capping, "{name}");
        let got = stats(&state, [OutStat::EnergyShieldRecoveryCap]);
        assert_eq!(got, [Some(cap)], "{name}");
    }
}

#[test]
fn resistance_scaled_flag_increases_the_defence_by_the_resistance() {
    let stages = [
        &Resistances::new(&DATA) as &dyn tc_engine::Stage,
        &BaseDefences::new(),
    ];
    let mut scaled = modifier("ArmourIncreasedByUncappedFireRes", "FLAG", "true", "");
    scaled.source = Some(tc_core::model::Source::new("Tree:1"));
    let state = common::stage::run(
        &stages,
        vec![
            scaled,
            number("FireResist", "BASE", 50.0),
            number("Armour", "BASE", 100.0),
        ],
    );
    assert_eq!(stats(&state, [OutStat::Armour]), [Some(150.0)]);
    assert!(
        mods(&state, "Armour")
            .unwrap()
            .contains(r#""source":"Tree:1""#)
    );
}

#[test]
fn unmodelled_mechanics_are_reported() {
    let cases = [
        (
            flag("ManaRegenAppliesToEnergyShieldRecharge"),
            "defence.recharge_conversion",
        ),
        (flag("EnergyShieldToWard"), "defence.energy_shield_to_ward"),
        (
            modifier(
                "Evasion",
                "INC",
                "10",
                r##""#1":{"type":"Multiplier","var":"EmpoweringWarcryCount"},"##,
            ),
            "perform.charges_misc_buffs",
        ),
    ];
    for (modifier, mechanic) in cases {
        assert_eq!(unsupported(&run(vec![modifier])), [mechanic]);
    }
}

#[test]
fn budget_is_charged_before_any_defence_is_written() {
    let stage = BaseDefences::new();
    let budget = &mut RequestBudget::new(BudgetLimits::default().with(Counter::Iterations, 0));
    let (state, result) = run_in(&[&stage], vec![], budget);
    assert!(
        matches!(&result, Err(CalcError::BudgetExceeded(e)) if e.counter == Counter::Iterations),
        "{result:?}"
    );
    assert_eq!(stats(&state, [OutStat::Armour]), [None]);
}
