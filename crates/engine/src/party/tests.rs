use std::num::NonZeroU32;

use tc_core::RequestBudget;
use tc_core::calc::damage::{DamageType, DamageTypeMap};
use tc_core::model::{
    HiddenTags, KeywordFlags, ModFlags, ModKind, ModName, ModValue, Modifier, VarId,
};

use super::{PartyMembers, UNREADABLE};
use crate::offence::resist::EnemyResist;
use crate::perform::{Charges, MiscBuffs, SpeedMods};
use crate::setup::new_state;
use crate::test_data::DATA;
use crate::{
    ActorRef, CfgSel, DiagnosticKind, InvocationId, OutStat, PassKind, Stage, StageCtx, State,
};

fn party(text: &str) -> PartyMembers {
    let mut party = PartyMembers::default();
    party.member.read(text).unwrap();
    party
}

fn new_mod(name: &str, kind: ModKind, value: ModValue) -> Modifier {
    Modifier {
        name: ModName::from_pob(name),
        kind,
        value,
        flags: ModFlags::empty(),
        keyword_flags: KeywordFlags::empty(),
        source: None,
        tags: Box::default(),
        hidden_tags: HiddenTags::default(),
        source_slot: None,
    }
}

fn flag(name: &str) -> Modifier {
    new_mod(name, ModKind::Flag, ModValue::Bool(true))
}

fn number(name: &str, kind: ModKind, value: f64) -> Modifier {
    new_mod(name, kind, ModValue::Number(value))
}

fn run(stage: &dyn Stage, text: &str, mods: &[Modifier]) -> State {
    run_as(ActorRef::Player, stage, text, mods)
}

fn run_as(actor: ActorRef, stage: &dyn Stage, text: &str, mods: &[Modifier]) -> State {
    let budget = &mut RequestBudget::default();
    let mut state = new_state(&DATA, budget).unwrap();
    let invocation = InvocationId {
        stage: stage.id(),
        actor,
        skill: None,
        hand: None,
        pass: PassKind::Main,
        occurrence: NonZeroU32::MIN,
    };
    let mut ctx = StageCtx::new(&mut state, budget, stage, &invocation);
    ctx.set_party(party(text));
    let combat = VarId::from_pob("Combat");
    ctx.set_condition(actor, combat, true).unwrap();
    for modifier in mods {
        ctx.add_mod(actor, modifier.clone()).unwrap();
    }
    stage.run(&mut ctx, &invocation).unwrap();
    state
}

fn stat(state: &State, stat: OutStat) -> Option<f64> {
    state.stats(ActorRef::Player).unwrap().get(stat)
}

fn kinds(state: &State) -> Vec<&DiagnosticKind> {
    state.diagnostics().iter().map(|d| &d.kind).collect()
}

#[test]
fn fortification_takes_the_partys_stacks_under_its_flag() {
    let fortified = br##"{"#1":{"type":"Condition","var":"Fortified"},"flags":0,"keywordFlags":0,"name":"Fortified","source":"Base","type":"FLAG","value":true}"##;
    let fortified = Modifier::try_from(&tc_core::canon::decode(fortified).unwrap()).unwrap();
    let fortify = [
        number("MaximumFortification", ModKind::Base, 20.0),
        fortified,
    ];
    let with = |text: &str| {
        stat(
            &run(&MiscBuffs::new(), text, &fortify),
            OutStat::FortificationStacks,
        )
    };
    assert_eq!(
        with("PartyMemberFortifyEqualToYours\nFortificationStacks=7"),
        Some(7.0)
    );
    assert_eq!(with("FortificationStacks=7"), None);
    assert_eq!(
        with("PartyMemberFortifyEqualToYours\nFortificationStacks=0"),
        None
    );
    assert_eq!(with("PartyMemberFortifyEqualToYours"), None);
}

