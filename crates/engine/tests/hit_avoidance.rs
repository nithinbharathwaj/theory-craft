//! The hit avoidance stage on hand-built ModDbs, after the base defences. The slice goldens check
//! it on real builds (`tc-crosscheck`'s `m1_slices` test, slice `M5-06-hit-avoidance`).

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic)]

mod common;

use tc_core::RequestBudget;
use tc_core::budget::{BudgetLimits, Counter};
use tc_core::model::{Modifier, VarId};
use tc_engine::perform::{BaseDefences, HitAvoidance};
use tc_engine::{
    ActorRef, CalcError, InvocationId, OutFamily, OutStat, Stage, StageCtx, StageId, State,
};

use common::DATA;
use common::stage::{PLAYER, modifier, mods, number, run_in, stats};

/// Gives the enemy its mods and sets the player's `Effective` condition.
struct Prepare {
    enemy: Vec<Modifier>,
    effective: bool,
}

impl Stage for Prepare {
    fn id(&self) -> StageId {
        StageId::new("test.prepare")
    }

    fn writes(&self) -> &'static [OutFamily] {
        &[]
    }

    fn run(&self, ctx: &mut StageCtx<'_>, _: &InvocationId) -> Result<(), CalcError> {
        for modifier in &self.enemy {
            ctx.add_mod(ActorRef::Enemy, modifier.clone())?;
        }
        ctx.set_condition(PLAYER, VarId::from_pob("Effective"), self.effective)
    }
}

fn flag(name: &str) -> Modifier {
    modifier(name, "FLAG", "true", "")
}

/// The base defences then the stage for the player with `mods`, against an enemy with 1000
/// accuracy and `enemy`, in effective mode when `effective` holds.
fn run_case(mods: Vec<Modifier>, enemy: Vec<Modifier>, effective: bool) -> State {
    let mut enemy = enemy;
    enemy.push(number("Accuracy", "BASE", 1000.0));
    let prepare = Prepare { enemy, effective };
    let stages: [&dyn Stage; 3] = [&prepare, &BaseDefences::new(), &HitAvoidance::new(&DATA)];
    let (state, result) = run_in(&stages, mods, &mut RequestBudget::default());
    result.unwrap();
    state
}

fn run_avoidance(mods: Vec<Modifier>) -> State {
    run_case(mods, vec![], true)
}

const EVADES: [OutStat; 5] = [
    OutStat::EvadeChance,
    OutStat::MeleeEvadeChance,
    OutStat::ProjectileEvadeChance,
    OutStat::SpellEvadeChance,
    OutStat::SpellProjectileEvadeChance,
];

fn split(state: &State) -> [Option<bool>; 2] {
    let stats = state.stats(PLAYER).unwrap();
    [OutStat::SplitEvade, OutStat::NoSplitEvade].map(|stat| stats.flag(stat))
}

#[test]
fn evade_chance_is_the_enemy_miss_chance_on_each_evasion_rating() {
    let state = run_avoidance(vec![number("Evasion", "BASE", 1000.0)]);
    assert_eq!(
        stats(&state, EVADES),
        [Some(19.0); 5],
        "100 − round((1 − 950 / 5000) × 100)"
    );
    assert_eq!(split(&state), [None, Some(true)]);
}

#[test]
fn evade_chance_splits_when_melee_differs_from_every_other_rating() {
    let state = run_avoidance(vec![
        number("Evasion", "BASE", 1000.0),
        number("MeleeEvadeChance", "INC", 50.0),
    ]);
    assert_eq!(
        stats(&state, EVADES),
        [Some(19.0), Some(28.5), Some(19.0), Some(19.0), Some(19.0)]
    );
    assert_eq!(split(&state), [Some(true), None]);
}

#[test]
fn evade_chance_falls_with_the_enemys_accuracy_by_distance() {
    let state = run_avoidance(vec![
        number("Evasion", "BASE", 1000.0),
        flag("EnemyAccuracyDistancePenalty"),
        number("Multiplier:enemyDistance", "BASE", 70.0),
    ]);
    assert_eq!(
        stats(&state, [OutStat::EvadeChance]),
        [Some(30.0)],
        "accuracy floor(1000 × 0.55): round((1 − 950 / 3200) × 100) = 70"
    );
}

