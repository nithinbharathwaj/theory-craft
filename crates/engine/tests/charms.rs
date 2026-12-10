//! The empty charm slots the attribute stage counts first, and a pool that reads them
//! (design note 0004 §6).

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use std::num::NonZeroU32;

use tc_core::RequestBudget;
use tc_core::canon;
use tc_core::model::{Modifier, VarId};
use tc_engine::perform::{Attributes, Pools};
use tc_engine::setup::new_state;
use tc_engine::{ActorRef, InvocationId, OutStat, PassKind, Stage, StageCtx, State};
use tc_moddb::Precision;

use common::DATA;

const PLAYER: ActorRef = ActorRef::Player;

/// A mod: `name`, `kind` and `value` as canon JSON, and `tags` as `"#1":{…},` entries.
fn modifier(name: &str, kind: &str, value: &str, tags: &str) -> Modifier {
    let json = format!(
        r#"{{{tags}"flags":0,"keywordFlags":0,"name":"{name}","type":"{kind}","value":{value}}}"#
    );
    Modifier::try_from(&canon::decode(json.as_bytes()).unwrap()).unwrap()
}

fn invocation(stage: &dyn Stage) -> InvocationId {
    InvocationId {
        stage: stage.id(),
        actor: PLAYER,
        skill: None,
        hand: None,
        pass: PassKind::Main,
        occurrence: NonZeroU32::MIN,
    }
}

/// Runs the attribute stage, then the pool stage, for the player with `mods` and the true
/// `conditions`.
fn run(mods: Vec<Modifier>, conditions: &[&str]) -> State {
    let budget = &mut RequestBudget::default();
    let mut state = new_state(Precision::new(2).unwrap(), budget).unwrap();
    let attributes = Attributes::new(&DATA);
    let pools = Pools::new(&DATA);
    let stages: [&dyn Stage; 2] = [&attributes, &pools];
    let first = invocation(&attributes);
    let mut ctx = StageCtx::new(&mut state, budget, &attributes, &first);
    for modifier in mods {
        ctx.add_mod(PLAYER, modifier).unwrap();
    }
    for var in conditions {
        ctx.set_condition(PLAYER, VarId::from_pob(var), true)
            .unwrap();
    }
    for stage in stages {
        let invocation = invocation(stage);
        let mut ctx = StageCtx::new(&mut state, budget, stage, &invocation);
        stage.run(&mut ctx, &invocation).unwrap();
    }
    state
}

fn stat(state: &State, stat: OutStat) -> Option<f64> {
    state.stats(PLAYER).unwrap().get(stat)
}

#[test]
fn empty_charms_in_combat_is_the_charm_limit_at_most_three() {
    let limit = |value: &str| modifier("CharmLimit", "BASE", value, "");
    let cases = [
        ("no charm slot", vec![], Some(0.0)),
        ("one slot from the tree", vec![limit("1")], Some(1.0)),
        (
            "more than three slots",
            vec![limit("2"), limit("3")],
            Some(3.0),
        ),
        (
            "an override replaces the sum",
            vec![limit("3"), modifier("CharmLimit", "OVERRIDE", "2", "")],
            Some(2.0),
        ),
    ];
    for (name, mods, empty) in cases {
        let state = run(mods, &["Combat"]);
        assert_eq!(stat(&state, OutStat::EmptyCharms), empty, "{name}");
    }
}

#[test]
fn empty_charms_out_of_combat_is_not_written() {
    let state = run(vec![modifier("CharmLimit", "BASE", "1", "")], &[]);
    assert_eq!(stat(&state, OutStat::EmptyCharms), None);
}

#[test]
fn spirit_per_empty_charm_slot_counts_the_slots_the_tree_grants() {
    let state = run(
        vec![
            modifier("Spirit", "BASE", "100", ""),
            modifier("CharmLimit", "BASE", "1", ""),
            modifier(
                "Spirit",
                "BASE",
                "40",
                r##""#1":{"type":"PerStat","stat":"EmptyCharms"},"##,
            ),
        ],
        &["Combat"],
    );
    assert_eq!(stat(&state, OutStat::Spirit), Some(140.0));
    assert!(state.diagnostics().is_empty(), "{:?}", state.diagnostics());
}
