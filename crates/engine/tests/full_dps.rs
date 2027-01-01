//! The Full DPS pass of a calculation: its rounds against PoB's on the pass-validation fixtures,
//! and the diagnostics it reports in the main env.

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use tc_build::{Build, Limits};
use tc_core::calc::full_dps::Harvest;
use tc_core::canon::{self, CanonValue, TypedPath};
use tc_core::model::Modifier;
use tc_core::{ModSource, ParseResult, RequestBudget};
use tc_crosscheck::attribution::{Instance, parse_instances, parse_trace_captures};
use tc_engine::{Calculation, DiagnosticKind, PassKind, calculate, instances_json};

use common::DATA;

type Output = BTreeMap<TypedPath, CanonValue>;

fn golden(id: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("../../tests/crosscheck/golden/L4/{id}"))
}

fn calculated(id: &str) -> Calculation {
    let budget = &mut RequestBudget::default();
    let xml = fs::read(golden(id).join("build.xml")).unwrap();
    let build = Build::from_xml(&xml, &Limits::default(), budget).unwrap();
    calculate(&build, &DATA, DATA.oracle(), budget).unwrap()
}

/// Each instance's output, by its key.
fn by_key(instances: Vec<Instance>) -> BTreeMap<String, Output> {
    (instances.into_iter())
        .map(|instance| {
            (
                instance.key.to_string(),
                instance.output.unwrap_or_default(),
            )
        })
        .collect()
}

/// The main and Full DPS rounds of `pass-fulldps-two-skills-sorceress-l50`: on every key where
/// our main pass's `AfterDefence` equals PoB's main `defence.exit`, each round's `AfterDefence`
/// equals PoB's `defence.exit` of that round, the second after a rebuild included.
#[test]
fn calculate_full_dps_rounds_after_a_rebuild_match_pob_defence_exit_on_every_main_matched_key() {
    let id = "pass-fulldps-two-skills-sorceress-l50";
    let calculation = calculated(id);
    let json = instances_json(calculation.captures()).unwrap();
    let ours = by_key(parse_instances(json.as_bytes()).unwrap());
    let trace = fs::read(golden(id).join("trace.json")).unwrap();
    let pob = by_key(parse_trace_captures(&trace).unwrap());
    let at = |outputs: &'static str, skill: &str, pass: &str| {
        let (outputs, point) = match outputs {
            "ours" => (&ours, "AfterDefence"),
            _ => (&pob, "defence.exit"),
        };
        &outputs[&format!("{point}|player|{skill}|-|{pass}|1")]
    };
    let (main, pob_main) = (
        at("ours", "ArcPlayer", "main"),
        at("pob", "ArcPlayer", "main"),
    );
    let keys: Vec<&TypedPath> = (pob_main.iter())
        .filter(|(path, value)| main.get(*path) == Some(*value))
        .map(|(path, _)| path)
        .collect();
    assert!(keys.len() > 100, "{} matched keys", keys.len());
    for skill in ["ArcPlayer", "SparkPlayer"] {
        let (round, pob_round) = (at("ours", skill, "fulldps"), at("pob", skill, "fulldps"));
        let differing: Vec<String> = (keys.iter())
            .filter(|path| round.get(**path) != pob_round.get(**path))
            .map(|path| {
                format!(
                    "{path}: ours {:?}, PoB {:?}",
                    round.get(*path),
                    pob_round[*path]
                )
            })
            .collect();
        assert!(differing.is_empty(), "{skill}: {differing:#?}");
    }
    assert_eq!(calculation.full_dps().len(), 2);
}

/// Each round of `pass-fulldps-two-skills-sorceress-l50` runs its skill's offence after the perform
/// stages: on every key both write, its `AfterOffence` equals PoB's `offence.exit` of that round,
/// the second, after a rebuild, included, and the round harvests PoB's `TotalDPS`.
#[test]
fn calculate_full_dps_rounds_after_a_rebuild_match_pob_offence_exit_and_total_dps() {
    let id = "pass-fulldps-two-skills-sorceress-l50";
    let calculation = calculated(id);
    let json = instances_json(calculation.captures()).unwrap();
    let ours = by_key(parse_instances(json.as_bytes()).unwrap());
    let trace = fs::read(golden(id).join("trace.json")).unwrap();
    let pob = by_key(parse_trace_captures(&trace).unwrap());
    let mut total_dps = Vec::new();
    for skill in ["ArcPlayer", "SparkPlayer"] {
        let key = |point: &str| format!("{point}|player|{skill}|-|fulldps|1");
        let (round, pob_round) = (&ours[&key("AfterOffence")], &pob[&key("offence.exit")]);
        let shared: Vec<&TypedPath> = (pob_round.keys())
            .filter(|path| round.contains_key(*path))
            .collect();
        assert!(shared.len() > 350, "{skill}: {} shared keys", shared.len());
        let differing: Vec<String> = (shared.iter())
            .filter(|path| round[**path] != pob_round[**path])
            .map(|path| {
                format!(
                    "{path}: ours {:?}, PoB {:?}",
                    round[*path], pob_round[*path]
                )
            })
            .collect();
        assert!(differing.is_empty(), "{skill}: {differing:#?}");
        let path = TypedPath::parse("/TotalDPS").unwrap();
        total_dps.push(pob_round[&path].clone());
    }
    let harvested: Vec<CanonValue> = (calculation.full_dps().iter())
        .map(|round| CanonValue::Number(round.player.harvest.total_dps.unwrap()))
        .collect();
    assert_eq!(harvested, total_dps);
}

