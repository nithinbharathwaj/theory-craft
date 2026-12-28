//! The hits to die stage and the enemy's skill time: the hits a build survives, its effective
//! hit pool and survival time, and the life loss lost over time.
#![allow(
    clippy::unwrap_used,
    clippy::panic,
    reason = "tests may unwrap and panic (docs/standards/rust.md)"
)]

mod common;

use tc_core::canon::{CanonKey, CanonValue};
use tc_core::model::Modifier;
use tc_data::{FileName, GameData};
use tc_engine::perform::{
    BaseDefences, Block, DamageTaken, EhpPools, HitAvoidance, HitsToDie, Mitigation, Pools,
    Resistances, TakenFromHit,
};
use tc_engine::{
    ActorRef, CalcError, InvocationId, OutFamily, OutStat, Stage, StageCtx, StageId, State,
};

use common::stage::{modifier, number, run, stats, unsupported};
use common::{DATA, data_with};

const ENEMY_SPEED: f64 = 700.0;

type EnemyMods = &'static [(&'static str, &'static str, f64)];

struct Enemy(EnemyMods);

impl Stage for Enemy {
    fn id(&self) -> StageId {
        StageId::new("test.enemy")
    }

    fn writes(&self) -> &'static [OutFamily] {
        &[]
    }

    fn run(&self, ctx: &mut StageCtx<'_>, _: &InvocationId) -> Result<(), CalcError> {
        ctx.add_mod(ActorRef::Enemy, number("Accuracy", "BASE", 1000.0))?;
        for &(name, kind, value) in self.0 {
            let modifier = if kind == "FLAG" {
                modifier(name, kind, "true", "")
            } else {
                number(name, kind, value)
            };
            ctx.add_mod(ActorRef::Enemy, modifier)?;
        }
        Ok(())
    }
}

fn run_case(enemy: &Enemy, mods: Vec<Modifier>) -> State {
    run_on(&DATA, enemy, mods)
}

fn run_on(data: &GameData, enemy: &Enemy, mut mods: Vec<Modifier>) -> State {
    mods.extend([
        number("Life", "BASE", 1000.0),
        number("Mana", "BASE", 500.0),
    ]);
    let (pools, resistances, block) = (Pools::new(data), Resistances::new(data), Block::new(data));
    let (hit_avoidance, mitigation) = (HitAvoidance::new(data), Mitigation::new(data));
    let (damage_taken, taken_from_hit) = (DamageTaken::new(data), TakenFromHit::new(data));
    let hits_to_die = HitsToDie::new(data);
    let stages: [&dyn Stage; 11] = [
        enemy,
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
    ];
    run(&stages, mods)
}

fn stat(state: &State, stat: OutStat) -> f64 {
    stats(state, [stat])[0].unwrap()
}

#[test]
fn enemy_skill_time_divides_the_enemy_speed_by_its_speed_and_action_speed() {
    let cases: [(EnemyMods, f64, f64); 5] = [
        (&[("Speed", "INC", 40.0)], 1.4, 1.0),
        (
            &[
                ("TemporalChainsActionSpeed", "INC", -90.0),
                ("ActionSpeed", "INC", -10.0),
            ],
            1.0,
            1.0 + (-75.0 - 10.0) / 100.0,
        ),
        (
            &[
                ("UnaffectedBySlows", "FLAG", 0.0),
                ("ActionSpeed", "INC", -10.0),
                ("ActionSpeed", "INC", 20.0),
            ],
            1.0,
            1.2,
        ),
        (
            &[
                ("MinimumActionSpeed", "MAX", 50.0),
                ("ActionSpeed", "INC", -80.0),
            ],
            1.0,
            0.5,
        ),
        (
            &[
                ("MaximumActionSpeedReduction", "MAX", 30.0),
                ("ActionSpeed", "INC", 50.0),
            ],
            1.0,
            0.7,
        ),
    ];
    for (enemy, speed, action) in cases {
        let state = run_case(&Enemy(enemy), Vec::new());
        let time = stat(&state, OutStat::EnemySkillTime);
        assert_eq!(time, ENEMY_SPEED / speed / 1000.0 / action, "{enemy:?}");
        let survival = stat(&state, OutStat::TotalNumberOfHits) * time;
        assert_eq!(
            stat(&state, OutStat::EHPSurvivalTime),
            survival,
            "{enemy:?}"
        );
    }
}

#[test]
fn configured_damage_chance_averages_each_types_avoid_chance_over_the_types() {
    let state = run_case(
        &Enemy(&[]),
        vec![number("AvoidFireDamageChance", "BASE", 50.0)],
    );
    assert_eq!(stat(&state, OutStat::ConfiguredDamageChance), 90.0);
    let plain = run_case(&Enemy(&[]), Vec::new());
    assert_eq!(stat(&plain, OutStat::ConfiguredDamageChance), 100.0);
    assert!(
        stat(&state, OutStat::NumberOfMitigatedDamagingHits)
            > stat(&plain, OutStat::NumberOfMitigatedDamagingHits)
    );
    assert_eq!(
        stat(&state, OutStat::NumberOfDamagingHits),
        stat(&plain, OutStat::NumberOfDamagingHits)
    );
}

