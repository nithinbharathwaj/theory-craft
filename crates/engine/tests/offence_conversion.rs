//! `offence.conversion` against PoB: on every L4 fixture whose trace captures the skill state at
//! `offence.entry`, the table the stage builds from that state gives each pass's base damage
//! after conversion and gain, `<type>SummedMinBase` and `<type>SummedMaxBase` at the hit-damage
//! exit (`offence.leech`), bit for bit (docs/design/notes/0010-offence-framework.md §4, §6).

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use std::fs;
use std::num::NonZeroU32;
use std::path::Path;

use serde_json::Value;
use tc_core::calc::conversion::{ConversionMatrix, GainDestination, GainSums, GainTable};
use tc_core::calc::damage::{DamageType, DamageTypeMap};
use tc_core::model::{ModKind, ModName};
use tc_crosscheck::attribution::{InstanceKey, parse_trace_captures};
use tc_crosscheck::injected::checkpoint_with;
use tc_engine::offence::Conversion;
use tc_engine::testkit::{Injected, ctx_from_checkpoint};
use tc_engine::{ActorRef, CfgSel, InvocationId, OffenceCall, PassKind, SkillRef, Stage};
use tc_moddb::Precision;

use common::DATA;

/// The passes whose gain the entry state does not hold: Infernal Cry's fire gain comes from the
/// exert loop, which reads the warcry, a skill the entry state of the exerted attack lacks.
const EXERTED: [&str; 2] = [
    "offence-exert-earthquake-warrior-l50 offence.leech|player|EarthquakePlayer|MainHand|main|1 /MainHand/FireSummedMinBase: got 0.0, PoB 0.4305187745658294",
    "offence-exert-earthquake-warrior-l50 offence.leech|player|EarthquakePlayer|MainHand|main|1 /MainHand/FireSummedMaxBase: got 0.0, PoB 0.7175312909430489",
];

fn fixtures() -> Vec<(String, Vec<u8>)> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/crosscheck/golden/L4");
    let mut fixtures: Vec<_> = fs::read_dir(&root)
        .unwrap()
        .filter_map(|entry| {
            let dir = entry.unwrap().path();
            let bytes = fs::read(dir.join("trace.json")).ok()?;
            let id = dir.file_name().unwrap().to_str().unwrap().to_owned();
            Some((id, bytes))
        })
        .filter(|(_, bytes)| {
            let doc: Value = serde_json::from_slice(bytes).unwrap();
            doc["schema"] == "trace.v2"
        })
        .collect();
    fixtures.sort();
    fixtures
}

struct Call {
    entry: InstanceKey,
    exits: Vec<(InstanceKey, Value)>,
}

fn calls(bytes: &[u8]) -> Vec<Call> {
    let doc: Value = serde_json::from_slice(bytes).unwrap();
    let outputs = doc["captures"].as_array().unwrap();
    let keys = parse_trace_captures(bytes).unwrap();
    let mut calls: Vec<Call> = Vec::new();
    for (instance, capture) in keys.into_iter().zip(outputs) {
        let key = instance.key;
        match key.point.as_str() {
            "offence.entry" => calls.push(Call {
                entry: key,
                exits: Vec::new(),
            }),
            "offence.leech" => {
                let call = calls.last_mut().unwrap();
                assert_eq!(
                    (&key.actor, &key.skill, &key.pass),
                    (&call.entry.actor, &call.entry.skill, &call.entry.pass),
                    "{key}"
                );
                call.exits.push((key, capture["output"].clone()));
            }
            _ => {}
        }
    }
    calls
}

fn actor(key: &InstanceKey) -> ActorRef {
    match key.actor.as_str() {
        "player" => ActorRef::Player,
        "minion" => ActorRef::Minion,
        other => panic!("offence for {other}"),
    }
}

fn invocation(actor: ActorRef, skill: &SkillRef) -> InvocationId {
    InvocationId {
        stage: Conversion.id(),
        actor,
        skill: Some(skill.clone()),
        hand: None,
        pass: PassKind::Main,
        occurrence: NonZeroU32::MIN,
    }
}

fn names(names: impl IntoIterator<Item = String>) -> Vec<ModName> {
    names.into_iter().map(|n| ModName::from_pob(&n)).collect()
}

