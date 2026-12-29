use std::num::NonZeroU32;

use tc_core::budget::RequestBudget;
use tc_core::canon;
use tc_core::model::Modifier;
use tc_moddb::{Precision, QueryCfg};

use super::*;
use crate::{PassKind, SkillCalc, SkillData, SkillFlags, SkillId, State};

fn flag_mod(name: &str) -> Modifier {
    let json =
        format!(r#"{{"flags":0,"keywordFlags":0,"name":"{name}","type":"FLAG","value":true}}"#);
    Modifier::try_from(&canon::decode(json.as_bytes()).unwrap()).unwrap()
}

/// A player's skill after costs and speed, as the stage reads it.
#[derive(Default)]
struct Case {
    flags: Vec<&'static str>,
    skill_mods: Vec<&'static str>,
    player_mods: Vec<&'static str>,
    stats: Vec<(OutStat, f64)>,
    has: Vec<(OutStat, bool)>,
}

impl Case {
    /// A spell at `speed` costing `mana`, with no cost per second yet.
    fn spell(mana: f64, speed: f64) -> Self {
        Self {
            stats: vec![
                (OutStat::ManaCost, mana),
                (OutStat::ManaPerSecondCost, 0.0),
                (OutStat::Speed, speed),
            ],
            has: vec![
                (OutStat::ManaHasCost, true),
                (OutStat::ManaPerSecondHasCost, false),
            ],
            ..Self::default()
        }
    }

    fn run(self) -> Result<State, CalcError> {
        let mut budget = RequestBudget::default();
        let mut state = State::new(Precision::new(2).unwrap());
        state.add_actor(ActorRef::Player, &mut budget).unwrap();
        let id = SkillId::new("FireballPlayer").unwrap();
        let skill = state.add_skill(ActorRef::Player, id, &mut budget).unwrap();
        let mut flags = SkillFlags::default();
        for flag in self.flags {
            flags.set(flag);
        }
        let calc = SkillCalc::new(flags, SkillData::default(), QueryCfg::table(), [None, None]);
        state.set_skill_calc(&skill, calc, &mut budget).unwrap();
        let list = state.skill(&skill).unwrap().mod_list();
        let mod_db = state.mod_db(ActorRef::Player).unwrap();
        for name in self.skill_mods {
            state
                .world_mut()
                .add_mod(list, flag_mod(name), &mut budget)
                .unwrap();
        }
        for name in self.player_mods {
            state
                .world_mut()
                .add_mod(mod_db, flag_mod(name), &mut budget)
                .unwrap();
        }
        for (stat, value) in self.stats {
            state
                .set_stat(ActorRef::Player, stat, value, &mut budget)
                .unwrap();
        }
        let stats = state.stats_mut(ActorRef::Player).unwrap();
        for (stat, value) in self.has {
            stats.set_flag(stat, value, &mut budget).unwrap();
        }
        let invocation = InvocationId {
            stage: ID,
            actor: ActorRef::Player,
            skill: Some(skill),
            hand: None,
            pass: PassKind::Main,
            occurrence: NonZeroU32::MIN,
        };
        let mut ctx = StageCtx::new(&mut state, &mut budget, &PerSecondCosts, &invocation);
        PerSecondCosts.run(&mut ctx, &invocation)?;
        Ok(state)
    }
}

fn stat(state: &State, stat: OutStat) -> Option<f64> {
    state.stats(ActorRef::Player).unwrap().get(stat)
}

fn has(state: &State, stat: OutStat) -> Option<bool> {
    state.stats(ActorRef::Player).unwrap().flag(stat)
}

fn mechanics(state: &State) -> Vec<&'static str> {
    state
        .diagnostics()
        .iter()
        .filter_map(|diagnostic| match diagnostic.kind {
            DiagnosticKind::Unsupported { mechanic } => Some(mechanic),
            _ => None,
        })
        .collect()
}

#[test]
fn upfront_mana_cost_times_speed_is_the_mana_cost_per_second() {
    let state = Case::spell(12.0, 1.5).run().unwrap();
    assert_eq!(stat(&state, OutStat::ManaPerSecondCost), Some(12.0 * 1.5));
    assert_eq!(has(&state, OutStat::ManaPerSecondHasCost), Some(true));
    assert_eq!(stat(&state, OutStat::LifePerSecondCost), None);
    assert_eq!(mechanics(&state), Vec::<&str>::new());
}

