//! The charge stage on hand-built ModDbs.

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use std::num::NonZeroU32;

use tc_core::RequestBudget;
use tc_core::canon::{self, CanonKey, CanonValue};
use tc_core::model::{Modifier, Source, VarId};
use tc_engine::OutStat::{self, *};
use tc_engine::perform::Charges;
use tc_engine::{CalcError, InvocationId, PassKind, Stage, StageCtx, State};

use common::stage::{PLAYER, modifier, number, run_in, stats, unsupported};

fn run(mods: Vec<Modifier>) -> State {
    common::stage::run(&[&Charges::new()], mods)
}

fn flag(name: &str) -> Modifier {
    modifier(name, "FLAG", "true", "")
}

fn base_maxima() -> Vec<Modifier> {
    vec![
        number("PowerChargesMax", "BASE", 3.0),
        number("FrenzyChargesMax", "BASE", 3.0),
        number("EnduranceChargesMax", "BASE", 3.0),
    ]
}

fn with_base(mods: impl IntoIterator<Item = Modifier>) -> Vec<Modifier> {
    let mut all = base_maxima();
    all.extend(mods);
    all
}

fn multipliers<const N: usize>(state: &mut State, vars: [&str; N]) -> [f64; N] {
    let stage = Charges::new();
    let invocation = InvocationId {
        stage: stage.id(),
        actor: PLAYER,
        skill: None,
        hand: None,
        pass: PassKind::Main,
        occurrence: NonZeroU32::MIN,
    };
    let budget = &mut RequestBudget::default();
    let mut ctx = StageCtx::new(state, budget, &stage, &invocation);
    let store = ctx.state().mod_db(PLAYER).unwrap();
    let held: Vec<(VarId, f64)> = ctx
        .query(|world, _| {
            Ok(world
                .multipliers(store)?
                .map(|(var, value)| (*var, value))
                .collect())
        })
        .unwrap();
    vars.map(|var| {
        let var = VarId::from_pob(var);
        held.iter()
            .find(|(held, _)| *held == var)
            .map(|(_, value)| *value)
            .unwrap()
    })
}

fn mods(state: &State, name: &str) -> String {
    let field = |value: &CanonValue, key: &str| match value {
        CanonValue::Object(fields) => fields.get(&CanonKey::Str(key.into())).cloned(),
        _ => None,
    };
    let snapshot = state.mods_snapshot(PLAYER).unwrap();
    let CanonValue::Array(layers) = field(&snapshot, "layers").unwrap() else {
        panic!("{snapshot:?}");
    };
    let mods = field(&layers[0], "mods").unwrap();
    canon::encode(&field(&mods, name).unwrap())
}

fn got<const N: usize>(state: &State, wanted: [OutStat; N]) -> [f64; N] {
    stats(state, wanted).map(Option::unwrap)
}

const MAIN_CHARGES: [OutStat; 3] = [PowerCharges, FrenzyCharges, EnduranceCharges];

#[test]
fn charges_unused_are_their_minimum_and_durations_floor_the_scaled_base() {
    let mut state = run(with_base([
        number("ChargeDuration", "BASE", 15.0),
        number("PowerChargesDuration", "INC", 10.0),
        number("ChargeDuration", "MORE", 10.0),
        number("FrenzyChargesMin", "BASE", 1.0),
        number("InspirationChargesMax", "BASE", 5.0),
        number("BloodChargesMax", "BASE", 5.0),
    ]));
    let limits = got(
        &state,
        [
            PowerChargesMax,
            PowerChargesDuration,
            FrenzyChargesMin,
            FrenzyChargesDuration,
        ],
    );
    assert_eq!(limits, [3.0, 18.0, 1.0, 16.0]);
    assert_eq!(got(&state, MAIN_CHARGES), [0.0, 1.0, 0.0]);
    let others = got(
        &state,
        [
            InspirationCharges,
            BloodCharges,
            RemovableFrenzyCharges,
            TotalCharges,
            GhostShrouds,
        ],
    );
    assert_eq!(others, [5.0, 5.0, 0.0, 1.0, 0.0]);
    let held = multipliers(
        &mut state,
        [
            "FrenzyCharge",
            "PowerChargeMax",
            "InspirationCharge",
            "TotalCharges",
        ],
    );
    assert_eq!(held, [1.0, 3.0, 5.0, 1.0]);
    assert!(unsupported(&state).is_empty());
}

