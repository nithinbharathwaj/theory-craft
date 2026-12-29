//! Totems, traps, mines, warcries and exerts in production `calculate` against the goldens of the
//! totem, warcry and exert fixtures, both where PoB writes an output and where it does not, and
//! the warcry buff and totem count perform leaves against the traced offence entry (design note
//! 0034).

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use std::collections::{BTreeMap, BTreeSet};
use std::fs;

use tc_build::{Build, Limits};
use tc_core::RequestBudget;
use tc_core::canon::{CanonKey, CanonValue};
use tc_core::model::VarId;
use tc_engine::{ActorRef, PassEnv, calculate};

use common::DATA;
use common::traced::{fixture_xml, golden, player_entries, run_perform_xml};

const TOTEM: &str = "offence-totem-shockwave-warrior-l50";
const WARCRY: &str = "offence-warcry-infernal-warrior-l50";
const EXERT: &str = "offence-exert-earthquake-warrior-l50";

/// The outputs the totem, trap, mine, warcry and exert blocks write, and the DPS the exerts
/// change.
const OUTPUTS: [&str; 54] = [
    "ActiveTotemLimit",
    "TotemsSummoned",
    "TotemPlacementSpeed",
    "TotemPlacementTime",
    "TotemLifeMod",
    "TotemLife",
    "TotemEnergyShield",
    "TotemBlockChance",
    "TotemArmour",
    "WarcryCastTime",
    "WarcryEffectMod",
    "TrapThrowingSpeed",
    "TrapThrowCount",
    "TrapThrowingTime",
    "TrapCooldown",
    "TrapTriggerRadius",
    "TrapTriggerRadiusMetre",
    "MineLayingSpeed",
    "MineThrowCount",
    "MineLayingTime",
    "MineDetonationRadius",
    "MineDetonationRadiusMetre",
    "MineAuraRadius",
    "MineAuraRadiusMetre",
    "ManaPerSecondCost",
    "LifePerSecondCost",
    "SpiritPerSecondCost",
    "AncestralCryDuration",
    "AncestralCryCooldown",
    "AncestralCryCastTime",
    "AncestralExertsCount",
    "AncestralUpTimeRatio",
    "InfernalCryDuration",
    "InfernalCryCooldown",
    "InfernalCryCastTime",
    "InfernalEmpoweredCount",
    "InfernalCryUptimeRatio",
    "SeismicCryDuration",
    "SeismicCryCooldown",
    "SeismicCryCastTime",
    "SeismicExertsCount",
    "SeismicUpTimeRatio",
    "GlobalWarcryUptimeRatio",
    "ExertedAttackUptimeRatio",
    "ExertedAttackAvgDmg",
    "ExertedAttackHitEffect",
    "ExertedAttackMaxHitEffect",
    "AncestralCryCalculated",
    "InfernalCryCalculated",
    "SeismicCryCalculated",
    "CreateWarcryOffensiveCalcSection",
    "ExertedAttackUptimeRatioCalculated",
    "TotalDPS",
    "AverageHit",
];

/// Every leaf of `value` under `prefix`, keyed as the golden keys it.
fn leaves(prefix: &str, value: &CanonValue, out: &mut BTreeMap<String, CanonValue>) {
    match value {
        CanonValue::Object(fields) => {
            for (key, field) in fields {
                if let CanonKey::Str(key) = key {
                    leaves(&format!("{prefix}/{key}"), field, out);
                }
            }
        }
        leaf => {
            out.insert(prefix.to_owned(), leaf.clone());
        }
    }
}

fn selected(key: &str) -> bool {
    OUTPUTS.contains(&key.rsplit('/').next().unwrap())
}

/// The selected outputs of fixture `id` that differ from PoB's, a key one side lacks included,
/// and the selected outputs PoB writes a number other than 0 for.
fn compare(id: &str) -> (Vec<String>, Vec<String>) {
    let xml = fixture_xml(id);
    let budget = &mut RequestBudget::default();
    let build = Build::from_xml(xml.as_bytes(), &Limits::default(), budget).unwrap();
    let calculation = calculate(&build, &DATA, DATA.oracle(), budget).unwrap();
    let mut got = BTreeMap::new();
    leaves("", calculation.output(), &mut got);
    let bytes = fs::read(golden().join(id).join("golden.json")).unwrap();
    let golden: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    let want = golden["actors"]["player"]["output"].as_object().unwrap();
    let keys: BTreeSet<&str> = want
        .keys()
        .chain(got.keys())
        .map(String::as_str)
        .filter(|key| selected(key))
        .collect();
    let diffs = keys
        .iter()
        .filter(|key| {
            let (got, want) = (got.get(**key), want.get(**key));
            !matches!((got, want), (Some(CanonValue::Number(got)), Some(want))
                if want.as_f64() == Some(*got))
                && !matches!((got, want), (Some(CanonValue::Bool(got)), Some(want))
                    if want.as_bool() == Some(*got))
        })
        .map(|key| format!("{key}: want {:?}, got {:?}", want.get(*key), got.get(*key)))
        .collect();
    let positive = keys
        .into_iter()
        .filter(|key| want[*key].as_f64().is_some_and(|value| value != 0.0))
        .map(str::to_owned)
        .collect();
    (diffs, positive)
}

