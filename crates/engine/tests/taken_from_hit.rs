//! The taken-from-hit stage on hand-built ModDbs, after the stages it reads. The slice goldens
//! check it on real builds (`tc-crosscheck`'s `m1_slices` test, slice `M5-07`).

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic)]

mod common;

use tc_core::RequestBudget;
use tc_core::calc::armour::armour_reduction;
use tc_core::canon;
use tc_core::model::Modifier;
use tc_engine::perform::{
    BaseDefences, DamageTaken, HitAvoidance, Mitigation, Resistances, TakenFromHit,
};
use tc_engine::{
    ActorRef, CalcError, InvocationId, OutFamily, OutStat, Stage, StageCtx, StageId, State,
};

use common::DATA;
use common::stage::{modifier, number, run_in, stats};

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

fn attack_mod(name: &str, value: f64) -> Modifier {
    let json =
        format!(r#"{{"flags":1,"keywordFlags":0,"name":"{name}","type":"BASE","value":{value}}}"#);
    Modifier::try_from(&canon::decode(json.as_bytes()).unwrap()).unwrap()
}

fn run_case(mods: Vec<Modifier>, enemy: Vec<Modifier>) -> State {
    let enemy = Enemy(enemy);
    let stages: [&dyn Stage; 7] = [
        &enemy,
        &BaseDefences::new(),
        &Resistances::new(&DATA),
        &HitAvoidance::new(&DATA),
        &Mitigation::new(&DATA),
        &DamageTaken::new(&DATA),
        &TakenFromHit::new(&DATA),
    ];
    let (state, result) = run_in(&stages, mods, &mut RequestBudget::default());
    result.unwrap();
    state
}

fn stat(state: &State, stat: OutStat) -> f64 {
    stats(state, [stat])[0].unwrap()
}

/// The snapshot's `misc` `ArmourRatio`.
const ARMOUR_RATIO: f64 = 10.0;

#[test]
fn armour_evasion_and_energy_shield_apply_by_share_and_overwhelm_lowers_the_reduction() {
    let mods = vec![
        number("Armour", "BASE", 5000.0),
        number("ArmourAppliesToFireDamageTaken", "BASE", 20.0),
        number("ArmourAppliesToElementalDamageTaken", "BASE", 10.0),
        number("Evasion", "BASE", 1000.0),
        number("EvasionAppliesToFireDamageTaken", "BASE", 50.0),
        number("EnergyShield", "BASE", 400.0),
        number("EnergyShieldAppliesToPhysicalDamageTaken", "BASE", 25.0),
        number("EnemyPhysicalOverwhelm", "BASE", 5.0),
        number("PhysicalDamageReduction", "BASE", 4.0),
    ];
    let state = run_case(mods, vec![]);
    let physical_armour = 5000.0 * 100.0 / 100.0 * 1.0 + 400.0 * 25.0 / 100.0;
    let fire_armour = 5000.0 * 30.0 / 100.0 * 1.0 + 1000.0 * 50.0 / 100.0;
    let applied = [
        OutStat::PhysicalEffectiveAppliedArmour,
        OutStat::FireEffectiveAppliedArmour,
        OutStat::ChaosEffectiveAppliedArmour,
    ];
    assert_eq!(
        stats(&state, applied),
        [Some(physical_armour), Some(fire_armour), Some(0.0)]
    );
    let max = stat(&state, OutStat::PhysicalDamageReductionMax);
    let damage = stat(&state, OutStat::PhysicalTakenDamage);
    let from_armour = armour_reduction(physical_armour, damage, ARMOUR_RATIO).min(max);
    let overwhelm = stat(&state, OutStat::PhysicalEnemyOverwhelm);
    let reduction = ((from_armour + 4.0).min(max) - overwhelm).clamp(0.0, max);
    assert_eq!(
        stat(&state, OutStat::PhysicalDamageReduction),
        100.0 - (1.0 - reduction / 100.0) * 100.0
    );
    assert!(reduction > 0.0 && overwhelm > 0.0);
}

#[test]
fn taken_hit_scales_by_resistance_less_penetration_and_the_average_taken_multiplier() {
    let mods = vec![
        number("FireResist", "BASE", 40.0),
        number("FireResistMax", "BASE", 75.0),
        number("ColdResist", "BASE", -20.0),
        number("AttackDamageTaken", "INC", 20.0),
        number("FireDamageTakenWhenHit", "BASE", 30.0),
        number("DamageTakenFromAttacks", "BASE", 8.0),
        number("FireDamageTakenFromProjectileAttacks", "BASE", 4.0),
        number("DamageTakenFromSpells", "BASE", -6.0),
        number("FireDamageTakenFromSpellProjectiles", "BASE", 12.0),
    ];
    let state = run_case(mods, vec![]);
    let flat = 30.0 + 8.0 / 2.0 + 4.0 / 4.0 + -6.0 / 2.0 + 12.0 / 4.0;
    assert_eq!(stat(&state, OutStat::FiretakenFlat), flat);
    let pen = stat(&state, OutStat::FireEnemyPen);
    let fire_resist = 1.0 - (40.0 - pen) / 100.0;
    let cold_resist = 1.0 - -20.0 / 100.0;
    let resists = [
        OutStat::FireResistTakenHitMulti,
        OutStat::ColdResistTakenHitMulti,
    ];
    assert_eq!(
        stats(&state, resists),
        [Some(fire_resist), Some(cold_resist)]
    );
    let taken_mult = (1.0 + 1.2) / 2.0;
    assert_eq!(
        stat(&state, OutStat::FireAfterReductionTakenHitMulti),
        taken_mult
    );
    let damage = stat(&state, OutStat::FireTakenDamage);
    let hit = (damage * (fire_resist * 1.0) + flat) * taken_mult;
    assert_eq!(stat(&state, OutStat::FireTakenHit), hit);
    assert_eq!(stat(&state, OutStat::FireTakenHitMult), hit / damage);
    assert_eq!(
        stat(&state, OutStat::FireBaseTakenHitMult),
        fire_resist * 1.0 * taken_mult
    );
}

#[test]
fn self_ignore_flags_drop_the_resistance_penetration_reduction_and_overwhelm() {
    let mods = vec![
        number("ColdResist", "BASE", 50.0),
        number("ColdResistMax", "BASE", 75.0),
        flag("SelfIgnoreColdResistance"),
        number("FireResist", "BASE", 50.0),
        number("FireResistMax", "BASE", 75.0),
        flag("EnemyCannotPenFireResistance"),
        number("PhysicalDamageReduction", "BASE", 30.0),
        flag("SelfIgnoreBasePhysicalDamageReduction"),
        number("EnemyPhysicalOverwhelm", "BASE", 20.0),
        number("ChaosDamageReduction", "BASE", 10.0),
        flag("SelfIgnoreChaosDamageReduction"),
    ];
    let state = run_case(mods, vec![]);
    let multipliers = [
        OutStat::ColdResistTakenHitMulti,
        OutStat::FireResistTakenHitMulti,
    ];
    assert_eq!(stats(&state, multipliers), [Some(1.0), Some(0.5)]);
    let reductions = [
        OutStat::PhysicalDamageReduction,
        OutStat::ChaosDamageReduction,
    ];
    assert_eq!(stats(&state, reductions), [Some(0.0), Some(10.0)]);
}

#[test]
fn impale_adds_its_stored_physical_damage_by_the_enemys_attack_impale_chance() {
    let enemy = vec![attack_mod("ImpaleChance", 40.0)];
    let state = run_case(vec![number("AvoidImpale", "BASE", 0.5)], enemy);
    let damage = stat(&state, OutStat::PhysicalTakenDamage);
    let reflect = stat(&state, OutStat::PhysicalTakenReflect);
    let base = stat(&state, OutStat::PhysicalBaseTakenHitMult);
    let chance = 40.0 * 0.5 * (1.0 - 0.5);
    let impale = damage * 0.1 * 1.0 * 1.0 * chance / 100.0 * 5.0 * reflect;
    let hit = damage * base + impale;
    assert_eq!(stat(&state, OutStat::PhysicalTakenHit), hit);
    assert_eq!(stat(&state, OutStat::ImpaleAvoidChance), 0.5);
    let without = run_case(vec![], vec![]);
    assert_eq!(stat(&without, OutStat::PhysicalTakenHit), damage * base);
}

#[test]
fn impale_is_reduced_by_armour_against_its_own_stored_damage() {
    let enemy = vec![attack_mod("ImpaleChance", 40.0)];
    let state = run_case(vec![number("Armour", "BASE", 2000.0)], enemy);
    let damage = stat(&state, OutStat::PhysicalTakenDamage);
    let reflect = stat(&state, OutStat::PhysicalTakenReflect);
    let base = stat(&state, OutStat::PhysicalBaseTakenHitMult);
    let armour = stat(&state, OutStat::PhysicalEffectiveAppliedArmour);
    let max = stat(&state, OutStat::PhysicalDamageReductionMax);
    assert!(armour > 0.0 && base < 1.0);
    let stored = damage * 0.1;
    let reduction = armour_reduction(armour, stored, ARMOUR_RATIO).min(max);
    let chance = 40.0 * 0.5;
    let impale = stored * (1.0 - reduction / 100.0) * chance / 100.0 * 5.0 * reflect;
    assert_eq!(
        stat(&state, OutStat::PhysicalTakenHit),
        damage * base + impale
    );
}

#[test]
fn impale_avoid_chance_caps_at_100_and_is_100_when_immune() {
    let state = run_case(vec![number("AvoidImpale", "BASE", 150.0)], vec![]);
    assert_eq!(stat(&state, OutStat::ImpaleAvoidChance), 100.0);
    let state = run_case(vec![flag("ImpaleImmune")], vec![]);
    assert_eq!(stat(&state, OutStat::ImpaleAvoidChance), 100.0);
}

#[test]
fn a_type_taken_entirely_as_another_has_no_hit_multiplier() {
    let state = run_case(
        vec![number("PhysicalDamageTakenAsFire", "BASE", 100.0)],
        vec![],
    );
    assert_eq!(stat(&state, OutStat::PhysicalTakenDamage), 0.0);
    let hit = [OutStat::PhysicalTakenHit, OutStat::PhysicalTakenHitMult];
    assert_eq!(stats(&state, hit), [Some(0.0), Some(0.0)]);
    let total = [
        OutStat::PhysicalTakenHit,
        OutStat::LightningTakenHit,
        OutStat::ColdTakenHit,
        OutStat::FireTakenHit,
        OutStat::ChaosTakenHit,
    ];
    let sum = stats(&state, total)
        .iter()
        .fold(0.0, |sum, hit| sum + hit.unwrap());
    assert_eq!(stat(&state, OutStat::TotalTakenHit), sum);
}