#[test]
fn charges_used_are_their_override_or_maximum_and_count_as_removable() {
    let mut state = run(with_base([
        flag("Condition:UsePowerCharges"),
        number("PowerCharges", "OVERRIDE", 2.0),
        flag("Condition:UseFrenzyCharges"),
        flag("Condition:UseEnduranceCharges"),
        number("EnduranceChargesMin", "BASE", 1.0),
    ]));
    assert_eq!(got(&state, MAIN_CHARGES), [2.0, 3.0, 3.0]);
    let removable = got(
        &state,
        [
            RemovablePowerCharges,
            RemovableFrenzyCharges,
            RemovableEnduranceCharges,
            TotalCharges,
            RemovableTotalCharges,
        ],
    );
    assert_eq!(removable, [2.0, 3.0, 2.0, 8.0, 7.0]);
    let held = multipliers(
        &mut state,
        [
            "PowerCharge",
            "RemovableEnduranceCharge",
            "RemovableTotalCharges",
        ],
    );
    assert_eq!(held, [2.0, 2.0, 7.0]);
}

#[test]
fn charges_minimum_above_maximum_gives_the_maximum_with_none_removable() {
    let state = run(with_base([
        number("PowerChargesMin", "BASE", 5.0),
        flag("Condition:UsePowerCharges"),
        number("PowerCharges", "OVERRIDE", 1.0),
    ]));
    let power = got(
        &state,
        [PowerChargesMin, PowerCharges, RemovablePowerCharges],
    );
    assert_eq!(power, [5.0, 3.0, 0.0]);
}

#[test]
fn charges_minimum_is_maximum_flag_raises_the_minimum_and_the_charges() {
    let state = run(with_base([flag(
        "MinimumFrenzyChargesIsMaximumFrenzyCharges",
    )]));
    let frenzy = got(&state, [FrenzyChargesMin, FrenzyCharges]);
    assert_eq!(frenzy, [3.0, 3.0]);
}

#[test]
fn charges_have_maximum_flag_sets_the_charges_but_not_the_removable_count() {
    let mut state = run(with_base([flag("HaveMaximumEnduranceCharges")]));
    let endurance = got(
        &state,
        [EnduranceCharges, RemovableEnduranceCharges, TotalCharges],
    );
    assert_eq!(endurance, [3.0, 0.0, 3.0]);
    assert_eq!(multipliers(&mut state, ["EnduranceCharge"]), [3.0]);
}

#[test]
fn charges_linked_maxima_follow_the_power_maximum_through_an_added_override() {
    let mut linked = with_base([
        number("PowerChargesMax", "BASE", 2.0),
        flag("MaximumFrenzyChargesIsMaximumPowerCharges"),
        flag("MaximumEnduranceChargesIsMaximumFrenzyCharges"),
    ]);
    for modifier in &mut linked[3..] {
        modifier.source = Some(Source::new("Tree:1"));
    }
    let state = run(linked);
    let maxima = got(&state, [FrenzyChargesMax, EnduranceChargesMax]);
    assert_eq!(maxima, [5.0, 5.0]);
    let added = r#"{"flags":0,"keywordFlags":0,"name":"EnduranceChargesMax","source":"Tree:1","type":"OVERRIDE","value":5}"#;
    assert!(mods(&state, "EnduranceChargesMax").contains(added));
}

