//! The misc buff stage on hand-built ModDbs.

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use std::num::NonZeroU32;

use tc_core::RequestBudget;
use tc_core::model::{Modifier, VarId};
use tc_engine::OutStat::{self, *};
use tc_engine::perform::MiscBuffs;
use tc_engine::setup::new_state;
use tc_engine::{ActorRef, InvocationId, PassKind, Stage, StageCtx, State};

use common::DATA;
use common::stage::{PLAYER, modifier, mods, number, stats, unsupported};

const ENEMY: ActorRef = ActorRef::Enemy;

fn run_with(player: Vec<Modifier>, enemy: Vec<Modifier>, combat: bool) -> State {
    let mut state = new_state(&DATA, &mut RequestBudget::default()).unwrap();
    let stage = MiscBuffs::new();
    let invocation = InvocationId {
        stage: stage.id(),
        actor: PLAYER,
        skill: None,
        hand: None,
        pass: PassKind::Main,
        occurrence: NonZeroU32::MIN,
    };
    let budget = &mut RequestBudget::default();
    let mut ctx = StageCtx::new(&mut state, budget, &stage, &invocation);
    for (actor, given) in [(PLAYER, player), (ENEMY, enemy)] {
        for modifier in given {
            ctx.add_mod(actor, modifier).unwrap();
        }
    }
    let combat_var = VarId::from_pob("Combat");
    ctx.set_condition(PLAYER, combat_var, combat).unwrap();
    stage.run(&mut ctx, &invocation).unwrap();
    state
}

fn run(player: Vec<Modifier>) -> State {
    run_with(player, vec![], true)
}

fn flag(name: &str) -> Modifier {
    modifier(name, "FLAG", "true", "")
}

fn added(state: &State, actor: ActorRef, name: &str) -> Vec<String> {
    let Some(list) = mods(state, actor, name) else {
        return vec![];
    };
    let entries: Vec<serde_json::Value> = serde_json::from_str(&list).unwrap();
    let text = |entry: &serde_json::Value, key: &str| entry[key].to_string().replace('"', "");
    entries
        .iter()
        .map(|entry| {
            let flags = entry["flags"].as_u64().unwrap();
            let tag = entry
                .get("#1")
                .map_or(String::new(), |tag| format!(" {tag}"));
            let source = text(entry, "source");
            let (kind, value) = (text(entry, "type"), text(entry, "value"));
            format!("{kind} {value} {source} flags={flags}{tag}")
        })
        .collect()
}

fn condition(state: &State, var: &str) -> bool {
    state.condition(PLAYER, &VarId::from_pob(var)).unwrap()
}

fn got<const N: usize>(state: &State, wanted: [OutStat; N]) -> [Option<f64>; N] {
    stats(state, wanted)
}

