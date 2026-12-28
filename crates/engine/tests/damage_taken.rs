//! The damage taken stage on hand-built ModDbs, after the defence stages it reads. The slice
//! goldens check it on real builds (`tc-crosscheck`'s `m1_slices` test, slice `M5-07`).

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic)]

mod common;

use tc_core::RequestBudget;
use tc_core::model::Modifier;
use tc_engine::perform::{BaseDefences, DamageTaken, HitAvoidance, Mitigation, Resistances};
use tc_engine::{
    ActorRef, CalcError, InvocationId, OutFamily, OutStat, Stage, StageCtx, StageId, State,
};

use common::DATA;
use common::stage::{number, run_in, stats, unsupported};

/// Gives the enemy 1000 accuracy and its mods.
struct Enemy(Vec<Modifier>);

impl Stage for Enemy {
    fn id(&self) -> StageId {
        StageId::new("test.enemy")
    }

    fn writes(&self) -> &'static [OutFamily] {
        &[]
    }

    fn run(&self, ctx: &mut StageCtx<'_>, _: &InvocationId) -> Result<(), CalcError> {
        ctx.add_mod(ActorRef::Enemy, number("Accuracy", "BASE", 1000.0))?;
        for modifier in &self.0 {
            ctx.add_mod(ActorRef::Enemy, modifier.clone())?;
        }
        Ok(())
    }
}

/// The defence stages, then the stage, for the player with `mods` against an enemy with `enemy`.
fn run_case(mods: Vec<Modifier>, enemy: Vec<Modifier>) -> State {
    let enemy = Enemy(enemy);
    let stages: [&dyn Stage; 6] = [
        &enemy,
        &BaseDefences::new(),
        &Resistances::new(&DATA),
        &HitAvoidance::new(&DATA),
        &Mitigation::new(&DATA),
        &DamageTaken::new(),
    ];
    let (state, result) = run_in(&stages, mods, &mut RequestBudget::default());
    result.unwrap();
    state
}

fn stat(state: &State, stat: OutStat) -> f64 {
    stats(state, [stat])[0].unwrap()
}

#[test]
fn not_hit_chances_combine_evasion_dodge_and_avoidance_and_drop_projectile_avoidance_for_a_type() {
    let mods = || {
        vec![
            number("Evasion", "BASE", 1000.0),
            number("AttackDodgeChance", "BASE", 20.0),
            number("SpellDodgeChance", "BASE", 10.0),
            number("SpellDodgeChanceMax", "BASE", 75.0),
            number("AvoidAllDamageFromHitsChance", "BASE", 10.0),
            number("AvoidProjectilesChance", "BASE", 30.0),
        ]
    };
    let state = run_case(mods(), vec![]);
    let evade = stat(&state, OutStat::MeleeEvadeChance);
    assert_eq!(evade, 19.0);
    let melee = 100.0 - 1.0 * (1.0 - evade / 100.0) * (1.0 - 0.2) * (1.0 - 0.1) * 100.0;
    let projectile =
        100.0 - 1.0 * (1.0 - evade / 100.0) * (1.0 - 0.2) * (1.0 - 0.1) * (1.0 - 0.3) * 100.0;
    let spell = 100.0 - 1.0 * (1.0 - evade / 100.0) * (1.0 - 0.1) * (1.0 - 0.1) * 100.0;
    let spell_projectile =
        100.0 - 1.0 * (1.0 - evade / 100.0) * (1.0 - 0.1) * (1.0 - 0.1) * (1.0 - 0.3) * 100.0;
    let chances = [
        OutStat::MeleeNotHitChance,
        OutStat::ProjectileNotHitChance,
        OutStat::SpellNotHitChance,
        OutStat::SpellProjectileNotHitChance,
        OutStat::UntypedNotHitChance,
    ];
    let untyped = 100.0 - 1.0 * (1.0 - 0.1) * 100.0;
    let want = [melee, projectile, spell, spell_projectile, untyped].map(Some);
    assert_eq!(stats(&state, chances), want);
    let average = (melee + projectile + spell + spell_projectile) / 4.0;
    let average_evade = (evade + evade + spell + spell_projectile) / 4.0;
    let averages = [
        OutStat::AverageNotHitChance,
        OutStat::AverageEvadeChance,
        OutStat::ConfiguredNotHitChance,
        OutStat::ConfiguredEvadeChance,
    ];
    let want = [average, average_evade, average, average_evade].map(Some);
    assert_eq!(stats(&state, averages), want);

    let mut specific = mods();
    specific.push(number("AvoidFireDamageChance", "BASE", 5.0));
    let state = run_case(specific, vec![]);
    let projectiles = [OutStat::ProjectileNotHitChance, OutStat::MeleeNotHitChance];
    assert_eq!(stats(&state, projectiles), [Some(melee); 2]);
}

#[test]
fn an_enemy_exposure_is_reported() {
    let state = run_case(vec![], vec![number("ColdExposure", "BASE", -10.0)]);
    assert_eq!(unsupported(&state), ["perform.exposure"]);
}

#[test]
fn a_missing_defence_output_is_not_a_number() {
    let stage = DamageTaken::new();
    let (_, result) = run_in(&[&stage], vec![], &mut RequestBudget::default());
    let err = result.unwrap_err();
    assert!(matches!(
        err,
        CalcError::NotANumber { stage, stat: "MeleeEvadeChance" } if stage.name() == "defence.damage_taken"
    ));
}
