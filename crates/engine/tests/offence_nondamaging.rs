//! The non-damaging ailment stages in production `calculate`: every output they write for the
//! player on the trace.v2 fixtures against its golden, both where PoB writes it and where it does
//! not, on each fixture whose inputs to the stages match PoB's.

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic)]

mod common;

use std::collections::{BTreeMap, BTreeSet};
use std::fs;

use tc_build::{Build, Limits};
use tc_core::RequestBudget;
use tc_core::canon::{CanonKey, CanonValue};
use tc_engine::calculate;

use common::DATA;
use common::traced::{fixture_xml, golden, traced_fixtures};

const TYPES: [&str; 5] = ["Physical", "Lightning", "Cold", "Fire", "Chaos"];

/// Fixtures whose inputs match PoB's but whose stage outputs differ for a mechanic offence does
/// not model yet.
const UPSTREAM: [(&str, &str); 1] = [(
    "port-skills-inverted-resist-penetration-sorceress-l50",
    "enemyIsBoss None, an unmodelled config option: the enemy keeps the default boss's poise",
)];

/// The fixtures whose inputs to the stages match PoB's, so every stage output must too.
const COMPARED: [&str; 54] = [
    "offence-bleed-base-duration-warrior-l50",
    "offence-bleed-crit-magnitude-warrior-l50",
    "offence-boneshatter-club-warrior-l50",
    "offence-chill-warrior-l50",
    "offence-conversion-skill-global-ranger-l50",
    "offence-exert-earthquake-warrior-l50",
    "offence-knockback-pin-warrior-l50",
    "offence-leech-alternating-warrior-l50",
    "offence-leech-crit-bow-ranger-l50",
    "offence-leech-double-warrior-l50",
    "offence-leech-spell-sorceress-l50",
    "offence-poison-chaos-doubled-warrior-l50",
    "offence-poison-single-chaos-warrior-l50",
    "offence-poison-stack-warrior-l50",
    "offence-totem-shockwave-warrior-l50",
    "offence-warcry-infernal-warrior-l50",
    "pass-dual-wield-maces-warrior-l50",
    "pass-fulldps-two-skills-sorceress-l50",
    "pass-minion-enemy-witch-l50",
    "pass-minion-fulldps-witch-l50",
    "port-attacks-crit-damage-ranger-l50",
    "port-attacks-crit-damage-static-ranger-l50",
    "port-attacks-dual-wield-alternating-warrior-l50",
    "port-attacks-dual-wield-double-warrior-l50",
    "port-attacks-garukhan-bifurcated-monk-l50",
    "port-attacks-garukhan-normal-monk-l50",
    "port-attacks-heavy-bow-crit-chance-ranger-l50",
    "port-attacks-heavy-bow-crit-damage-ranger-l50",
    "port-attacks-inevitable-crit-bifurcated-ranger-l50",
    "port-attacks-inevitable-crit-ranger-l50",
    "port-attacks-inevitable-crit-zero-chance-ranger-l50",
    "port-attacks-integrated-efficiency-crit-chance-mercenary-l50",
    "port-attacks-integrated-efficiency-damage-mercenary-l50",
    "port-attacks-integrated-efficiency-speed-mercenary-l50",
    "port-attacks-life-added-chaos-warrior-l50",
    "port-attacks-local-crit-spell-base-monk-l50",
    "port-attacks-local-crit-spell-local-monk-l50",
    "port-attacks-spell-damage-to-attacks-witch-l50",
    "port-offence-conversion-fractional-sorceress-l50",
    "port-offence-conversion-rounding-sorceress-l50",
    "port-skills-barrage-ice-shot-ranger-l50",
    "port-skills-barrage-spiral-volley-ranger-l50",
    "port-skills-contagion-cost-efficiency-witch-l50",
    "port-skills-cost-efficiency-increased-cost-sorceress-l50",
    "port-skills-cost-efficiency-stacked-sorceress-l50",
    "port-skills-flame-breath-attack-speed-druid-l50",
    "port-skills-flicker-strike-power-charges-monk-l50",
    "port-skills-fractional-count-fulldps-sorceress-l50",
    "port-skills-full-life-cost-added-sorceress-l50",
    "port-skills-full-life-cost-reduced-sorceress-l50",
    "port-skills-life-instead-of-mana-added-sorceress-l50",
    "port-skills-partial-life-cost-added-sorceress-l50",
    "port-skills-partial-life-cost-reduced-sorceress-l50",
    "port-skills-thunderstorm-added-cooldown-sorceress-l50",
];

