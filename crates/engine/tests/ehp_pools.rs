//! The EHP pools stage on hand-built ModDbs, after the stages it reads. The slice goldens check
//! it on real builds (`tc-crosscheck`'s `m1_slices` test, slice `M5-07`).

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic)]

mod common;

use tc_core::RequestBudget;
use tc_core::model::Modifier;
use tc_engine::perform::{BaseDefences, EhpPools, HitAvoidance, Pools};
use tc_engine::{
    ActorRef, CalcError, InvocationId, OutFamily, OutStat, Stage, StageCtx, StageId, State,
};

use common::DATA;
use common::stage::{PLAYER, modifier, number, run_in, stats};

/// Gives the enemy 1000 accuracy.
struct Enemy;

impl Stage for Enemy {
    fn id(&self) -> StageId {
        StageId::new("test.enemy")
    }

    fn writes(&self) -> &'static [OutFamily] {
        &[]
    }

    fn run(&self, ctx: &mut StageCtx<'_>, _: &InvocationId) -> Result<(), CalcError> {
        ctx.add_mod(ActorRef::Enemy, number("Accuracy", "BASE", 1000.0))
    }
}

fn flag(name: &str) -> Modifier {
    modifier(name, "FLAG", "true", "")
}

/// The pools of a player with 1000 life, 500 mana and 200 energy shield, and `mods`.
fn run_case(mut mods: Vec<Modifier>) -> State {
    mods.extend([
        number("Life", "BASE", 1000.0),
        number("Mana", "BASE", 500.0),
        number("EnergyShield", "BASE", 200.0),
    ]);
    let stages: [&dyn Stage; 5] = [
        &Enemy,
        &Pools::new(&DATA),
        &BaseDefences::new(),
        &HitAvoidance::new(&DATA),
        &EhpPools::new(),
    ];
    let (state, result) = run_in(&stages, mods, &mut RequestBudget::default());
    result.unwrap();
    state
}

fn stat(state: &State, stat: OutStat) -> f64 {
    stats(state, [stat])[0].unwrap()
}

fn flag_of(state: &State, stat: OutStat) -> Option<bool> {
    state.stats(PLAYER).unwrap().flag(stat)
}

fn behind(pool: f64, protected: f64, kept: f64) -> f64 {
    (pool - protected).max(0.0) + pool.min(protected) / kept
}

#[test]
fn defaults_put_the_energy_shield_in_front_of_life_with_nothing_shared() {
    let state = run_case(vec![]);
    let life = stat(&state, OutStat::LifeUnreserved);
    let cap = stat(&state, OutStat::EnergyShieldRecoveryCap);
    assert_eq!(stat(&state, OutStat::LifeRecoverable), life);
    assert_eq!(stat(&state, OutStat::LifeHitPool), life);
    assert_eq!(stat(&state, OutStat::MinimumBypass), 0.0);
    assert_eq!(flag_of(&state, OutStat::AnyBypass), Some(false));
    let pools = [OutStat::PhysicalTotalPool, OutStat::ChaosTotalPool];
    assert_eq!(
        stats(&state, pools),
        [Some(life + cap), Some(life + cap / 2.0)]
    );
    let flags = [
        OutStat::EhpSectionAnySpecificTypes,
        OutStat::OnlySharedMindOverMatter,
    ];
    assert_eq!(flags.map(|stat| flag_of(&state, stat)), [Some(false); 2]);
}

#[test]
fn life_loss_prevention_raises_the_hit_pool_above_and_below_half_life() {
    let mods = vec![
        number("LifeLossPrevented", "BASE", 20.0),
        number("LifeLossBelowHalfPrevented", "BASE", 50.0),
    ];
    let state = run_case(mods);
    let life = stat(&state, OutStat::Life);
    let recoverable = stat(&state, OutStat::LifeRecoverable);
    let half = life * 0.5;
    let hit_pool = (recoverable - half).max(0.0) / (1.0 - 0.2)
        + recoverable.min(half) / (1.0 - 0.5) / (1.0 - 0.2);
    assert_eq!(stat(&state, OutStat::LifeHitPool), hit_pool);
    let below_half = (1.0 - 0.2) * 50.0;
    let prevented = [
        OutStat::PreventedLifeLoss,
        OutStat::PreventedLifeLossBelowHalf,
        OutStat::PreventedLifeLossTotal,
    ];
    let portion = (life * 0.5 / recoverable).min(1.0);
    let want = [20.0, below_half, 20.0 + below_half * portion];
    assert_eq!(stats(&state, prevented), want.map(Some));
}