#[test]
fn evade_chance_is_fixed_or_unlucky_under_its_flags() {
    let evasion = || number("Evasion", "BASE", 1000.0);
    for (flags, enemy, chance) in [
        (vec![flag("CannotEvade")], vec![], 0.0),
        (vec![flag("AlwaysEvade")], vec![], 100.0),
        (vec![], vec![flag("CannotBeEvaded")], 0.0),
    ] {
        let label = format!("{flags:?} {enemy:?}");
        let state = run_case([evasion()].into_iter().chain(flags).collect(), enemy, true);
        assert_eq!(stats(&state, EVADES), [Some(chance); 5], "{label}");
        assert_eq!(split(&state), [None, None], "{label}");
    }
    let state = run_avoidance(vec![evasion(), flag("UnluckyEvade")]);
    assert_eq!(stats(&state, EVADES), [Some(19.0 * 19.0 / 100.0); 5]);
}

#[test]
fn deflection_scales_only_the_rating_gained_from_evasion_and_armour() {
    let state = run_avoidance(vec![
        number("Evasion", "BASE", 1000.0),
        number("DeflectionRating", "BASE", 100.0),
        number("DeflectionRating", "INC", 20.0),
        number("EvasionGainAsDeflection", "BASE", 50.0),
        number("DeflectEffect", "BASE", 10.0),
    ]);
    let deflect = [
        OutStat::DeflectionRating,
        OutStat::DeflectChance,
        OutStat::DeflectEffect,
    ];
    assert_eq!(
        stats(&state, deflect),
        [Some(700.0), Some(12.0), Some(50.0)],
        "100 + 500 × 1.2; 100 − round(1000 / 1084 × 150 − 50); 40 + 10"
    );
    let lucky = run_avoidance(vec![
        number("Evasion", "BASE", 1000.0),
        number("DeflectionRating", "BASE", 700.0),
        flag("DeflectIsLucky"),
    ]);
    let missed = 1.0 - 12.0 / 100.0;
    assert_eq!(
        stats(&lucky, [OutStat::DeflectChance]),
        [Some((1.0 - missed * missed) * 100.0)]
    );
}

#[test]
fn evade_chance_adds_its_base_scales_by_the_enemy_hit_chance_and_caps_at_its_maximum() {
    let mods = || {
        vec![
            number("Evasion", "BASE", 1000.0),
            number("EvadeChance", "BASE", 5.0),
        ]
    };
    let enemy = || vec![number("HitChance", "INC", -20.0)];
    let state = run_case(mods(), enemy(), true);
    let uncapped = 100.0 - (81.0 - 5.0) * (1.0 + -20.0 / 100.0);
    assert_eq!(stats(&state, EVADES), [Some(uncapped); 5]);
    let mut capped = mods();
    capped.push(number("EvadeChanceMax", "MAX", 15.0));
    let state = run_case(capped, enemy(), true);
    assert_eq!(
        stats(&state, EVADES),
        [Some(15.0); 5],
        "{uncapped} capped at 15"
    );
}

#[test]
fn deflection_gains_a_share_of_armour() {
    let state = run_avoidance(vec![
        number("Armour", "BASE", 500.0),
        number("ArmourGainAsDeflection", "BASE", 40.0),
    ]);
    assert_eq!(
        stats(&state, [OutStat::DeflectionRating, OutStat::DeflectChance]),
        [Some(200.0), Some(4.0)],
        "500 × 40 / 100; 100 − round(1000 / 1024 × 150 − 50)"
    );
}

#[test]
fn deflection_below_one_rating_never_deflects_and_its_effect_stays_within_100() {
    let state = run_avoidance(vec![number("DeflectEffect", "BASE", 80.0)]);
    assert_eq!(
        stats(&state, [OutStat::DeflectChance, OutStat::DeflectEffect]),
        [Some(0.0), Some(100.0)]
    );
}

