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
use tc_engine::{ArmourPiece, ArmourSlot, CalcError, OutStat, State};

use common::DATA;
use common::stage::{PLAYER, modifier, number, run_armoured_in, run_in, stats, unsupported};

const DEFENCES: [OutStat; 4] = [
    OutStat::Armour,
    OutStat::Evasion,
    OutStat::EnergyShield,
    OutStat::Ward,
];

fn run(mods: Vec<Modifier>) -> State {
    common::stage::run(&[&BaseDefences::new()], mods)
}

const GEAR: [OutStat; 4] = [
    OutStat::GearArmour,
    OutStat::GearEvasion,
    OutStat::GearEnergyShield,
    OutStat::GearWard,
];

fn run_armoured(mods: Vec<Modifier>, armour: &[(ArmourSlot, ArmourPiece)]) -> State {
    let stage = BaseDefences::new();
    let (state, result) = run_armoured_in(&[&stage], mods, armour, &mut RequestBudget::default());
    result.unwrap();
    state
}

fn piece(armour: f64, evasion: f64, energy_shield: f64, ward: f64) -> ArmourPiece {
    ArmourPiece {
        armour,
        evasion,
        energy_shield,
        ward,
        block_chance: None,
    }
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
                r##""#1":{"type":"Multiplier","var":"FrenzyCharge"},"##,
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

#[test]
fn armour_slots_scale_by_their_own_slot_mods_and_add_up_as_the_gear_totals() {
    let helmet = r##""#1":{"slotName":"Helmet","type":"SlotName"},"##;
    let state = run_armoured(
        vec![
            number("Armour", "INC", 10.0),
            modifier("Armour", "INC", "50", helmet),
            number("Armour", "BASE", 20.0),
            number("EnergyShield", "BASE", 5.0),
        ],
        &[
            (ArmourSlot::BodyArmour, piece(50.0, 0.0, 12.0, 0.0)),
            (ArmourSlot::Helmet, piece(100.0, 0.0, 0.0, 0.0)),
        ],
    );
    assert_eq!(
        stats(&state, DEFENCES),
        [Some(237.0), Some(0.0), Some(17.0), Some(0.0)],
        "armour 100 × 1.6 + 50 × 1.1 + 20 × 1.1; the helmet's mod does not reach the global base"
    );
    assert_eq!(
        stats(&state, GEAR),
        [Some(150.0), Some(0.0), Some(12.0), Some(0.0)]
    );
}

#[test]
fn body_armour_rules_change_the_gear_totals_but_not_the_defences_except_doubled_ward() {
    let body = [(ArmourSlot::BodyArmour, piece(100.0, 40.0, 30.0, 10.0))];
    let to_ward = number("BodyArmourArmourEvasionToWardPercent", "BASE", 25.0);
    let cases = [
        (vec![], [100.0, 40.0, 30.0, 10.0], 10.0),
        (
            vec![flag("DoubleBodyArmourDefence"), flag("Unbreakable")],
            [400.0, 80.0, 60.0, 20.0],
            20.0,
        ),
        (
            vec![flag("Unbreakable"), flag("IronReflexes")],
            [200.0, 80.0, 30.0, 10.0],
            10.0,
        ),
        (
            vec![flag("ConvertBodyArmourArmourEvasionToWard"), to_ward],
            [75.0, 30.0, 30.0, 10.0],
            10.0,
        ),
        (
            vec![flag("ConvertArmourESToLife")],
            [100.0, 40.0, 0.0, 10.0],
            10.0,
        ),
    ];
    for (mods, gear, ward) in cases {
        let label = format!("{mods:?}");
        let state = run_armoured(mods, &body);
        assert_eq!(stats(&state, GEAR), gear.map(Some), "{label}");
        assert_eq!(
            stats(&state, DEFENCES),
            [Some(100.0), Some(40.0), Some(30.0), Some(ward)],
            "{label}"
        );
    }
}

#[test]
fn slot_conversion_reduces_the_slot_base_again_for_each_receiver() {
    let state = run_armoured(
        vec![
            number("ArmourConvertToEvasion", "BASE", 50.0),
            number("ArmourConvertToEnergyShield", "BASE", 20.0),
        ],
        &[(ArmourSlot::Helmet, piece(100.0, 0.0, 0.0, 0.0))],
    );
    assert_eq!(
        stats(&state, DEFENCES),
        [Some(9.0), Some(50.0), Some(6.0), Some(0.0)],
        "evasion takes 50 and leaves 30; energy shield takes 20% of 30 and leaves 9"
    );
    assert_eq!(stats(&state, [OutStat::GearArmour]), [Some(100.0)]);
}