#[test]
fn cooldown_without_speed_uses_once_per_cooldown_divided_by_repeats() {
    let mut case = Case::spell(12.0, 0.0);
    case.stats
        .extend([(OutStat::Cooldown, 4.0), (OutStat::Repeats, 2.0)]);
    let state = case.run().unwrap();
    assert_eq!(
        stat(&state, OutStat::ManaPerSecondCost),
        Some(12.0 * 0.25 / 2.0)
    );
}

#[test]
fn speed_wins_over_a_positive_cooldown_and_a_zero_cooldown_keeps_the_speed() {
    for cooldown in [4.0, 0.0] {
        let mut case = Case::spell(10.0, 2.0);
        case.stats.push((OutStat::Cooldown, cooldown));
        let state = case.run().unwrap();
        assert_eq!(
            stat(&state, OutStat::ManaPerSecondCost),
            Some(20.0),
            "{cooldown}"
        );
    }
}

#[test]
fn no_speed_and_no_cooldown_or_no_positive_cost_writes_nothing() {
    for case in [Case::spell(12.0, 0.0), Case::spell(0.0, 2.0)] {
        let state = case.run().unwrap();
        assert_eq!(stat(&state, OutStat::ManaPerSecondCost), Some(0.0));
        assert_eq!(has(&state, OutStat::ManaPerSecondHasCost), Some(false));
    }
}

#[test]
fn an_existing_cost_per_second_is_kept_without_eldritch_battery() {
    let mut case = Case::spell(12.0, 2.0);
    case.stats[1] = (OutStat::ManaPerSecondCost, 5.0);
    case.has[1] = (OutStat::ManaPerSecondHasCost, true);
    let state = case.run().unwrap();
    assert_eq!(stat(&state, OutStat::ManaPerSecondCost), Some(5.0));
}

#[test]
fn eldritch_battery_moves_the_mana_cost_per_second_onto_energy_shield() {
    let mut case = Case::spell(12.0, 2.0);
    case.player_mods = vec!["EnergyShieldProtectsMana"];
    case.stats[1] = (OutStat::ManaPerSecondCost, 5.0);
    case.has[1] = (OutStat::ManaPerSecondHasCost, true);
    case.stats.push((OutStat::ESCost, 3.0));
    case.has.push((OutStat::ESHasCost, true));
    let state = case.run().unwrap();
    // Mana first, then the energy shield cost adds to the same total.
    assert_eq!(
        stat(&state, OutStat::ESPerSecondCost),
        Some(12.0 * 2.0 + 3.0 * 2.0)
    );
    assert_eq!(has(&state, OutStat::ESPerSecondHasCost), Some(true));
    assert_eq!(stat(&state, OutStat::ManaPerSecondCost), Some(5.0));
}

#[test]
fn a_soul_cost_writes_the_soul_cost_per_second() {
    let mut case = Case::spell(0.0, 2.0);
    case.stats.push((OutStat::SoulCost, 4.0));
    case.has.push((OutStat::SoulHasCost, true));
    let state = case.run().unwrap();
    assert_eq!(stat(&state, OutStat::SoulPerSecondCost), Some(8.0));
    assert_eq!(has(&state, OutStat::SoulPerSecondHasCost), Some(true));
}

#[test]
fn a_crossbow_pays_once_per_firing_and_reload_and_nothing_without_bolts() {
    let mut case = Case::spell(10.0, 3.0);
    case.stats.extend([
        (OutStat::EffectiveReloadTime, 0.5),
        (OutStat::TotalFiringTime, 1.5),
        (OutStat::EffectiveBoltCount, 3.0),
        (OutStat::Repeats, 2.0),
    ]);
    let state = case.run().unwrap();
    assert_eq!(stat(&state, OutStat::ManaPerSecondCost), Some(10.0 / 2.0));

    let mut case = Case::spell(10.0, 3.0);
    case.stats.push((OutStat::EffectiveReloadTime, 0.5));
    let state = case.run().unwrap();
    assert_eq!(stat(&state, OutStat::ManaPerSecondCost), Some(0.0));
    assert_eq!(has(&state, OutStat::ManaPerSecondHasCost), Some(true));
}

