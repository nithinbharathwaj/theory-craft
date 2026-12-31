use std::collections::BTreeMap;
use std::num::NonZeroU32;

use tc_core::budget::RequestBudget;
use tc_core::model::ModValue;
use tc_moddb::{Precision, QueryCfg};

use super::*;
use crate::{ActorRef, PassKind, SkillCalc, SkillData, SkillFlags, SkillId, State};

const PLAYER: ActorRef = ActorRef::Player;

type Case<'c> = (&'c [(&'c str, ModValue)], &'c [(OutStat, f64)], f64);

fn run(
    flags: &[&str],
    data: &[(&str, ModValue)],
    stats: &[(OutStat, f64)],
) -> Result<Option<f64>, CalcError> {
    let mut budget = RequestBudget::default();
    let mut state = State::new(Precision::new(2).unwrap());
    state.add_actor(PLAYER, &mut budget).unwrap();
    let skill = SkillId::new("Skill").unwrap();
    let skill = state.add_skill(PLAYER, skill, &mut budget).unwrap();
    let entries: BTreeMap<Box<str>, ModValue> = data
        .iter()
        .map(|(key, value)| (Box::from(*key), value.clone()))
        .collect();
    let calc = SkillCalc::new(
        SkillFlags::from_iter(flags.iter().copied()),
        SkillData::try_from(entries).unwrap(),
        QueryCfg::table(),
        [None, None],
    );
    state.set_skill_calc(&skill, calc, &mut budget).unwrap();
    for (stat, value) in stats {
        state.set_stat(PLAYER, *stat, *value, &mut budget).unwrap();
    }
    let invocation = InvocationId {
        stage: ID,
        actor: PLAYER,
        skill: Some(skill),
        hand: None,
        pass: PassKind::Main,
        occurrence: NonZeroU32::MIN,
    };
    let stage = CombineDps;
    let mut ctx = StageCtx::new(&mut state, &mut budget, &stage, &invocation);
    stage.run(&mut ctx, &invocation)?;
    Ok(state.stats(PLAYER).unwrap().get(OutStat::AverageBurstHits))
}

#[test]
fn burst_hits_take_the_skill_data_then_repeats_then_the_held_value_then_one() {
    let average = [("averageBurstHits", ModValue::Number(3.0))];
    let repeats = |n| (OutStat::Repeats, n);
    let held = (OutStat::AverageBurstHits, 5.0);
    let cases: [Case<'_>; 4] = [
        (&average, &[repeats(2.0), held], 3.0),
        (&[], &[repeats(2.0), held], 2.0),
        (&[], &[repeats(1.0), held], 5.0),
        (&[], &[repeats(1.0)], 1.0),
    ];
    for (data, stats, want) in cases {
        assert_eq!(
            run(&[], data, stats).unwrap(),
            Some(want),
            "{data:?} {stats:?}"
        );
    }
}

#[test]
fn a_skill_hitting_with_each_weapon_doubles_its_burst_hits() {
    let doubles = [("doubleHitsWhenDualWielding", ModValue::Bool(true))];
    let repeats = [(OutStat::Repeats, 2.0)];
    let both = run(&["bothWeaponAttack"], &doubles, &repeats).unwrap();
    assert_eq!(both, Some(4.0));
    assert_eq!(run(&[], &doubles, &repeats).unwrap(), Some(2.0));
    assert_eq!(
        run(&["bothWeaponAttack"], &[], &repeats).unwrap(),
        Some(2.0)
    );
}

#[test]
fn burst_hits_without_repeats_are_pobs_lua_error() {
    assert!(matches!(
        run(&[], &[], &[]),
        Err(CalcError::NotANumber {
            stat: "Repeats",
            ..
        })
    ));
}