/// The outputs PoB writes a value other than 0 and 1 for on a compared fixture.
const POSITIVE: [&str; 38] = [
    "ChillChance",
    "ChillChanceOnCrit",
    "ChillChanceOnHit",
    "ChillDuration",
    "ChillEffectMod",
    "ElectrocuteBuildupAvg",
    "ElectrocutePhysicalMax",
    "ElectrocutePhysicalMin",
    "EnemyStunDuration",
    "EnemyStunThresholdMod",
    "FreezeBuildupAvg",
    "FreezeColdMax",
    "FreezeColdMin",
    "FreezeDurationMod",
    "HeavyStunBuildupAvg",
    "HeavyStunChaosMax",
    "HeavyStunChaosMin",
    "HeavyStunFireMax",
    "HeavyStunFireMin",
    "HeavyStunLightningMax",
    "HeavyStunLightningMin",
    "HeavyStunPhysicalMax",
    "HeavyStunPhysicalMin",
    "KnockbackChance",
    "KnockbackChanceOnCrit",
    "KnockbackChanceOnHit",
    "KnockbackDistance",
    "PinBuildupAvg",
    "PinPhysicalMax",
    "PinPhysicalMin",
    "ShockChance",
    "ShockChanceOnCrit",
    "ShockChanceOnHit",
    "ShockDuration",
    "ShockEffectMod",
    "ShockLightningMax",
    "ShockLightningMin",
    "chillMinimumThreshold",
];

/// The pass and actor outputs the stages write, without a hand prefix, besides the per-type
/// source stats.
const STATS: [&str; 35] = [
    "ImpaleChance",
    "ImpaleChanceOnCrit",
    "ScorchChance",
    "BrittleChance",
    "SappedChance",
    "ChaosPoisonChance",
    "KnockbackChanceOnHit",
    "KnockbackChanceOnCrit",
    "KnockbackChance",
    "KnockbackDistance",
    "chillMinimumThreshold",
    "ChillChanceOnHit",
    "ChillChanceOnCrit",
    "ChillChance",
    "ChillDuration",
    "ChillEffectMod",
    "ChillDurationMod",
    "ChillSourceEffect",
    "FreezeChanceOnHit",
    "FreezeChanceOnCrit",
    "FreezeChance",
    "FreezeDurationMod",
    "ShockChanceOnHit",
    "ShockChanceOnCrit",
    "ShockChance",
    "ShockDuration",
    "ShockEffectMod",
    "ImpaleStoredDamage",
    "ImpaleModifier",
    "EnemyStunThresholdMod",
    "EnemyStunDuration",
    "FreezeBuildupAvg",
    "ElectrocuteBuildupAvg",
    "HeavyStunBuildupAvg",
    "PinBuildupAvg",
];

/// The sources whose per-type `<Source><Type>Min` and `Max` the stages write.
const SOURCES: [&str; 5] = ["Shock", "Freeze", "Electrocute", "HeavyStun", "Pin"];

/// The per-type hit stats the stages read.
const TYPE_INPUTS: [&str; 7] = [
    "StoredHitMin",
    "StoredHitMax",
    "StoredCritMin",
    "StoredCritMax",
    "HitAverage",
    "CritAverage",
    "EffMult",
];

fn name(key: &str) -> &str {
    key.rsplit('/').next().unwrap()
}

