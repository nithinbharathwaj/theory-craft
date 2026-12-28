//! The damage taken stage on hand-built ModDbs, after the defence stages it reads. The slice
//! goldens check it on real builds (`tc-crosscheck`'s `m1_slices` test, slice `M5-07`).

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic)]

mod common;

use tc_core::RequestBudget;
use tc_core::canon;
use tc_core::model::Modifier;
use tc_engine::perform::{BaseDefences, DamageTaken, HitAvoidance, Mitigation, Resistances};
use tc_engine::{
    ActorRef, CalcError, InvocationId, OutFamily, OutStat, Stage, StageCtx, StageId, State,
};

use common::DATA;
use common::stage::{modifier, number, run_in, stats, unsupported};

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

fn flag(name: &str) -> Modifier {
    modifier(name, "FLAG", "true", "")
}

fn hit_mod(name: &str, kind: &str, value: f64) -> Modifier {
    let json = format!(
        r#"{{"flags":4,"keywordFlags":0,"name":"{name}","type":"{kind}","value":{value}}}"#
    );
    Modifier::try_from(&canon::decode(json.as_bytes()).unwrap()).unwrap()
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
        &DamageTaken::new(&DATA),
    ];
    let (state, result) = run_in(&stages, mods, &mut RequestBudget::default());
    result.unwrap();
    state
}

fn stat(state: &State, stat: OutStat) -> f64 {
    stats(state, [stat])[0].unwrap()
}

fn placeholder(key: &str) -> f64 {
    DATA.config_defaults()
        .placeholders
        .get(key)
        .copied()
        .unwrap_or(0.0)
}

const ENEMY_DAMAGE: [OutStat; 5] = [
    OutStat::PhysicalEnemyDamage,
    OutStat::LightningEnemyDamage,
    OutStat::ColdEnemyDamage,
    OutStat::FireEnemyDamage,
    OutStat::ChaosEnemyDamage,
];
const NAMES: [&str; 5] = ["Physical", "Lightning", "Cold", "Fire", "Chaos"];