#[test]
fn misc_buffs_out_of_combat_apply_only_the_enemy_modifiers() {
    let inner = r#"{"flags":0,"keywordFlags":0,"name":"FireResist","type":"BASE","value":-10}"#;
    let mut wrapper = modifier(
        "EnemyModifier",
        "LIST",
        &format!(r#"{{"mod":{inner}}}"#),
        "",
    );
    wrapper.source = Some(tc_core::model::Source::new("Tree:7"));
    let state = run_with(
        vec![wrapper, flag("Fortified"), flag("Onslaught")],
        vec![],
        false,
    );
    assert_eq!(got(&state, [FortificationStacks]), [None]);
    assert_eq!(added(&state, PLAYER, "Speed"), Vec::<String>::new());
    assert_eq!(
        added(&state, ENEMY, "FireResist"),
        ["BASE -10 Tree:7 flags=0"]
    );
}

#[test]
fn misc_buffs_fortification_at_maximum_reduces_hit_damage_and_counts_as_a_buff() {
    let state = run(vec![
        flag("Fortified"),
        number("MaximumFortification", "BASE", 20.0),
        number("BuffEffectOnSelf", "INC", 50.0),
    ]);
    assert_eq!(got(&state, [FortificationStacks]), [Some(20.0)]);
    let less = added(&state, PLAYER, "DamageTakenWhenHit");
    assert_eq!(less, ["MORE -30 Fortification flags=0"]);
    let maximum = added(&state, PLAYER, "Condition:HaveMaximumFortification");
    assert_eq!(maximum, ["FLAG true  flags=0"]);
}

#[test]
fn misc_buffs_minimum_fortification_sets_fortified_and_gives_the_minimum_stacks() {
    let state = run(vec![
        number("Multiplier:Fortification", "BASE", 1.0),
        number("MaximumFortification", "BASE", 20.0),
        number("MinimumFortification", "BASE", 5.0),
    ]);
    assert!(condition(&state, "Fortified"));
    assert_eq!(got(&state, [FortificationStacks]), [Some(5.0)]);
    let maximum = added(&state, PLAYER, "Condition:HaveMaximumFortification");
    assert!(maximum.is_empty());
}

#[test]
fn misc_buffs_onslaught_scales_its_speed_by_its_effect_floored() {
    let state = run(vec![
        flag("Onslaught"),
        number("OnslaughtEffect", "INC", 55.0),
    ]);
    let speed = added(&state, PLAYER, "Speed");
    assert_eq!(
        speed,
        ["INC 30 Onslaught flags=1", "INC 30 Onslaught flags=16"]
    );
    let movement = added(&state, PLAYER, "MovementSpeed");
    assert_eq!(movement, ["INC 15 Onslaught flags=0"]);
}

#[test]
fn misc_buffs_unholy_might_gains_chaos_per_its_magnitude() {
    let state = run(vec![
        flag("UnholyMight"),
        number("BuffEffectOnSelf", "INC", 100.0),
    ]);
    let magnitude = added(&state, PLAYER, "Multiplier:UnholyMightMagnitude");
    assert_eq!(magnitude, ["BASE 100 Unholy Might flags=0"]);
    let gain = added(&state, PLAYER, "DamageGainAsChaos");
    let tag = r#"{"type":"Multiplier","var":"UnholyMightMagnitude"}"#;
    assert_eq!(gain, [format!("BASE 0.6 Unholy Might flags=0 {tag}")]);
}

#[test]
fn misc_buffs_elusive_effect_halves_with_its_threshold_and_caps_at_its_override() {
    let state = run(vec![flag("Elusive"), number("ElusiveEffect", "INC", 20.0)]);
    assert_eq!(got(&state, [ElusiveEffectMod]), [Some(60.0)]);
    assert!(condition(&state, "Elusive"));
    let avoid = added(&state, PLAYER, "AvoidAllDamageFromHitsChance");
    assert_eq!(avoid, ["BASE 9 Elusive flags=0"]);

    let capped = run(vec![
        flag("Elusive"),
        number("ElusiveEffect", "OVERRIDE", 40.0),
    ]);
    assert_eq!(got(&capped, [ElusiveEffectMod]), [Some(40.0)]);
    let speed = added(&capped, PLAYER, "MovementSpeed");
    assert_eq!(speed, ["INC 12 Elusive flags=0"]);
}

#[test]
fn misc_buffs_wither_and_broken_armour_debuff_the_enemy() {
    let state = run_with(
        vec![
            modifier("WitherEffectStack", "MAX", "6", ""),
            flag("ArmourBreakFireDamageTaken"),
        ],
        vec![flag("Condition:ArmourFullyBroken")],
        true,
    );
    let withered = r#"{"limit":10,"type":"Multiplier","var":"WitheredStack"}"#;
    let taken = added(&state, ENEMY, "DamageTakenOverTime");
    assert_eq!(taken, [format!("INC 6 Withered flags=0 {withered}")]);
    let can_wither = added(&state, PLAYER, "Condition:CanWither");
    assert_eq!(can_wither, ["FLAG true Config flags=0"]);
    let physical = added(&state, ENEMY, "PhysicalDamageTaken");
    assert_eq!(physical, ["INC 25 Fully Broken Armour flags=4"]);
    let fire = added(&state, ENEMY, "FireDamageTaken");
    assert_eq!(fire, ["INC 25 Fully Broken Armour flags=4"]);
}

#[test]
fn misc_buffs_blind_freeze_and_leech_at_full_life_apply_to_the_actor() {
    let state = run(vec![
        flag("Blind"),
        flag("BlindEffectReversed"),
        number("BlindEffect", "INC", 50.0),
        flag("Freeze"),
        number("SelfChillEffect", "INC", -50.0),
        flag("CanLeechLifeOnFullLife"),
    ]);
    assert_eq!(added(&state, PLAYER, "Accuracy"), ["MORE 30 Blind flags=0"]);
    let action = added(&state, PLAYER, "ActionSpeed");
    assert_eq!(action, ["INC -35 Freeze flags=0"]);
    assert!(condition(&state, "Leeching"));
    assert!(condition(&state, "LeechingLife"));
    assert!(!condition(&state, "LeechingEnergyShield"));
}

#[test]
fn misc_buffs_rage_caps_the_configured_stacks_at_the_maximum() {
    let state = run(vec![
        flag("Condition:CanGainRage"),
        number("MaximumRage", "BASE", 30.0),
        number("Multiplier:RageStack", "BASE", 40.0),
        number("RageEffect", "INC", 50.0),
        number("InherentRageLoss", "INC", 20.0),
    ]);
    let rage = got(
        &state,
        [
            Rage,
            MaximumRage,
            RageEffect,
            InherentRageLossDelay,
            InherentRageLoss,
        ],
    );
    let expected = [Some(30.0), Some(30.0), Some(45.0), Some(2.0), Some(12.0)];
    assert_eq!(rage, expected);
    let damage = added(&state, PLAYER, "Damage");
    assert_eq!(damage, ["MORE 45 Rage flags=1"]);
    let maximum = added(&state, PLAYER, "Condition:HaveMaximumRage");
    assert_eq!(maximum, ["FLAG true  flags=0"]);
}

#[test]
fn misc_buffs_rage_below_the_maximum_is_the_minimum_without_a_config() {
    let state = run(vec![
        number("RageRegen", "BASE", 1.0),
        number("MaximumRage", "BASE", 30.0),
        number("MinimumRage", "BASE", 10.0),
        flag("InherentRageLossIsPrevented"),
    ]);
    let rage = got(&state, [Rage, InherentRageLoss]);
    assert_eq!(rage, [Some(10.0), Some(0.0)]);
    assert!(added(&state, PLAYER, "Condition:HaveMaximumRage").is_empty());
}

#[test]
fn misc_buffs_that_need_unmodelled_inputs_are_reported() {
    let cases = [
        (flag("Chill"), "perform.charges_misc_buffs"),
        (flag("Fanaticism"), "perform.main_skill_conditions"),
    ];
    for (modifier, mechanic) in cases {
        assert_eq!(unsupported(&run(vec![modifier])), [mechanic]);
    }
    let nightblade = number("NightbladeSupportedElusiveEffect", "INC", 10.0);
    let state = run(vec![flag("Elusive"), nightblade]);
    assert_eq!(unsupported(&state), ["perform.main_skill_conditions"]);
}