#[test]
fn life_loss_lost_adds_each_part_lost_over_four_seconds_and_over_the_survival_time() {
    let state = run_case(
        &Enemy(&[]),
        vec![
            number("LifeLossPrevented", "BASE", 20.0),
            number("LifeLossLost", "BASE", 50.0),
            number("LifeLossBelowHalfPrevented", "BASE", 40.0),
            number("LifeLossBelowHalfLost", "BASE", 100.0),
        ],
    );
    let above = stat(&state, OutStat::LifeLossLostOverTime);
    let below = stat(&state, OutStat::LifeBelowHalfLossLostOverTime);
    assert!(above > 0.0 && below > 0.0);
    let lost = above * 0.5 + below * 1.0;
    let survival = stat(&state, OutStat::EHPSurvivalTime);
    assert_eq!(stat(&state, OutStat::LifeLossLostMax), lost / 4.0);
    assert_eq!(
        stat(&state, OutStat::LifeLossLostAvg),
        lost / (survival + 4.0)
    );
    assert_eq!(
        stat(&state, OutStat::NetLifeRecoupAndLossLostOverTimeMax),
        -(lost / 4.0)
    );
    assert!(unsupported(&state).is_empty());
}

#[test]
fn life_loss_outputs_are_absent_without_life_loss_prevented_and_recoup_is_reported() {
    let state = run_case(&Enemy(&[]), vec![number("LifeRecoup", "BASE", 10.0)]);
    let absent = stats(
        &state,
        [
            OutStat::LifeLossLostOverTime,
            OutStat::LifeLossLostMax,
            OutStat::NetLifeRecoupAndLossLostOverTimeAvg,
        ],
    );
    assert_eq!(absent, [None; 3]);
    assert_eq!(unsupported(&state), ["defence.recoup"]);
}

#[test]
fn recoup_with_life_loss_prevented_reports_its_net_recovery_unmodelled() {
    let state = run_case(
        &Enemy(&[]),
        vec![
            number("LifeRecoup", "BASE", 10.0),
            number("LifeLossPrevented", "BASE", 20.0),
        ],
    );
    assert_eq!(unsupported(&state), ["defence.recoup"]);
}

#[test]
fn two_allies_holding_life_report_the_order_they_take_damage_unmodelled() {
    let lifeless = vec![
        number("FrostGlobeHealth", "BASE", 100.0),
        number("FrostGlobeDamageMitigation", "BASE", 20.0),
        number("TakenFromSpectresBeforeYou", "BASE", 10.0),
    ];
    let state = run_case(&Enemy(&[]), lifeless.clone());
    assert!(unsupported(&state).is_empty());
    let mut both = lifeless;
    both.push(number("TotalSpectreLife", "BASE", 200.0));
    let state = run_case(&Enemy(&[]), both);
    assert_eq!(unsupported(&state), ["defence.ally_order"]);
}

fn four_iterations() -> GameData {
    data_with(FileName::Constants, |record| {
        let CanonValue::Object(tables) = record else {
            panic!("{record:?}");
        };
        let Some(CanonValue::Object(misc)) = tables.get_mut(&CanonKey::Str("misc".into())) else {
            panic!("{tables:?}");
        };
        let key = CanonKey::Str("ehpCalcMaxIterationsToCalc".into());
        misc.insert(key, CanonValue::Number(4.0));
    })
}

#[test]
fn recoup_limits_the_speed_up_of_the_mitigated_hits_to_die() {
    let data = four_iterations();
    let life = vec![number("Life", "BASE", 100_000.0)];
    let plain = run_on(&data, &Enemy(&[]), life.clone());
    let unmitigated = stat(&plain, OutStat::NumberOfDamagingHits);
    assert_eq!(
        stat(&plain, OutStat::NumberOfMitigatedDamagingHits),
        unmitigated
    );
    let mut recoup = life;
    recoup.push(number("LifeRecoup", "BASE", 10.0));
    let recoup = run_on(&data, &Enemy(&[]), recoup);
    assert_eq!(stat(&recoup, OutStat::NumberOfDamagingHits), unmitigated);
    assert!(stat(&recoup, OutStat::NumberOfMitigatedDamagingHits) < unmitigated);
}

#[test]
fn life_loss_prevented_limits_the_speed_up_of_both_hits_to_die_runs() {
    let mods = vec![
        number("Life", "BASE", 100_000.0),
        number("LifeLossPrevented", "BASE", 20.0),
    ];
    let state = run_on(&four_iterations(), &Enemy(&[]), mods);
    assert_eq!(
        stat(&state, OutStat::NumberOfDamagingHits),
        stat(&state, OutStat::NumberOfMitigatedDamagingHits)
    );
}

#[test]
fn life_loss_lost_over_time_comes_from_the_mitigated_hits() {
    let mods = vec![
        number("Life", "BASE", 100_000.0),
        number("LifeLossPrevented", "BASE", 20.0),
        number("BlockChance", "BASE", 50.0),
        number("BlockChanceMax", "BASE", 75.0),
        number("LifeOnBlock", "BASE", 100.0),
    ];
    let state = run_on(&four_iterations(), &Enemy(&[]), mods);
    assert_eq!(stat(&state, OutStat::NumberOfMitigatedDamagingHits), 1.0);
    let block = stat(&state, OutStat::EffectiveAverageBlockChance) / 100.0;
    let block_effect = 1.0 - block * stat(&state, OutStat::BlockEffect) / 100.0;
    assert!(block_effect < 1.0);
    let hits = [
        OutStat::ChaosTakenHit,
        OutStat::FireTakenHit,
        OutStat::ColdTakenHit,
        OutStat::LightningTakenHit,
        OutStat::PhysicalTakenHit,
    ];
    let lost = stats(&state, hits)
        .map(Option::unwrap)
        .into_iter()
        .fold(0.0, |lost, hit| lost + hit * block_effect * 20.0 / 100.0);
    assert_eq!(stat(&state, OutStat::LifeLossLostOverTime), lost);
}