#[test]
fn totem_outputs_match_the_golden_of_the_totem_fixture() {
    let (diffs, positive) = compare(TOTEM);
    assert!(diffs.is_empty(), "{diffs:#?}");
    let want = [
        "/ActiveTotemLimit",
        "/ManaPerSecondCost",
        "/TotemLife",
        "/TotemLifeMod",
        "/TotemPlacementSpeed",
        "/TotemPlacementTime",
        "/TotemsSummoned",
    ];
    assert_eq!(positive, want);
}

#[test]
fn exert_outputs_match_the_golden_of_the_exert_fixture() {
    let (diffs, positive) = compare(EXERT);
    assert!(diffs.is_empty(), "{diffs:#?}");
    let want = [
        "/ExertedAttackAvgDmg",
        "/ExertedAttackHitEffect",
        "/ExertedAttackMaxHitEffect",
        "/ExertedAttackUptimeRatio",
        "/GlobalWarcryUptimeRatio",
        "/InfernalCryCastTime",
        "/InfernalCryCooldown",
        "/InfernalCryDuration",
        "/InfernalCryUptimeRatio",
        "/InfernalEmpoweredCount",
        "/MainHand/AverageHit",
        "/MainHand/TotalDPS",
        "/ManaPerSecondCost",
        "/SeismicCryCastTime",
        "/SeismicCryCooldown",
        "/TotalDPS",
    ];
    assert_eq!(positive, want);
}

#[test]
fn warcry_outputs_match_the_golden_of_the_warcry_fixture() {
    let (diffs, positive) = compare(WARCRY);
    assert!(diffs.is_empty(), "{diffs:#?}");
    let want = ["/ManaPerSecondCost", "/WarcryCastTime", "/WarcryEffectMod"];
    assert_eq!(positive, want);
}

/// The mods named `name` in the player's ModDb in `state`, in canon.
fn player_mods(state: &tc_engine::State, name: &str) -> Vec<CanonValue> {
    let CanonValue::Object(snapshot) = state.mods_snapshot(ActorRef::Player).unwrap() else {
        panic!("a mods snapshot is a table");
    };
    let CanonValue::Array(layers) = &snapshot[&CanonKey::Str("layers".into())] else {
        panic!("layers is a list");
    };
    let CanonValue::Object(layer) = &layers[0] else {
        panic!("a layer is a table");
    };
    let CanonValue::Object(mods) = &layer[&CanonKey::Str("mods".into())] else {
        return Vec::new();
    };
    match mods.get(&CanonKey::Str(name.into())) {
        Some(CanonValue::Array(list)) => list.clone(),
        _ => Vec::new(),
    }
}

#[test]
fn perform_leaves_the_traced_warcry_buff_and_totem_count() {
    let conditions = [(WARCRY, ActorRef::Player, "AffectedByInfernal")];
    let multipliers = [(TOTEM, ActorRef::Enemy, "TotemsSummoned")];
    let mods = [
        (WARCRY, "NumInfernalEmpowers"),
        (WARCRY, "Multiplier:EmpoweringWarcryCount"),
        (WARCRY, "InfernalExtraFireDamageMultiplier"),
        (WARCRY, "InfernalExtraFireDamage"),
        (EXERT, "InfernalExtraFireDamage"),
        (EXERT, "InfernalActive"),
        (EXERT, "NumInfernalEmpowers"),
        (EXERT, "NumSeismicEmpowers"),
    ];
    let layer = |id: &str, actor: ActorRef| {
        let entry = player_entries(id).into_iter().next().unwrap();
        let pob = entry.actors.into_iter().find(|held| held.actor == actor);
        pob.unwrap().layers.swap_remove(0)
    };
    let mut seen = Vec::new();
    for (id, actor, name) in conditions {
        let var = VarId::from_pob(name);
        let want = layer(id, actor)
            .conditions
            .iter()
            .any(|(held, set)| *held == var && *set);
        let envs = run_perform_xml(&fixture_xml(id));
        let got = envs.get(PassEnv::Main).condition(actor, &var).unwrap();
        assert_eq!(got, want, "{id} {name}");
        seen.push(want);
    }
    for (id, actor, name) in multipliers {
        let var = VarId::from_pob(name);
        let pob = layer(id, actor);
        let want = pob.multipliers.iter().find(|(held, _)| *held == var);
        let want = want.map_or(0.0, |(_, value)| *value);
        let envs = run_perform_xml(&fixture_xml(id));
        let got = envs.get(PassEnv::Main).multiplier(actor, &var).unwrap();
        assert_eq!(got, want, "{id} {name}");
        seen.push(want > 0.0);
    }
    for (id, name) in mods {
        let pob = layer(id, ActorRef::Player);
        let want: Vec<CanonValue> = pob
            .mods
            .iter()
            .filter(|held| held.name.to_pob() == name)
            .map(CanonValue::from)
            .collect();
        let envs = run_perform_xml(&fixture_xml(id));
        assert_eq!(
            player_mods(envs.get(PassEnv::Main), name),
            want,
            "{id} {name}"
        );
        seen.push(!want.is_empty());
    }
    assert_eq!(
        seen,
        [true, true, true, true, false, true, true, true, true, false]
    );
}