fn gain_table(injected: &mut Injected, actor: ActorRef, skill: &SkillRef) -> GainTable {
    let invocation = invocation(actor, skill);
    let mut ctx = injected.ctx(&Conversion, &invocation);
    let mut sums = GainSums::default();
    for from in DamageType::ALL {
        for to in DamageType::ALL {
            let mut global = vec![
                format!("DamageAs{to}"),
                format!("DamageGainAs{to}"),
                format!("{from}DamageAs{to}"),
                format!("{from}DamageGainAs{to}"),
            ];
            let mut own = vec![
                format!("SkillDamageGainAs{to}"),
                format!("Skill{from}DamageGainAs{to}"),
            ];
            if from.is_elemental() {
                global.push(format!("ElementalDamageAs{to}"));
                global.push(format!("ElementalDamageGainAs{to}"));
                own.push(format!("SkillElementalDamageGainAs{to}"));
            }
            if from != DamageType::Chaos {
                global.push(format!("NonChaosDamageAs{to}"));
                global.push(format!("NonChaosDamageGainAs{to}"));
                own.push(format!("SkillNonChaosDamageGainAs{to}"));
            }
            for (names, sum) in [
                (names(global), &mut sums.global[from][to]),
                (names(own), &mut sums.skill[from][to]),
            ] {
                *sum = ctx
                    .query_skill(skill, CfgSel::Skill(skill), |world, store, cfg, budget| {
                        world.sum(store, ModKind::Base, cfg, &names, budget)
                    })
                    .unwrap();
            }
        }
    }
    let only_cold = names(["DamageGainIsOnlyCold".to_owned()]);
    let destination = ctx
        .query_skill(skill, CfgSel::Skill(skill), |world, store, cfg, budget| {
            world.flag(store, cfg, &only_cold, budget)
        })
        .unwrap();
    let destination = if destination {
        GainDestination::OnlyCold
    } else {
        GainDestination::AsListed
    };
    GainTable::new(&sums, destination)
}

fn number(output: &Value, path: &str) -> f64 {
    output[path]
        .as_f64()
        .unwrap_or_else(|| panic!("{path}: {}", output[path]))
}

fn mismatches(
    matrix: &ConversionMatrix,
    gains: &GainTable,
    exit: &InstanceKey,
    output: &Value,
) -> Vec<String> {
    let table = exit
        .hand
        .as_ref()
        .map_or_else(String::new, |hand| format!("/{hand}"));
    let mut found = Vec::new();
    for bound in ["Min", "Max"] {
        let bases =
            DamageTypeMap::from_fn(|kind| number(output, &format!("{table}/{kind}{bound}Base")));
        for kind in DamageType::ALL {
            let path = format!("{table}/{kind}Summed{bound}Base");
            let want = number(output, &path);
            let got = matrix.summed(&bases, gains, kind);
            if got.to_bits() != want.to_bits() {
                found.push(format!("{exit} {path}: got {got:?}, PoB {want:?}"));
            }
        }
    }
    found
}

#[test]
fn the_entry_states_table_gives_each_pass_its_summed_base_damage() {
    let mut compared = Vec::new();
    let mut failures = Vec::new();
    for (id, bytes) in fixtures() {
        let mut exits = 0;
        for call in calls(&bytes) {
            let checkpoint = match checkpoint_with(&bytes, &call.entry, &DATA) {
                Ok(checkpoint) => checkpoint,
                Err(err) => {
                    failures.push(format!("{id} {}: {err}", call.entry));
                    continue;
                }
            };
            let mut injected =
                ctx_from_checkpoint(&checkpoint, Precision::new(2).unwrap()).unwrap();
            let skill = injected.skill().unwrap().clone();
            let actor = actor(&call.entry);
            let invocation = invocation(actor, &skill);
            Conversion
                .run(&mut injected.ctx(&Conversion, &invocation), &invocation)
                .unwrap();
            let state = injected.state();
            for diagnostic in state.diagnostics() {
                failures.push(format!("{id} {}: {diagnostic:?}", call.entry));
            }
            let call_state = state.offence_call(actor).unwrap();
            let matrix = *call_state.and_then(OffenceCall::conversion).unwrap();
            let gains = gain_table(&mut injected, actor, &skill);
            for (exit, output) in &call.exits {
                let found = mismatches(&matrix, &gains, exit, output);
                failures.extend(found.into_iter().map(|m| format!("{id} {m}")));
                exits += 1;
            }
        }
        if exits > 0 {
            compared.push((id, exits));
        }
    }
    assert_eq!(failures, EXERTED);
    let total: usize = compared.iter().map(|(_, exits)| exits).sum();
    assert_eq!((compared.len(), total), (63, 103), "{compared:#?}");
}
