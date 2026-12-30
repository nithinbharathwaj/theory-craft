//! Running stages for the player on a hand-built ModDb.

use std::num::NonZeroU32;

use tc_core::RequestBudget;
use tc_core::canon::{self, CanonKey, CanonValue};
use tc_core::model::Modifier;
use tc_engine::setup::new_state;
use tc_engine::{
    ActorRef, ArmourPiece, ArmourSlot, CalcError, DiagnosticKind, EnvSetup, InvocationId, OutStat,
    PassKind, Stage, StageCtx, State,
};

use super::DATA;

pub const PLAYER: ActorRef = ActorRef::Player;

/// A mod: `name`, `kind` and `value` as canon JSON, and `tags` as `"#1":{…},` entries.
pub fn modifier(name: &str, kind: &str, value: &str, tags: &str) -> Modifier {
    let json = format!(
        r#"{{{tags}"flags":0,"keywordFlags":0,"name":"{name}","type":"{kind}","value":{value}}}"#
    );
    Modifier::try_from(&canon::decode(json.as_bytes()).unwrap()).unwrap()
}

/// A mod with a number value and no tags.
pub fn number(name: &str, kind: &str, value: f64) -> Modifier {
    modifier(name, kind, &value.to_string(), "")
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

/// Runs `stages` in order for the player, whose mods are `mods`, within `budget`; the first
/// error ends the run.
pub fn run_in(
    stages: &[&dyn Stage],
    mods: Vec<Modifier>,
    budget: &mut RequestBudget,
) -> (State, Result<(), CalcError>) {
    run_armoured_in(stages, mods, &[], budget)
}

/// Runs `stages` as [`run_in`] does, the player wearing `armour`.
pub fn run_armoured_in(
    stages: &[&dyn Stage],
    mods: Vec<Modifier>,
    armour: &[(ArmourSlot, ArmourPiece)],
    budget: &mut RequestBudget,
) -> (State, Result<(), CalcError>) {
    let setup = &mut RequestBudget::default();
    let mut state = new_state(&DATA, EnvSetup::MAIN, setup).unwrap();
    let first = invocation(stages[0]);
    let mut ctx = StageCtx::new(&mut state, setup, stages[0], &first);
    for modifier in mods {
        ctx.add_mod(PLAYER, modifier).unwrap();
    }
    for &(slot, piece) in armour {
        ctx.equip_armour(PLAYER, slot, piece).unwrap();
    }
    for stage in stages {
        let invocation = invocation(*stage);
        let mut ctx = StageCtx::new(&mut state, budget, *stage, &invocation);
        if let Err(err) = stage.run(&mut ctx, &invocation) {
            return (state, Err(err));
        }
    }
    (state, Ok(()))
}

/// Runs `stages` as [`run_in`] does, with the default budget, and expects no error.
pub fn run(stages: &[&dyn Stage], mods: Vec<Modifier>) -> State {
    let (state, result) = run_in(stages, mods, &mut RequestBudget::default());
    result.unwrap();
    state
}

/// The player's values of `stats`.
pub fn stats<const N: usize>(state: &State, stats: [OutStat; N]) -> [Option<f64>; N] {
    stats.map(|stat| state.stats(PLAYER).unwrap().get(stat))
}

/// The mechanics of the `Unsupported` diagnostics, in order.
pub fn unsupported(state: &State) -> Vec<&'static str> {
    let kinds = state
        .diagnostics()
        .iter()
        .map(|diagnostic| &diagnostic.kind);
    kinds
        .map(|kind| match kind {
            DiagnosticKind::Unsupported { mechanic } => *mechanic,
            other => panic!("{other:?}"),
        })
        .collect()
}

pub fn mods(state: &State, actor: ActorRef, name: &str) -> Option<String> {
    let field = |value: &CanonValue, key: &str| match value {
        CanonValue::Object(fields) => fields.get(&CanonKey::Str(key.into())).cloned(),
        _ => None,
    };
    let snapshot = state.mods_snapshot(actor).unwrap();
    let CanonValue::Array(layers) = field(&snapshot, "layers").unwrap() else {
        panic!("{snapshot:?}");
    };
    let mods = field(&layers[0], "mods")?;
    field(&mods, name).map(|list| canon::encode(&list))
}