#[test]
fn a_totem_uses_its_placement_speed_over_its_speed_and_cooldown_divided_by_repeats() {
    let mut case = Case {
        flags: vec!["totem"],
        skill_mods: vec!["HasSeals", "DamageSeal", "UseMaxUnleash"],
        ..Case::spell(12.0, 5.0)
    };
    case.stats.extend([
        (OutStat::TotemPlacementSpeed, 2.0),
        (OutStat::Cooldown, 4.0),
        (OutStat::Repeats, 3.0),
    ]);
    let state = case.run().unwrap();
    assert_eq!(
        stat(&state, OutStat::ManaPerSecondCost),
        Some(12.0 * 2.0 / 3.0)
    );
    assert_eq!(mechanics(&state), Vec::<&str>::new());
}

#[test]
fn a_totem_without_placement_speed_uses_once_per_cooldown() {
    let mut case = Case {
        flags: vec!["totem"],
        ..Case::spell(12.0, 5.0)
    };
    case.stats.extend([
        (OutStat::TotemPlacementSpeed, 0.0),
        (OutStat::Cooldown, 4.0),
    ]);
    let state = case.run().unwrap();
    assert_eq!(stat(&state, OutStat::ManaPerSecondCost), Some(12.0 / 4.0));
}

#[test]
fn a_trap_or_mine_uses_once_per_cooldown_else_its_speed_without_repeats() {
    for (flag, speed, cooldown, cooldown_stat, want) in [
        (
            "trap",
            OutStat::TrapThrowingSpeed,
            4.0,
            OutStat::TrapCooldown,
            12.0 * (1.0 / 4.0),
        ),
        (
            "mine",
            OutStat::MineLayingSpeed,
            5.0,
            OutStat::Cooldown,
            12.0 * (1.0 / 5.0),
        ),
        (
            "trap",
            OutStat::TrapThrowingSpeed,
            0.0,
            OutStat::TrapCooldown,
            12.0 * 3.0,
        ),
        (
            "mine",
            OutStat::MineLayingSpeed,
            0.0,
            OutStat::Cooldown,
            12.0 * 3.0,
        ),
    ] {
        let mut case = Case {
            flags: vec![flag],
            ..Case::spell(12.0, 5.0)
        };
        case.stats.extend([
            (speed, 3.0),
            (cooldown_stat, cooldown),
            (OutStat::Repeats, 2.0),
        ]);
        let state = case.run().unwrap();
        assert_eq!(
            stat(&state, OutStat::ManaPerSecondCost),
            Some(want),
            "{flag}"
        );
        assert_eq!(mechanics(&state), Vec::<&str>::new());
    }
}

#[test]
fn full_unleash_seals_are_unsupported() {
    let case = Case {
        skill_mods: vec!["HasSeals", "DamageSeal", "UseMaxUnleash"],
        ..Case::spell(12.0, 2.0)
    };
    let state = case.run().unwrap();
    assert_eq!(mechanics(&state), [UNSUPPORTED_RATE]);
    assert_eq!(stat(&state, OutStat::ManaPerSecondCost), Some(0.0));
}

#[test]
fn seals_without_full_unleash_use_the_speed() {
    let case = Case {
        skill_mods: vec!["HasSeals", "DamageSeal"],
        ..Case::spell(12.0, 2.0)
    };
    let state = case.run().unwrap();
    assert_eq!(stat(&state, OutStat::ManaPerSecondCost), Some(24.0));
    assert_eq!(mechanics(&state), Vec::<&str>::new());
}

#[test]
fn a_cost_with_no_speed_stat_is_an_error() {
    let mut case = Case::spell(12.0, 1.0);
    case.stats.retain(|(stat, _)| *stat != OutStat::Speed);
    let err = case.run().unwrap_err();
    assert!(
        matches!(err, CalcError::NotANumber { stat: "Speed", .. }),
        "{err}"
    );
}