#[test]
fn defaults_take_the_configured_enemy_damage_with_its_default_crit() {
    let state = run_case(vec![], vec![]);
    let chance = placeholder("enemyCritChance");
    let effect = 1.0 + chance / 100.0 * (placeholder("enemyCritDamage") / 100.0) * 1.0;
    assert_eq!(stat(&state, OutStat::EnemyCritChance), chance);
    assert_eq!(
        stat(&state, OutStat::EnemyCritEffect).to_bits(),
        effect.to_bits()
    );
    let damage = NAMES.map(|name| placeholder(&format!("enemy{name}Damage")));
    let want = damage.map(|damage| Some(damage * 1.0 * 1.0 * effect));
    assert_eq!(stats(&state, ENEMY_DAMAGE), want);
    let total_in = damage.iter().fold(0.0, |total, damage| total + damage);
    assert_eq!(stat(&state, OutStat::TotalEnemyDamageIn), total_in);
    let pens = [
        OutStat::PhysicalEnemyPen,
        OutStat::LightningEnemyPen,
        OutStat::ColdEnemyPen,
        OutStat::FireEnemyPen,
        OutStat::ChaosEnemyPen,
    ];
    let want_pens = NAMES.map(|name| Some(placeholder(&format!("enemy{name}Pen"))));
    assert_eq!(stats(&state, pens), want_pens);
    let overwhelm = [
        OutStat::PhysicalEnemyOverwhelm,
        OutStat::ChaosEnemyOverwhelm,
    ];
    assert_eq!(stats(&state, overwhelm), [Some(0.0); 2]);
    assert_eq!(unsupported(&state), Vec::<&str>::new());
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
fn enemy_crit_chance_scales_by_both_sides_and_the_evade_chance_then_rolls_unlucky() {
    let mods = vec![
        number("enemyCritChance", "OVERRIDE", 40.0),
        number("EnemyCritChance", "INC", 50.0),
        flag("EnemyUnluckyCrit"),
        number("ReduceCritExtraDamage", "BASE", 50.0),
        number("Evasion", "BASE", 1000.0),
    ];
    let enemy = vec![
        number("CritChance", "INC", 50.0),
        number("CritMultiplier", "BASE", 20.0),
        hit_mod("CritMultiplier", "INC", 100.0),
    ];
    let state = run_case(mods, enemy);
    let evade = stat(&state, OutStat::ConfiguredEvadeChance);
    let chance = 40.0 * (1.0 + 50.0 / 100.0 + 50.0 / 100.0) * (1.0 - evade / 100.0);
    let chance = chance / 100.0 * chance;
    assert_eq!(
        stat(&state, OutStat::EnemyCritChance).to_bits(),
        chance.to_bits()
    );
    let bonus = (placeholder("enemyCritDamage") + 20.0) * (1.0 + 100.0 / 100.0);
    let effect = 1.0 + chance / 100.0 * (bonus / 100.0) * (1.0 - 50.0 / 100.0);
    assert_eq!(
        stat(&state, OutStat::EnemyCritEffect).to_bits(),
        effect.to_bits()
    );
    assert_eq!(stat(&state, OutStat::CritExtraDamageReduction), 50.0);
}

#[test]
fn enemy_crit_chance_is_0_when_it_never_crits_and_100_when_it_always_does() {
    let state = run_case(vec![], vec![flag("NeverCrit"), flag("AlwaysCrit")]);
    assert_eq!(stat(&state, OutStat::EnemyCritChance), 0.0);
    assert_eq!(stat(&state, OutStat::EnemyCritEffect), 1.0);
    let state = run_case(
        vec![number("ReduceCritExtraDamage", "BASE", 150.0)],
        vec![flag("AlwaysCrit")],
    );
    assert_eq!(stat(&state, OutStat::EnemyCritChance), 100.0);
    assert_eq!(stat(&state, OutStat::CritExtraDamageReduction), 100.0);
    assert_eq!(stat(&state, OutStat::EnemyCritEffect), 1.0);
}

#[test]
fn enemy_damage_adds_its_added_damage_converts_physical_and_overwhelms_every_type() {
    let enemy = vec![
        number("PhysicalMin", "BASE", 100.0),
        number("PhysicalMax", "BASE", 300.0),
        number("PhysicalDamageSkillConvertToFire", "BASE", 60.0),
        number("PhysicalDamageConvertToCold", "BASE", 60.0),
        number("DamageGainAsChaos", "BASE", 10.0),
        number("PhysicalOverwhelm", "BASE", 5.0),
        number("Damage", "INC", 20.0),
        number("FireDamage", "MORE", 50.0),
    ];
    let mods = vec![number("EnemyPhysicalOverwhelm", "BASE", 7.0)];
    let state = run_case(mods, enemy);
    let effect = stat(&state, OutStat::EnemyCritEffect);
    let physical = placeholder("enemyPhysicalDamage") + (100.0 + 300.0) / 2.0;
    let cold_share = 60.0 * ((100.0 - 60.0) / 60.0);
    let converted = 60.0 * ((100.0 - 60.0) / 60.0) + 60.0;
    let mult = (1.0 + 20.0 / 100.0) * 1.0;
    let fire_mult = (1.0 + 20.0 / 100.0) * 1.5;
    let fire = placeholder("enemyFireDamage");
    let cold = placeholder("enemyColdDamage");
    let chaos = placeholder("enemyChaosDamage");
    let want = [
        physical * (1.0 - converted / 100.0) * mult * effect,
        placeholder("enemyLightningDamage") * 1.0 * mult * effect,
        cold * 1.0 * mult * effect + physical * (cold_share / 100.0) * mult * effect,
        fire * 1.0 * fire_mult * effect + physical * (60.0 / 100.0) * fire_mult * effect,
        chaos * 1.0 * mult * effect + physical * (10.0 / 100.0) * mult * effect,
    ];
    assert_eq!(stats(&state, ENEMY_DAMAGE), want.map(Some));
    let total_in = placeholder("enemyLightningDamage") + cold + fire + chaos;
    assert_eq!(
        stat(&state, OutStat::TotalEnemyDamageIn),
        physical + total_in
    );
    let overwhelm = [OutStat::PhysicalEnemyOverwhelm, OutStat::FireEnemyOverwhelm];
    assert_eq!(stats(&state, overwhelm), [Some(0.0 + 5.0 + 7.0); 2]);
    let mults = [
        OutStat::PhysicalEnemyDamageMult,
        OutStat::FireEnemyDamageMult,
    ];
    assert_eq!(stats(&state, mults), [Some(mult), Some(fire_mult)]);
}

#[test]
fn an_enemy_exposure_is_reported() {
    let state = run_case(vec![], vec![number("ColdExposure", "BASE", -10.0)]);
    assert_eq!(unsupported(&state), ["perform.exposure"]);
}

#[test]
fn a_missing_defence_output_is_not_a_number() {
    let stage = DamageTaken::new(&DATA);
    let (_, result) = run_in(&[&stage], vec![], &mut RequestBudget::default());
    let err = result.unwrap_err();
    assert!(matches!(
        err,
        CalcError::NotANumber { stage, stat: "MeleeEvadeChance" } if stage.name() == "defence.damage_taken"
    ));
}