const SUPPRESSION: [OutStat; 4] = [
    OutStat::SpellSuppressionChance,
    OutStat::SpellSuppressionChanceOverCap,
    OutStat::SpellSuppressionEffect,
    OutStat::EffectiveSpellSuppressionChance,
];

#[test]
fn suppression_caps_its_chance_and_rolls_the_effective_chance_in_effective_mode() {
    let over = run_avoidance(vec![
        number("SpellSuppressionChance", "BASE", 120.0),
        number("SpellSuppressionEffect", "BASE", 10.0),
    ]);
    assert_eq!(
        stats(&over, SUPPRESSION),
        [Some(100.0), Some(20.0), Some(60.0), Some(100.0)]
    );
    let lucky = || {
        vec![
            number("SpellSuppressionChance", "BASE", 50.0),
            flag("SpellSuppressionChanceIsLucky"),
        ]
    };
    let state = run_case(lucky(), vec![], true);
    assert_eq!(stats(&state, [SUPPRESSION[3]]), [Some(75.0)]);
    let state = run_case(lucky(), vec![], false);
    assert_eq!(stats(&state, [SUPPRESSION[3]]), [Some(50.0)]);
    let state = run_case(lucky(), vec![flag("CannotBeSuppressed")], true);
    assert_eq!(stats(&state, [SUPPRESSION[3]]), [Some(0.0)]);
}

#[test]
fn acrobatics_converts_half_the_suppression_chance_to_spell_dodge() {
    let state = run_avoidance(vec![
        number("SpellSuppressionChance", "BASE", 50.0),
        flag("ConvertSpellSuppressionToSpellDodge"),
        number("SpellDodgeChanceMax", "BASE", 75.0),
    ]);
    assert_eq!(stats(&state, [OutStat::SpellDodgeChance]), [Some(25.0)]);
    assert_eq!(
        mods(&state, PLAYER, "SpellDodgeChance").as_deref(),
        Some(
            r#"[{"flags":0,"keywordFlags":0,"name":"SpellDodgeChance","source":"Acrobatics","type":"BASE","value":25}]"#
        )
    );
}

const ATTACK_DODGE: [OutStat; 3] = [
    OutStat::AttackDodgeChance,
    OutStat::EffectiveAttackDodgeChance,
    OutStat::AttackDodgeChanceOverCap,
];

#[test]
fn dodge_caps_its_chance_and_the_effective_chance_loses_the_enemy_reduction() {
    let dodge = || vec![number("AttackDodgeChance", "BASE", 80.0)];
    let reduce = || vec![number("reduceEnemyDodge", "BASE", 10.0)];
    let state = run_case(dodge(), reduce(), true);
    assert_eq!(
        stats(&state, ATTACK_DODGE),
        [Some(75.0), Some(70.0), Some(5.0)]
    );
    let mut unlucky = dodge();
    unlucky.push(flag("DodgeChanceIsUnlucky"));
    let state = run_case(unlucky.clone(), reduce(), true);
    assert_eq!(stats(&state, [ATTACK_DODGE[1]]), [Some(49.0)]);
    let state = run_case(unlucky, reduce(), false);
    assert_eq!(stats(&state, [ATTACK_DODGE[1]]), [Some(70.0)]);
    let state = run_case(dodge(), vec![flag("CannotBeDodged")], true);
    assert_eq!(stats(&state, [ATTACK_DODGE[1]]), [Some(0.0)]);
    assert_eq!(
        stats(&state, [OutStat::SpellDodgeChance]),
        [Some(0.0)],
        "the spell maximum is its BASE sum, 0 without mods"
    );
}

#[test]
fn hit_avoidance_budget_is_charged_before_any_output_is_written() {
    let stage = HitAvoidance::new(&DATA);
    let budget = &mut RequestBudget::new(BudgetLimits::default().with(Counter::Iterations, 0));
    let (state, result) = run_in(&[&stage], vec![], budget);
    assert!(
        matches!(&result, Err(CalcError::BudgetExceeded(e)) if e.counter == Counter::Iterations),
        "{result:?}"
    );
    assert_eq!(stats(&state, [OutStat::EvadeChance]), [None]);
}
