//! The action and movement speed stage on hand-built ModDbs, and against every L4 golden.

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic)]

mod common;

use std::fs;

use tc_build::{Build, Limits};
use tc_core::RequestBudget;
use tc_core::canon::{CanonKey, CanonValue};
use tc_core::model::{Modifier, VarId};
use tc_engine::perform::{
    ArmourItems, Attributes, BaseDefences, Block, Charges, KeystoneMerge, Keystones, MiscBuffs,
    Mitigation, PerformStages, Pools, Resistances, SpeedMods,
};
use tc_engine::{
    ActorRef, CalcError, InvocationId, OutFamily, OutStat, Stage, StageCtx, StageId, State,
    calculate_with,
};

use common::DATA;
use common::stage::{modifier, number, stats, unsupported};
use common::traced::golden;

const SPEEDS: [OutStat; 3] = [
    OutStat::ActionSpeedMod,
    OutStat::MovementSpeedMod,
    OutStat::EffectiveMovementSpeedMod,
];

fn run(mods: Vec<Modifier>) -> State {
    common::stage::run(&[&SpeedMods::new(&DATA)], mods)
}

/// A stage that sets the player's `Combat` condition, as the config does.
struct InCombat;

impl Stage for InCombat {
    fn id(&self) -> StageId {
        StageId::new("combat")
    }

    fn writes(&self) -> &'static [OutFamily] {
        &[]
    }

    fn run(&self, ctx: &mut StageCtx<'_>, _: &InvocationId) -> Result<(), CalcError> {
        ctx.set_condition(ActorRef::Player, VarId::from_pob("Combat"), true)
    }
}

fn flag(name: &str) -> Modifier {
    modifier(name, "FLAG", "true", "")
}

#[test]
fn speed_mods_without_mods_are_one() {
    let state = run(vec![]);
    assert_eq!(stats(&state, SPEEDS), [Some(1.0); 3]);
    assert_eq!(unsupported(&state), Vec::<&str>::new());
}

#[test]
fn action_speed_caps_temporal_chains_and_scales_movement_into_the_effective_speed() {
    let state = run(vec![
        number("ActionSpeed", "INC", -10.0),
        number("TemporalChainsActionSpeed", "INC", -100.0),
        number("MovementSpeed", "BASE", 0.1),
        number("MovementSpeed", "INC", 10.0),
        number("MovementSpeed", "MORE", 10.0),
    ]);
    assert_eq!(
        stats(&state, SPEEDS),
        [Some(1.0 + -85.0 / 100.0), Some(1.331), Some(0.2)],
        "1 + (max(-75, -100) - 10) / 100; 1.1 × 1.1 × 1.1 to 3 places; 1.331 × 0.15 to 3 places"
    );
}

#[test]
fn action_speed_unaffected_by_slows_counts_only_positive_increases() {
    let state = run(vec![
        flag("UnaffectedBySlows"),
        number("ActionSpeed", "INC", -30.0),
        number("ActionSpeed", "INC", 5.0),
        number("TemporalChainsActionSpeed", "INC", -50.0),
    ]);
    assert_eq!(stats(&state, SPEEDS)[0], Some(1.05));
}

#[test]
fn action_speed_is_floored_by_the_minimum_and_capped_by_the_maximum_reduction() {
    let floored = run(vec![
        number("ActionSpeed", "INC", -50.0),
        number("MinimumActionSpeed", "MAX", 70.0),
    ]);
    assert_eq!(stats(&floored, SPEEDS)[0], Some(0.7));
    let capped = run(vec![
        number("ActionSpeed", "INC", 20.0),
        number("MaximumActionSpeedReduction", "MAX", 10.0),
    ]);
    assert_eq!(stats(&capped, SPEEDS)[0], Some(0.9));
}