#[test]
fn mind_over_matter_behind_protecting_energy_shield_with_a_bypass_takes_typed_shares() {
    let mods = vec![
        number("DamageTakenFromManaBeforeLife", "BASE", 40.0),
        number("FireDamageTakenFromManaBeforeLife", "BASE", 10.0),
        flag("EnergyShieldProtectsMana"),
        number("PhysicalEnergyShieldBypass", "BASE", 30.0),
        number("LightningEnergyShieldBypass", "BASE", 30.0),
        number("ColdEnergyShieldBypass", "BASE", 30.0),
        number("FireEnergyShieldBypass", "BASE", 30.0),
        number("ChaosEnergyShieldBypass", "BASE", 120.0),
    ];
    let state = run_case(mods);
    let life = stat(&state, OutStat::LifeRecoverable);
    let mana = stat(&state, OutStat::ManaUnreserved);
    let cap = stat(&state, OutStat::EnergyShieldRecoveryCap);
    assert_eq!(stat(&state, OutStat::MinimumBypass), 30.0);
    assert_eq!(stat(&state, OutStat::ChaosEnergyShieldBypass), 100.0);
    let es_bypass = 0.3;
    let protected = (mana / es_bypass - mana).min(cap);
    let source = (mana - protected).max(-life) + (mana + life).min(protected) / es_bypass;
    let shared = behind(life, source / 0.4 * (1.0 - 0.4), 1.0 - 0.4);
    assert_eq!(stat(&state, OutStat::SharedManaEffectiveLife), shared);
    let typed_protected = cap / (1.0 - es_bypass) * es_bypass;
    let typed_source =
        (mana - typed_protected).max(-life) + (mana + life).min(typed_protected) / es_bypass;
    let fire = behind(life, typed_source / 0.5 * (1.0 - 0.5), 1.0 - 0.5);
    let chaos = behind(life, mana / 0.4 * (1.0 - 0.4), 1.0 - 0.4);
    let effective = [
        OutStat::PhysicalManaEffectiveLife,
        OutStat::FireManaEffectiveLife,
        OutStat::ChaosManaEffectiveLife,
    ];
    assert_eq!(
        stats(&state, effective),
        [Some(shared), Some(fire), Some(chaos)]
    );
    let typed = [OutStat::FireMindOverMatter, OutStat::ColdMindOverMatter];
    assert_eq!(stats(&state, typed), [Some(10.0), Some(0.0)]);
    let flags = [
        OutStat::AnySpecificMindOverMatter,
        OutStat::OnlySharedMindOverMatter,
        OutStat::AnyBypass,
    ];
    let want = [Some(true), Some(false), Some(true)];
    assert_eq!(flags.map(|stat| flag_of(&state, stat)), want);
    let protected = cap / (1.0 - es_bypass) * es_bypass;
    let physical = stat(&state, OutStat::PhysicalTotalPool);
    assert_eq!(physical, behind(shared, protected, es_bypass));
    assert_eq!(stat(&state, OutStat::ChaosTotalPool), chaos);
}

#[test]
fn eternal_life_double_chaos_damage_and_ward_change_the_total_pools() {
    let mods = vec![
        flag("EternalLife"),
        flag("ChaosNotDoubleESDamage"),
        number("Ward", "BASE", 150.0),
        number("ChaosEnergyShieldBypass", "BASE", 50.0),
    ];
    let state = run_case(mods);
    let life = stat(&state, OutStat::LifeRecoverable);
    let cap = stat(&state, OutStat::EnergyShieldRecoveryCap);
    let ward = stat(&state, OutStat::Ward);
    let total = [OutStat::ChaosTotalPool, OutStat::ChaosTotalHitPool];
    let pool = life + cap / (1.0 - 0.5) / 1.0;
    assert_eq!(stats(&state, total), [Some(pool + ward), Some(pool)]);
    let state = run_case(vec![
        number("Ward", "BASE", 150.0),
        number("WardBypass", "BASE", 1.0),
    ]);
    let life = stat(&state, OutStat::LifeRecoverable);
    let cap = stat(&state, OutStat::EnergyShieldRecoveryCap);
    assert_eq!(stat(&state, OutStat::FireTotalPool), life + cap);
}

#[test]
fn damage_instead_reserving_life_recovers_its_cancellable_share() {
    let state = run_case(vec![flag("DamageInsteadReservesLife")]);
    let life = stat(&state, OutStat::Life);
    let share = stat(&state, OutStat::LifeCancellableReservation);
    let want = (share / 100.0 * life).max(1.0);
    assert_eq!(stat(&state, OutStat::LifeRecoverable), want);
}
