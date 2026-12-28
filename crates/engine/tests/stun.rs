//! The stun stage: the stun threshold, the chance to avoid stuns, their durations and the chance
//! an average hit stuns.
#![allow(
    clippy::unwrap_used,
    clippy::panic,
    reason = "tests may unwrap and panic (docs/standards/rust.md)"
)]

mod common;

use tc_core::model::Modifier;
use tc_engine::perform::{
    BaseDefences, DamageTaken, HitAvoidance, Mitigation, Pools, Resistances, Stun, TakenFromHit,
};
use tc_engine::{
    ActorRef, CalcError, InvocationId, OutFamily, OutStat, Stage, StageCtx, StageId, State,
};

use common::DATA;
use common::stage::{modifier, number, run, stats};

const STUN_BASE_MULT: f64 = 200.0;
const STUN_BASE_DURATION: f64 = 0.5;
const SERVER_TICK_RATE: f64 = 30.303_030_303_030_3;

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

fn run_case(mut mods: Vec<Modifier>) -> State {
    mods.extend([
        number("Life", "BASE", 1000.0),
        number("Mana", "BASE", 500.0),
    ]);
    let (pools, resistances) = (Pools::new(&DATA), Resistances::new(&DATA));
    let (hit_avoidance, mitigation) = (HitAvoidance::new(&DATA), Mitigation::new(&DATA));
    let (damage_taken, taken_from_hit) = (DamageTaken::new(&DATA), TakenFromHit::new(&DATA));
    let stun = Stun::new(&DATA);
    let stages: [&dyn Stage; 9] = [
        &Enemy,
        &pools,
        &BaseDefences::new(),
        &resistances,
        &hit_avoidance,
        &mitigation,
        &damage_taken,
        &taken_from_hit,
        &stun,
    ];
    run(&stages, mods)
}

fn stat(state: &State, stat: OutStat) -> f64 {
    stats(state, [stat])[0].unwrap()
}

fn stun_damage(state: &State) -> f64 {
    stat(state, OutStat::TotalTakenHit) + stat(state, OutStat::PhysicalTakenHit) * 0.25
}

type Case = (&'static str, Vec<Modifier>, fn(&State) -> f64);

#[test]
fn stun_threshold_starts_from_energy_shield_mana_or_life_before_chaos_inoculation() {
    let cases: [Case; 4] = [
        (
            "energy shield",
            vec![
                number("EnergyShield", "BASE", 800.0),
                flag("StunThresholdBasedOnEnergyShieldInsteadOfLife"),
                number("StunThresholdEnergyShieldPercent", "BASE", 50.0),
            ],
            |state| stat(state, OutStat::EnergyShield) * 50.0 / 100.0,
        ),
        (
            "mana",
            vec![
                flag("StunThresholdBasedOnManaInsteadOfLife"),
                number("StunThresholdManaPercent", "BASE", 30.0),
            ],
            |state| stat(state, OutStat::Mana) * 30.0 / 100.0,
        ),
        (
            "life before chaos inoculation",
            vec![flag("ChaosInoculation"), number("Life", "INC", 50.0)],
            |_| 1000.0,
        ),
        (
            "life and a share of energy shield",
            vec![
                number("EnergyShield", "BASE", 800.0),
                flag("AddESToStunThreshold"),
                number("ESToStunThresholdPercent", "BASE", 20.0),
            ],
            |state| stat(state, OutStat::Life) + stat(state, OutStat::EnergyShield) * 20.0 / 100.0,
        ),
    ];
    for (name, mods, base) in cases {
        let state = run_case(mods);
        let want = base(&state);
        assert_eq!(stat(&state, OutStat::StunThreshold), want, "{name}");
    }
}

#[test]
fn stun_threshold_adds_flat_threshold_then_scales_by_increased_and_more() {
    let mods = vec![
        number("StunThreshold", "BASE", 200.0),
        number("StunThreshold", "INC", 50.0),
        number("StunThreshold", "MORE", 20.0),
    ];
    let state = run_case(mods);
    let life = stat(&state, OutStat::Life);
    let want = (life + 200.0) * 1.5 * 1.2;
    assert_eq!(stat(&state, OutStat::StunThreshold), want);
}

#[test]
fn stun_immune_avoids_every_stun_with_no_duration_or_chance() {
    let state = run_case(vec![flag("StunImmune"), number("AvoidStun", "BASE", 20.0)]);
    let outputs = [
        OutStat::StunAvoidChance,
        OutStat::StunDuration,
        OutStat::BlockDuration,
        OutStat::SelfStunChance,
    ];
    assert_eq!(
        stats(&state, outputs),
        [Some(100.0), Some(0.0), Some(0.0), Some(0.0)]
    );
}

#[test]
fn stun_avoid_chance_is_halved_by_energy_shield_above_the_hit_unless_it_protects_mana() {
    let mods = || {
        vec![
            number("EnergyShield", "BASE", 20000.0),
            number("AvoidStun", "BASE", 20.0),
        ]
    };
    let halved = run_case(mods());
    assert_eq!(stat(&halved, OutStat::StunAvoidChance), 100.0 - 80.0 * 0.5);
    let mut protecting = mods();
    protecting.push(flag("EnergyShieldProtectsMana"));
    let full = run_case(protecting);
    assert_eq!(stat(&full, OutStat::StunAvoidChance), 20.0);
}

#[test]
fn stun_durations_round_up_to_a_server_tick_after_duration_and_recovery() {
    let mods = vec![
        number("StunDuration", "INC", -25.0),
        number("StunRecovery", "INC", 40.0),
        number("BlockRecovery", "INC", 30.0),
        number("AvoidInterruptStun", "BASE", 130.0),
    ];
    let state = run_case(mods);
    let base = STUN_BASE_DURATION * 0.75;
    let tick = |recovery: f64| (base / recovery * SERVER_TICK_RATE).ceil() / SERVER_TICK_RATE;
    let outputs = [
        OutStat::StunDuration,
        OutStat::BlockDuration,
        OutStat::InterruptStunAvoidChance,
    ];
    let want = [tick(1.4), tick(1.7), 100.0];
    assert_eq!(stats(&state, outputs), want.map(Some));
}

#[test]
fn self_stun_chance_is_0_below_the_minimum_and_scaled_by_the_chance_not_to_avoid_above_it() {
    let below = run_case(vec![number("StunThreshold", "BASE", 100_000.0)]);
    let threshold = stat(&below, OutStat::StunThreshold);
    assert!(STUN_BASE_MULT * stun_damage(&below) / threshold < 20.0);
    assert_eq!(stat(&below, OutStat::SelfStunChance), 0.0);

    let mods = vec![
        number("StunThreshold", "BASE", 30_000.0),
        number("AvoidStun", "BASE", 25.0),
    ];
    let above = run_case(mods);
    let chance = STUN_BASE_MULT * stun_damage(&above) / stat(&above, OutStat::StunThreshold);
    assert!(chance > 20.0 && chance < 100.0, "{chance}");
    assert_eq!(stat(&above, OutStat::SelfStunChance), chance * 75.0 / 100.0);
}