#[test]
fn movement_speed_override_wins_and_cannot_be_below_base_floors_at_one() {
    let overridden = run(vec![
        number("MovementSpeed", "OVERRIDE", 2.0),
        number("MovementSpeed", "INC", 50.0),
    ]);
    assert_eq!(stats(&overridden, SPEEDS)[1], Some(2.0));
    let floored = run(vec![
        flag("MovementSpeedCannotBeBelowBase"),
        number("MovementSpeed", "INC", -50.0),
    ]);
    assert_eq!(stats(&floored, SPEEDS)[1], Some(1.0));
    let both = run(vec![
        number("MovementSpeed", "OVERRIDE", 0.5),
        flag("MovementSpeedCannotBeBelowBase"),
        flag("MovementSpeedEqualHighestLinkedPlayers"),
    ]);
    assert_eq!(
        stats(&both, SPEEDS)[1],
        Some(1.0),
        "the floor applies to an override"
    );
    assert_eq!(
        unsupported(&both),
        Vec::<&str>::new(),
        "an override never reads the party"
    );
}

#[test]
fn a_flag_granted_speed_buff_in_combat_reports_charges_misc_buffs() {
    for name in [
        "Onslaught",
        "Adrenaline",
        "HerEmbrace",
        "Elusive",
        "Chill",
        "Freeze",
    ] {
        let state = common::stage::run(&[&InCombat, &SpeedMods::new(&DATA)], vec![flag(name)]);
        assert_eq!(
            unsupported(&state),
            ["perform.charges_misc_buffs"],
            "{name}"
        );
        let out_of_combat = run(vec![flag(name)]);
        assert_eq!(unsupported(&out_of_combat), Vec::<&str>::new(), "{name}");
    }
}

#[test]
fn movement_speed_equal_to_linked_players_reports_party() {
    let state = run(vec![flag("MovementSpeedEqualHighestLinkedPlayers")]);
    assert_eq!(unsupported(&state), ["party"]);
    assert_eq!(stats(&state, SPEEDS)[1], Some(1.0));
}

#[test]
fn speed_mods_match_every_l4_golden_after_the_perform_stages() {
    let (attributes, pools) = (Attributes::new(&DATA), Pools::new(&DATA));
    let (resistances, block) = (Resistances::new(&DATA), Block::new(&DATA));
    let (base_defences, mitigation) = (BaseDefences::new(), Mitigation::new(&DATA));
    let speed = SpeedMods::new(&DATA);
    let keystones = Keystones::new(&DATA, DATA.oracle(), KeystoneMerge::Start);
    let after_buffs = Keystones::new(&DATA, DATA.oracle(), KeystoneMerge::AfterBuffs);
    let (charges, misc_buffs) = (Charges::new(), MiscBuffs::new());
    let mut checked = 0;
    for entry in fs::read_dir(golden()).unwrap() {
        let dir = entry.unwrap().path();
        let xml = fs::read(dir.join("build.xml")).unwrap();
        let golden = fs::read(dir.join("golden.json")).unwrap();
        let golden: serde_json::Value = serde_json::from_slice(&golden).unwrap();
        let budget = &mut RequestBudget::default();
        let build = Build::from_xml(&xml, &Limits::default(), budget).unwrap();
        let perform = PerformStages {
            keystones: &keystones,
            attributes: &attributes,
            keystones_after_buffs: &after_buffs,
            charges: &charges,
            misc_buffs: &misc_buffs,
            pools: &pools,
            armour_items: &ArmourItems,
            resistances: &resistances,
            block: &block,
            base_defences: &base_defences,
            mitigation: &mitigation,
            speed: &speed,
        };
        let calculation = calculate_with(&build, &DATA, DATA.oracle(), perform, budget).unwrap();
        for stat in SPEEDS {
            let name = stat.pob_name();
            let want = &golden["actors"]["player"]["output"][format!("/{name}")];
            let got = match calculation.output() {
                CanonValue::Object(output) => output.get(&CanonKey::Str(name.into())),
                _ => None,
            };
            let got = match got {
                Some(CanonValue::Number(got)) => *got,
                other => panic!("{}: {name} is {other:?}", dir.display()),
            };
            assert_eq!(Some(got), want.as_f64(), "{}: {name}", dir.display());
        }
        checked += 1;
    }
    assert!(checked > 100, "{checked} fixtures");
}