#[test]
fn fortification_party_stacks_that_are_a_table_are_reported() {
    let state = run(
        &MiscBuffs::new(),
        "PartyMemberFortifyEqualToYours\nFortificationStacks.x=7",
        &[],
    );
    assert_eq!(kinds(&state), [&UNREADABLE]);
    assert_eq!(stat(&state, OutStat::FortificationStacks), None);
}

#[test]
fn endurance_maximum_takes_the_partys_under_its_flag_after_an_override() {
    let own = [number("EnduranceChargesMax", ModKind::Base, 2.0)];
    let with = |text: &str, mods: &[Modifier]| {
        stat(
            &run(&Charges::new(), text, mods),
            OutStat::EnduranceChargesMax,
        )
    };
    let linked = "PartyMemberMaximumEnduranceChargesEqualToYours\nEnduranceChargesMax=5";
    assert_eq!(with(linked, &own), Some(5.0));
    assert_eq!(with("EnduranceChargesMax=5", &own), Some(2.0));
    assert_eq!(
        with("PartyMemberMaximumEnduranceChargesEqualToYours", &own),
        Some(2.0)
    );
    let overridden = [number("EnduranceChargesMax", ModKind::Override, 3.0)];
    assert_eq!(with(linked, &overridden), Some(3.0));
}

#[test]
fn movement_speed_takes_the_partys_unrounded_under_the_players_flag() {
    let speed = SpeedMods::new(&DATA);
    let linked = [flag("MovementSpeedEqualHighestLinkedPlayers")];
    let with =
        |text: &str, mods: &[Modifier]| stat(&run(&speed, text, mods), OutStat::MovementSpeedMod);
    assert_eq!(with("MovementSpeedMod=1.23456", &linked), Some(1.23456));
    assert_eq!(with("", &linked), Some(1.0));
    assert_eq!(with("MovementSpeedMod=1.5", &[]), Some(1.0));
    let state = run(&speed, "MovementSpeedMod.x=1", &linked);
    assert_eq!(kinds(&state), [&UNREADABLE]);
}

#[test]
fn movement_speed_linked_to_the_party_on_another_actor_is_reported() {
    let linked = [flag("MovementSpeedEqualHighestLinkedPlayers")];
    let state = run_as(
        ActorRef::Enemy,
        &SpeedMods::new(&DATA),
        "MovementSpeedMod=2",
        &linked,
    );
    assert_eq!(kinds(&state), [&UNREADABLE]);
    let speed = state
        .stats(ActorRef::Enemy)
        .unwrap()
        .get(OutStat::MovementSpeedMod);
    assert_eq!(speed, Some(1.0));
}

fn fire_resist(text: &str) -> (f64, Vec<DiagnosticKind>) {
    let config = DamageTypeMap::from_fn(|_| None);
    let resist = EnemyResist::new(&DATA, config).unwrap();
    let stage = MiscBuffs::new();
    let mut state = run(&stage, text, &[]);
    let budget = &mut RequestBudget::default();
    let invocation = InvocationId {
        stage: stage.id(),
        actor: ActorRef::Player,
        skill: None,
        hand: None,
        pass: PassKind::Main,
        occurrence: NonZeroU32::MIN,
    };
    let mut ctx = StageCtx::new(&mut state, budget, &stage, &invocation);
    let value = resist
        .resist(&mut ctx, DamageType::Fire, CfgSel::Nil)
        .unwrap();
    let kinds = state.diagnostics().iter().map(|d| d.kind.clone()).collect();
    (value, kinds)
}

#[test]
fn enemy_resist_takes_the_partys_under_the_partys_flag() {
    assert_eq!(
        fire_resist("EnemyFireResistEqualToYours\nFireResist=40"),
        (40.0, vec![])
    );
    assert_eq!(fire_resist("FireResist=40"), (0.0, vec![]));
    assert_eq!(
        fire_resist("EnemyFireResistEqualToYours"),
        (0.0, vec![UNREADABLE])
    );
}