/// The L4 fixtures with a Full DPS entry.
const FULL_DPS_FIXTURES: [&str; 7] = [
    "pass-dual-wield-maces-warrior-l50",
    "pass-fulldps-two-skills-sorceress-l50",
    "pass-minion-fulldps-witch-l50",
    "port-offence-armour-break-fulldps-witch-l50",
    "port-skills-fractional-count-fulldps-sorceress-l50",
    "proj-dual-wield-warrior-l50",
    "proj-two-skill-sorceress-l50",
];

/// Each harvest field of a Full DPS round that PoB's `offence.exit` holds with a value the merge
/// reads and our harvest of the round lacks: the fixture, the actor, the capture's skill, the
/// field, and the `Unsupported` mechanic the calculation reports for it.
const MISSING_HARVEST: [(&str, &str, &str, &str, &str); 2] = [
    (
        "pass-minion-fulldps-witch-l50",
        "minion",
        "MinionMeleeStep",
        "TotalDPS",
        "fulldps.minion",
    ),
    (
        "proj-two-skill-sorceress-l50",
        "player",
        "FireballPlayer",
        "IgniteDPS",
        "fulldps.ailments",
    ),
];

/// `harvestFields` of `Calcs.lua` and our harvest of each; `CorruptingBloodDPS` has no field.
fn harvest_fields(harvest: Option<&Harvest>) -> [(&'static str, Option<f64>); 11] {
    let field = |get: fn(&Harvest) -> Option<f64>| harvest.and_then(get);
    [
        ("TotalDPS", field(|h| h.total_dps)),
        ("BleedDPS", field(|h| h.bleed_dps)),
        ("CorruptingBloodDPS", None),
        ("IgniteDPS", field(|h| h.ignite_dps)),
        ("BurningGroundDPS", field(|h| h.burning_ground_dps)),
        ("PoisonDPS", field(|h| h.poison.map(|poison| poison.dps))),
        ("CausticGroundDPS", field(|h| h.caustic_ground_dps)),
        ("ImpaleDPS", field(|h| h.impale_dps)),
        ("DecayDPS", field(|h| h.decay_dps)),
        ("TotalDot", field(|h| h.total_dot)),
        ("CullMultiplier", field(|h| h.cull_multiplier)),
    ]
}

/// Every harvest field PoB's rounds hold with a value `mergeFullDPSPass` reads, above 1 for
/// `CullMultiplier` and above 0 for the others, is in our harvest of the round or in
/// `MISSING_HARVEST`, whose mechanic the calculation reports; `fulldps.ailments` is reported
/// exactly where a listed field names it.
#[test]
fn calculate_full_dps_rounds_harvest_every_field_pob_merges_but_the_listed_unsupported() {
    let mut missing = Vec::new();
    for id in FULL_DPS_FIXTURES {
        let calculation = calculated(id);
        let trace = fs::read(golden(id).join("trace.json")).unwrap();
        let rounds = (parse_trace_captures(&trace).unwrap().into_iter()).filter(|capture| {
            capture.key.point.to_string() == "offence.exit"
                && capture.key.pass.to_string() == "fulldps"
        });
        let (mut players, mut minions) = (
            calculation.full_dps().iter().map(|round| &round.player),
            (calculation.full_dps().iter()).filter_map(|round| round.minion.as_ref()),
        );
        for capture in rounds {
            let actor = capture.key.actor.to_string();
            let ours = match actor.as_str() {
                "player" => Some(players.next().unwrap()),
                _ => minions.next(),
            };
            let skill = capture.key.skill.as_ref().unwrap().as_str().to_owned();
            let pob = capture.output.unwrap_or_default();
            for (field, harvested) in harvest_fields(ours.map(|actor| &actor.harvest)) {
                let path = TypedPath::parse(&format!("/{field}")).unwrap();
                let floor = if field == "CullMultiplier" { 1.0 } else { 0.0 };
                let merged = matches!(pob.get(&path), Some(CanonValue::Number(n)) if *n > floor);
                if merged && harvested.is_none() {
                    missing.push((id, actor.clone(), skill.clone(), field));
                }
            }
        }
        assert_eq!(players.next(), None, "{id}");
        let unsupported: Vec<&str> = (calculation.diagnostics().iter())
            .filter_map(|diagnostic| match diagnostic.kind {
                DiagnosticKind::Unsupported { mechanic } => Some(mechanic),
                _ => None,
            })
            .collect();
        for (_, _, _, _, mechanic) in MISSING_HARVEST.iter().filter(|row| row.0 == id) {
            assert!(unsupported.contains(mechanic), "{id}: {mechanic}");
        }
        let listed = (MISSING_HARVEST.iter()).any(|row| row.0 == id && row.4 == "fulldps.ailments");
        assert_eq!(
            unsupported.contains(&"fulldps.ailments"),
            listed,
            "{id}: {unsupported:?}"
        );
    }
    let listed: Vec<(&str, String, String, &str)> = (MISSING_HARVEST.iter())
        .map(|&(id, actor, skill, field, _)| (id, actor.to_owned(), skill.to_owned(), field))
        .collect();
    assert_eq!(missing, listed);
}

/// The oracle, and for each line of `CUSTOM` its mod, which no line of the oracle gives.
struct Custom;

const CUSTOM: [(&str, &str); 6] = [
    (
        "crit bleed",
        r##"{"#1":{"type":"Condition","var":"CriticalStrike"},"flags":0,"keywordFlags":0,"name":"BleedChance","type":"BASE","value":25}"##,
    ),
    (
        "fire dot",
        r#"{"flags":0,"keywordFlags":0,"name":"SkillData","type":"LIST","value":{"key":"FireDot","value":50}}"#,
    ),
    (
        "burning ground",
        r#"{"flags":0,"keywordFlags":0,"name":"DropsBurningGround","type":"BASE","value":50}"#,
    ),
    (
        "no dot",
        r#"{"flags":0,"keywordFlags":0,"name":"DealNoDamageOverTime","type":"FLAG","value":true}"#,
    ),
    (
        "lightning ignites",
        r#"{"flags":0,"keywordFlags":0,"name":"LightningCanIgnite","type":"FLAG","value":true}"#,
    ),
    (
        "enemy bleeds",
        r#"{"flags":0,"keywordFlags":0,"name":"EnemyModifier","type":"LIST","value":{"mod":{"flags":0,"keywordFlags":0,"name":"SelfBleedChance","type":"BASE","value":25}}}"#,
    ),
];

impl ModSource for Custom {
    fn parse(
        &self,
        line: &str,
        budget: &mut RequestBudget,
    ) -> Result<Option<ParseResult>, tc_core::Error> {
        let Some((_, json)) = CUSTOM.iter().find(|(custom, _)| *custom == line) else {
            return DATA.oracle().parse(line, budget);
        };
        let modifier = Modifier::try_from(&canon::decode(json.as_bytes()).unwrap()).unwrap();
        Ok(Some(ParseResult {
            mods: Some(vec![modifier]),
            extra: None,
        }))
    }
}

/// The invocations of each Full DPS round that reports `fulldps.ailments` for fixture `id` with the custom
/// mod lines `lines`.
fn ailment_rounds(id: &str, lines: &[&str]) -> Vec<String> {
    let xml = fs::read_to_string(golden(id).join("build.xml")).unwrap();
    let block = r#"<CustomModifierBlock enabled="true" title="Default">"#;
    assert!(xml.contains(block));
    let xml = xml.replacen(block, &format!("{block}{}", lines.join("\n")), 1);
    let budget = &mut RequestBudget::default();
    let build = Build::from_xml(xml.as_bytes(), &Limits::default(), budget).unwrap();
    let calculation = calculate(&build, &DATA, &Custom, budget).unwrap();
    let ailments = DiagnosticKind::Unsupported {
        mechanic: "fulldps.ailments",
    };
    (calculation.diagnostics().iter())
        .filter(|diagnostic| diagnostic.kind == ailments)
        .map(|diagnostic| {
            assert_eq!(diagnostic.invocation.pass, PassKind::FullDps);
            assert_eq!(diagnostic.invocation.stage.name(), "fulldps.dot_sources");
            diagnostic.invocation.to_string()
        })
        .collect()
}

const WARRIOR: &str = "pass-dual-wield-maces-warrior-l50";
const SORCERESS: &str = "pass-fulldps-two-skills-sorceress-l50";

/// A Bleed chance on critical hits only gives Boneshatter's round a Bleed, as PoB reads the
/// chance on crit with the crit condition forced.
#[test]
fn calculate_full_dps_reports_ailments_for_a_bleed_chance_on_critical_hits_only() {
    assert_eq!(ailment_rounds(WARRIOR, &["crit bleed"]).len(), 1);
}

/// The enemy's own chance to be bled, `SelfBleedChance`, gives Boneshatter's round a Bleed.
#[test]
fn calculate_full_dps_reports_ailments_for_the_enemys_chance_to_be_bled() {
    assert_eq!(ailment_rounds(WARRIOR, &["enemy bleeds"]).len(), 1);
}

/// Lightning damage that can ignite gives the lightning skills' rounds an Ignite, though Ignite
/// scales from Fire only by default.
#[test]
fn calculate_full_dps_reports_ailments_for_lightning_damage_that_can_ignite() {
    assert_eq!(ailment_rounds(SORCERESS, &["lightning ignites"]).len(), 2);
}

/// A skill's own Fire DoT in its skill data, and a burning ground, report every round, unless
/// the player deals no damage over time.
#[test]
fn calculate_full_dps_reports_ailments_for_skill_dot_and_burning_ground_but_not_without_dot() {
    assert_eq!(ailment_rounds(SORCERESS, &[]).len(), 0);
    assert_eq!(ailment_rounds(SORCERESS, &["fire dot"]).len(), 2);
    assert_eq!(ailment_rounds(SORCERESS, &["burning ground"]).len(), 2);
    assert_eq!(
        ailment_rounds(SORCERESS, &["fire dot", "burning ground", "no dot"]).len(),
        0
    );
}

/// The Full DPS pass reports its own mechanics in the main env, and none whose kind the main
/// pass already reported, though its setup and rebuild run the same setup stages.
#[test]
fn calculate_full_dps_reports_only_diagnostics_the_main_pass_did_not() {
    let calculation = calculated("pass-minion-fulldps-witch-l50");
    let diagnostics = calculation.diagnostics();
    let full_dps: Vec<String> = (diagnostics.iter())
        .filter(|diagnostic| diagnostic.invocation.pass == PassKind::FullDps)
        .map(|diagnostic| format!("{} {:?}", diagnostic.invocation, diagnostic.kind))
        .collect();
    assert_eq!(
        full_dps,
        [
            "fulldps.unmodelled|player|RaiseZombiePlayer|-|fulldps|1 \
             Unsupported { mechanic: \"fulldps.minion\" }",
            "offence.skill_data|player|RaiseZombiePlayer|-|fulldps|1 \
             Unsupported { mechanic: \"offence.minion_data\" }"
        ]
    );
    for (at, diagnostic) in diagnostics.iter().enumerate() {
        let earlier = diagnostics[..at].iter();
        let repeated = earlier.filter(|earlier| earlier.kind == diagnostic.kind);
        let main = repeated.filter(|earlier| earlier.invocation.pass == PassKind::Main);
        assert!(
            main.count() == 0 || diagnostic.invocation.pass == PassKind::Main,
            "{diagnostic:?}"
        );
    }
}

/// The Absolution fix of `calcs.calcFullDPS`, which counts its minion's skill once, is for no
/// skill of the data: no skill is named Absolution.
#[test]
fn data_has_no_skill_named_absolution() {
    let named: Vec<String> = (DATA.skill_ids())
        .filter_map(|id| DATA.skill(id).unwrap())
        .filter(|skill| &*skill.name == "Absolution")
        .map(|skill| skill.id.to_string())
        .collect();
    assert_eq!(named, Vec::<String>::new());
}

/// Each fixture's rounds, in order, name and count the skills of PoB's `SkillDPS` entries: the
/// rounds follow the active skill list, a skill takes its gem's count, and a minion's entry is
/// named as its skill.
#[test]
fn calculate_full_dps_rounds_name_and_count_the_golden_skill_dps_entries_in_order() {
    for id in [
        "pass-fulldps-two-skills-sorceress-l50",
        "pass-minion-fulldps-witch-l50",
        "port-skills-fractional-count-fulldps-sorceress-l50",
        "port-offence-armour-break-fulldps-witch-l50",
    ] {
        let rounds = calculated(id);
        let ours: Vec<(&str, f64)> = (rounds.full_dps().iter())
            .map(|round| (round.player.name.as_str(), round.player.count))
            .collect();
        let golden: serde_json::Value =
            serde_json::from_slice(&fs::read(golden(id).join("golden.json")).unwrap()).unwrap();
        let output = &golden["actors"]["player"]["output"];
        let entries: Vec<(&str, f64)> = (1..)
            .map_while(|n| {
                let name = output[format!("/SkillDPS/#{n}/name")].as_str()?;
                Some((
                    name,
                    output[format!("/SkillDPS/#{n}/count")].as_f64().unwrap(),
                ))
            })
            .collect();
        assert_eq!(ours, entries, "{id}");
    }
}

/// A build of 9,000 custom lines the mod source cannot parse: both envs report each line, and
/// the Full DPS pass drops every repeat within the default budget.
#[test]
fn calculate_full_dps_drops_thousands_of_repeated_line_diagnostics_within_the_default_budget() {
    let lines: String = (0..9000).map(|n| format!("no such mod {n}\n")).collect();
    let xml = format!(
        concat!(
            r#"<PathOfBuilding2><Build level="1" targetVersion="0_1"/><Tree activeSpec="1">"#,
            r#"<Spec treeVersion="1_0" {} nodes=""/></Tree>"#,
            r#"<Config activeConfigSet="1"><ConfigSet id="1">"#,
            r#"<CustomModifierBlock enabled="true" title="T">{}</CustomModifierBlock>"#,
            r#"</ConfigSet></Config></PathOfBuilding2>"#,
        ),
        common::WITCH,
        lines
    );
    let budget = &mut RequestBudget::default();
    let build = Build::from_xml(xml.as_bytes(), &Limits::default(), budget).unwrap();
    let calculation = calculate(&build, &DATA, DATA.oracle(), budget).unwrap();
    let diagnostics = calculation.diagnostics();
    assert_eq!(diagnostics.len(), 9000);
    let in_main = |diagnostic: &tc_engine::Diagnostic| diagnostic.invocation.pass == PassKind::Main;
    assert!(diagnostics.iter().all(in_main));
}

/// Arc with Living Lightning I, then Spark, all in Full DPS: the support's bolts are planned
/// after Arc and report `fulldps.living_lightning`; their rounds do not run and no rebuild follows
/// them, while Arc's round runs and is rebuilt after, as later skills follow it.
#[test]
fn calculate_full_dps_skips_living_lightning_bolt_rounds_and_their_rebuilds() {
    let rest = concat!(
        r#"<Skills><SkillSet id="1">"#,
        r#"<Skill enabled="true" includeInFullDPS="true"><Gem skillId="ArcPlayer" level="1"/>"#,
        r#"<Gem skillId="SupportLivingLightningPlayer" level="1"/></Skill>"#,
        r#"<Skill enabled="true" includeInFullDPS="true"><Gem skillId="SparkPlayer" level="1"/>"#,
        r#"</Skill></SkillSet></Skills>"#,
    );
    let spec = format!(r#"{} nodes="""#, common::WITCH);
    let build = common::Xml {
        spec: &spec,
        rest,
        ..common::Xml::default()
    }
    .build();
    let budget = &mut RequestBudget::default();
    let calculation = calculate(&build, &DATA, DATA.oracle(), budget).unwrap();
    let rounds: Vec<&str> = (calculation.full_dps().iter())
        .map(|round| round.player.name.as_str())
        .collect();
    assert_eq!(rounds, ["Arc", "Spark"]);
    let bolts: Vec<String> = (calculation.diagnostics().iter())
        .filter(|diagnostic| {
            diagnostic.kind
                == (DiagnosticKind::Unsupported {
                    mechanic: "fulldps.living_lightning",
                })
        })
        .map(|diagnostic| diagnostic.invocation.to_string())
        .collect();
    assert!(!bolts.is_empty());
    assert!(
        bolts.iter().all(|id| !id.contains("|ArcPlayer|")),
        "{bolts:?}"
    );
    let steps: Vec<String> = (calculation.captures().iter())
        .map(|capture| capture.instance.to_string())
        .filter(|id| id.contains("|player|") && id.contains("|fulldps|"))
        .collect();
    assert_eq!(
        steps,
        [
            "SetupModDb|player|-|-|fulldps|1",
            "AfterDefence|player|ArcPlayer|-|fulldps|1",
            "AfterOffence|player|ArcPlayer|-|fulldps|1",
            "RebuiltModDb|player|-|-|fulldps|1",
            "AfterDefence|player|SparkPlayer|-|fulldps|1",
            "AfterOffence|player|SparkPlayer|-|fulldps|1",
        ],
        "{bolts:?}"
    );
}