/// Whether the output `key` (`/Name` or `/MainHand/Name`) is one the stages write.
fn is_stage_output(key: &str) -> bool {
    let name = name(key);
    STATS.contains(&name)
        || SOURCES
            .iter()
            .filter_map(|source| name.strip_prefix(source))
            .filter_map(|rest| {
                rest.strip_suffix("Min")
                    .or_else(|| rest.strip_suffix("Max"))
            })
            .any(|kind| TYPES.contains(&kind))
}

/// Whether the output `key` is one the stages read from earlier stages.
fn is_input(key: &str) -> bool {
    let name = name(key);
    ["CritChance", "EnemyAilmentThreshold"].contains(&name)
        || TYPES.iter().any(|kind| {
            name.strip_prefix(kind)
                .is_some_and(|rest| TYPE_INPUTS.contains(&rest))
        })
}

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

fn same(got: Option<&CanonValue>, want: Option<&serde_json::Value>) -> bool {
    match (got, want) {
        (None, None) => true,
        (Some(CanonValue::Number(got)), Some(serde_json::Value::Number(want))) => {
            want.as_f64() == Some(*got)
        }
        _ => false,
    }
}

/// The keys `select` picks from either side where ours and PoB's differ, a key one side lacks
/// included.
fn differences(
    got: &BTreeMap<String, CanonValue>,
    want: &serde_json::Map<String, serde_json::Value>,
    select: fn(&str) -> bool,
) -> Vec<String> {
    let keys: BTreeSet<&str> = want
        .keys()
        .chain(got.keys())
        .map(String::as_str)
        .filter(|key| select(key))
        .collect();
    keys.into_iter()
        .filter(|key| !same(got.get(*key), want.get(*key)))
        .map(|key| format!("{key}: want {:?}, got {:?}", want.get(key), got.get(key)))
        .collect()
}

/// Whether `value` is a number other than 0 and 1, the values a skipped branch or a default
/// leaves.
#[expect(
    clippy::float_cmp,
    reason = "0 and 1 are the exact values a skipped branch writes"
)]
fn positive(value: Option<&serde_json::Value>) -> bool {
    value
        .and_then(serde_json::Value::as_f64)
        .is_some_and(|value| value != 0.0 && value != 1.0)
}

#[test]
fn nondamaging_outputs_match_every_golden_whose_inputs_match() {
    let ids = traced_fixtures();
    assert_eq!(ids.len(), 63);
    let (mut compared, mut diverging, mut upstream) = (Vec::new(), 0, Vec::new());
    let mut positives: BTreeMap<String, usize> = BTreeMap::new();
    for id in &ids {
        let build = Build::from_xml(
            fixture_xml(id).as_bytes(),
            &Limits::default(),
            &mut RequestBudget::default(),
        )
        .unwrap();
        let calculation =
            calculate(&build, &DATA, DATA.oracle(), &mut RequestBudget::default()).unwrap();
        let mut got = BTreeMap::new();
        leaves("", calculation.output(), &mut got);
        let bytes = fs::read(golden().join(id).join("golden.json")).unwrap();
        let golden: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        let want = golden["actors"]["player"]["output"].as_object().unwrap();
        if !differences(&got, want, is_input).is_empty() {
            diverging += 1;
            continue;
        }
        let diffs = differences(&got, want, is_stage_output);
        if UPSTREAM.iter().any(|(held, _)| held == id) {
            assert!(!diffs.is_empty(), "{id} now matches; drop it from UPSTREAM");
            upstream.push(id.as_str());
            continue;
        }
        assert!(diffs.is_empty(), "{id}: {diffs:?}");
        compared.push(id.as_str());
        for key in want.keys().filter(|key| is_stage_output(key)) {
            if positive(want.get(key)) {
                *positives.entry(name(key).to_owned()).or_default() += 1;
            }
        }
    }
    assert_eq!(compared, COMPARED);
    assert_eq!(diverging, 8);
    assert_eq!(upstream, UPSTREAM.map(|(id, _)| id));
    let positive_keys: Vec<&str> = positives.keys().map(String::as_str).collect();
    assert_eq!(positive_keys, POSITIVE, "{positives:?}");
}
