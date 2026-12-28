//! The maximum hit stage: the hit pools with what stands in front of them, the maximum hit of
//! each type and the EHP against damage over time.
#![allow(
    clippy::unwrap_used,
    clippy::panic,
    reason = "tests may unwrap and panic (docs/standards/rust.md)"
)]

mod common;

use tc_core::model::Modifier;
use tc_engine::perform::{
    BaseDefences, Block, DamageTaken, EhpPools, HitAvoidance, HitsToDie, MaximumHit, Mitigation,
    Pools, Resistances, TakenFromHit,
};
use tc_engine::{
    ActorRef, CalcError, InvocationId, OutFamily, OutStat, Stage, StageCtx, StageId, State,
};

use common::DATA;
use common::stage::{modifier, number, run, stats};

const POOLS: [OutStat; 5] = [
    OutStat::PhysicalTotalHitPool,
    OutStat::LightningTotalHitPool,
    OutStat::ColdTotalHitPool,
    OutStat::FireTotalHitPool,
    OutStat::ChaosTotalHitPool,
];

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

fn run_case(mut mods: Vec<Modifier>, maximum: bool) -> State {
    mods.extend([
        number("Life", "BASE", 1000.0),
        number("Mana", "BASE", 500.0),
    ]);
    let (pools, resistances, block) = (
        Pools::new(&DATA),
        Resistances::new(&DATA),
        Block::new(&DATA),
    );
    let (hit_avoidance, mitigation) = (HitAvoidance::new(&DATA), Mitigation::new(&DATA));
    let (damage_taken, taken_from_hit) = (DamageTaken::new(&DATA), TakenFromHit::new(&DATA));
    let (hits_to_die, maximum_hit) = (HitsToDie::new(&DATA), MaximumHit::new(&DATA));
    let stages: [&dyn Stage; 12] = [
        &Enemy,
        &pools,
        &resistances,
        &block,
        &BaseDefences::new(),
        &hit_avoidance,
        &mitigation,
        &damage_taken,
        &taken_from_hit,
        &EhpPools::new(),
        &hits_to_die,
        &maximum_hit,
    ];
    let count = if maximum { 12 } else { 11 };
    run(&stages[..count], mods)
}

fn hit_pools(state: &State) -> [f64; 5] {
    stats(state, POOLS).map(Option::unwrap)
}

fn pools_around(mods: &[Modifier]) -> ([f64; 5], [f64; 5]) {
    let before = hit_pools(&run_case(mods.to_vec(), false));
    (before, hit_pools(&run_case(mods.to_vec(), true)))
}

#[test]
fn hit_pools_add_the_ward_unless_bypassed_and_the_largest_aegis_of_each_type() {
    let mods = [
        number("Ward", "BASE", 100.0),
        number("AegisValue", "MAX", 50.0),
        number("FireAegisValue", "MAX", 30.0),
        number("ElementalAegisValue", "MAX", 60.0),
    ];
    let (before, after) = pools_around(&mods);
    let added = [150.0, 160.0, 160.0, 190.0, 150.0];
    for ((before, after), added) in before.iter().zip(after).zip(added) {
        assert_eq!(after, before + added);
    }
    let mut bypassed = mods.to_vec();
    bypassed.push(number("WardBypass", "BASE", 100.0));
    let (before, after) = pools_around(&bypassed);
    assert_eq!(after[0], before[0] + 50.0);
}

#[test]
fn hit_pools_stretch_behind_the_shared_guard_alone_and_the_allies_taking_a_share_first() {
    let mut guard = vec![
        number("ColdGuardAbsorbRate", "BASE", 50.0),
        number("ColdGuardAbsorbLimit", "BASE", 200.0),
    ];
    let (before, after) = pools_around(&guard);
    assert_eq!(after[2], before[2]);
    guard.extend([
        number("GuardAbsorbRate", "BASE", 50.0),
        number("GuardAbsorbLimit", "MAX", 200.0),
    ]);
    let (before, after) = pools_around(&guard);
    assert_eq!([after[0], after[2]], [before[0] + 200.0, before[2] + 200.0]);
    let frost = [
        number("FrostGlobeHealth", "BASE", 100.0),
        number("FrostGlobeDamageMitigation", "BASE", 20.0),
    ];
    let (before, after) = pools_around(&frost);
    assert_eq!(after[0], before[0] - 400.0 + 400.0 / 0.8);
    let companion = [
        number("TakenFromCompanionBeforeYou", "BASE", 100.0),
        number("TotalCompanionLife", "BASE", 300.0),
    ];
    let (before, after) = pools_around(&companion);
    assert_eq!(after[0], before[0] + 300.0);
}

#[test]
fn ignoring_the_base_damage_reduction_drops_it_from_the_maximum_hit() {
    let maximum = |mods: Vec<Modifier>| {
        let mut mods = mods;
        mods.push(number("Armour", "BASE", 1000.0));
        stats(&run_case(mods, true), [OutStat::PhysicalMaximumHitTaken])[0].unwrap()
    };
    let reduced = vec![number("PhysicalDamageReductionWhenHit", "BASE", 20.0)];
    let plain = maximum(Vec::new());
    assert!(maximum(reduced.clone()) > plain);
    let mut ignored = reduced;
    ignored.push(modifier(
        "SelfIgnoreBasePhysicalDamageReduction",
        "FLAG",
        "true",
        "",
    ));
    assert_eq!(maximum(ignored), plain);
}

#[test]
fn second_minimal_maximum_hit_is_the_second_smallest_of_the_types() {
    let state = run_case(vec![number("FireResist", "BASE", 30.0)], true);
    let [mut sorted @ .., second] = stats(
        &state,
        [
            OutStat::PhysicalMaximumHitTaken,
            OutStat::LightningMaximumHitTaken,
            OutStat::ColdMaximumHitTaken,
            OutStat::FireMaximumHitTaken,
            OutStat::ChaosMaximumHitTaken,
            OutStat::SecondMinimalMaximumHitTaken,
        ],
    )
    .map(Option::unwrap);
    sorted.sort_by(f64::total_cmp);
    assert_eq!(second, sorted[1]);
}