#[test]
fn charges_linked_maximum_keeps_an_override_from_the_flags_source_category() {
    let mut given = with_base([
        flag("MaximumFrenzyChargesIsMaximumPowerCharges"),
        number("FrenzyChargesMax", "OVERRIDE", 1.0),
    ]);
    given[3].source = Some(Source::new("Item:1:Ring"));
    given[4].source = Some(Source::new("Item:2:Amulet"));
    let state = run(given);
    assert_eq!(got(&state, [FrenzyChargesMax]), [1.0]);
    let overrides = mods(&state, "FrenzyChargesMax").matches("OVERRIDE").count();
    assert_eq!(overrides, 1);
}

#[test]
fn charges_maximum_override_below_zero_clamps_only_for_endurance() {
    let state = run(with_base([
        number("PowerChargesMax", "OVERRIDE", -1.0),
        number("EnduranceChargesMax", "OVERRIDE", -1.0),
        number("FrenzyChargesMax", "BASE", -10.0),
    ]));
    let maxima = got(
        &state,
        [PowerChargesMax, FrenzyChargesMax, EnduranceChargesMax],
    );
    assert_eq!(maxima, [-1.0, 0.0, 0.0]);
}

#[test]
fn charges_converted_to_their_alternate_take_its_limits_and_leave_none() {
    let mut state = run(with_base([
        flag("Condition:UsePowerCharges"),
        flag("PowerChargesConvertToAbsorptionCharges"),
        flag("MaximumPowerChargesEqualsMaximumAbsorptionCharges"),
        flag("MinimumPowerChargesEqualsMinimumAbsorptionCharges"),
        number("PowerChargesMin", "BASE", 1.0),
    ]));
    let absorption = got(
        &state,
        [
            AbsorptionChargesMin,
            AbsorptionChargesMax,
            AbsorptionCharges,
            PowerCharges,
            RemovablePowerCharges,
        ],
    );
    assert_eq!(absorption, [1.0, 3.0, 3.0, 0.0, 0.0]);
    assert_eq!(multipliers(&mut state, ["AbsorptionCharge"]), [3.0]);
}

#[test]
fn charges_of_other_kinds_follow_their_flags_and_caps() {
    let state = run(vec![
        number("SiphoningChargesMax", "BASE", 4.0),
        flag("UseSiphoningCharges"),
        flag("UseGhostShrouds"),
        number("SpiritChargesMax", "BASE", 1.0),
        number("SpiritCharges", "OVERRIDE", 2.0),
        number("CrabBarriersMax", "BASE", 2.0),
        number("ChallengerChargesMax", "BASE", 2.0),
    ]);
    let others = got(
        &state,
        [
            SiphoningCharges,
            GhostShrouds,
            SpiritCharges,
            CrabBarriers,
            ChallengerCharges,
        ],
    );
    assert_eq!(others, [4.0, 3.0, 1.0, 2.0, 0.0]);
}

#[test]
fn charges_extra_consumable_power_charges_add_to_removable_and_are_reported() {
    let state = run(with_base([
        flag("Condition:UsePowerCharges"),
        number("Multiplier:ExtraConsumablePowerCharges", "BASE", 2.0),
    ]));
    let removable = got(&state, [RemovablePowerCharges]);
    assert_eq!(removable, [5.0]);
    assert_eq!(unsupported(&state), ["perform.main_skill_conditions"]);
}

#[test]
fn charges_extra_consumable_without_removable_charges_is_not_read() {
    let state = run(with_base([number(
        "Multiplier:ExtraConsumablePowerCharges",
        "BASE",
        2.0,
    )]));
    assert_eq!(got(&state, [RemovablePowerCharges]), [0.0]);
    assert!(unsupported(&state).is_empty());
}

#[test]
fn charges_override_that_is_not_a_number_is_an_error() {
    let stage = Charges::new();
    let mods = with_base([modifier("PowerChargesMax", "OVERRIDE", r#""many""#, "")]);
    let (_, result) = run_in(&[&stage], mods, &mut RequestBudget::default());
    assert!(
        matches!(
            result,
            Err(CalcError::NotANumber {
                stat: "PowerChargesMax",
                ..
            })
        ),
        "{result:?}"
    );
}
