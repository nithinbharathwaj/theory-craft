//! `Pipeline`: the schedule production `calculate` builds after setup, for the main skill setup
//! chose, and what a disabled main skill writes.

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic)]

mod common;

use tc_build::{Build, Limits};
use tc_core::RequestBudget;
use tc_core::budget::{BudgetLimits, Counter};
use tc_core::canon::{CanonKey, CanonValue};
use tc_data::FileName;
use tc_engine::setup::{SetupKey, Setups, resolve};
use tc_engine::{CalcEnv, CalcError, DiagnosticKind, Pipeline, Step, calculate, calculate_with};

use common::traced::{fixture_xml, golden};
use common::{DATA, WITCH, Xml, data_with};

/// Each step after setup's last checkpoint, as its invocation id or checkpoint instance.
fn steps_after_setup(build: &Build) -> Vec<String> {
    let budget = &mut RequestBudget::default();
    let resolved = resolve(build, &DATA, DATA.oracle(), budget).unwrap();
    let setups = Setups::new(resolved, budget).unwrap();
    let env = CalcEnv::new(build, &DATA, setups.get(SetupKey::Main).unwrap());
    let pipeline = Pipeline::new(build, &DATA, &setups, &env, DATA.oracle()).unwrap();
    let run = pipeline.run(budget).unwrap();
    let steps = run.schedule.steps();
    let setup_end = steps
        .iter()
        .position(|step| {
            matches!(step, Step::Checkpoint { instance } if instance.checkpoint.name() == "SetupModDb")
        })
        .unwrap();
    steps[setup_end + 1..]
        .iter()
        .take_while(|step| !matches!(step, Step::PassEnd))
        .filter_map(|step| match step {
            Step::Run { id, .. } => Some(id.to_string()),
            Step::Checkpoint { instance } if instance.checkpoint.name() != "SetupModDb" => {
                Some(instance.to_string())
            }
            _ => None,
        })
        .collect()
}

fn fixture(id: &str) -> Build {
    let xml = fixture_xml(id);
    Build::from_xml(
        xml.as_bytes(),
        &Limits::default(),
        &mut RequestBudget::default(),
    )
    .unwrap()
}

/// The ids of `stages` for `skill` with `hand` (`-` for none), each the first occurrence.
fn ids(stages: &[&str], skill: &str, hand: &str) -> Vec<String> {
    stages
        .iter()
        .map(|stage| format!("{stage}|player|{skill}|{hand}|main|1"))
        .collect()
}

/// The perform steps for `skill`, then offence's four skill-level stages.
fn perform_and_skill_level(skill: &str) -> Vec<String> {
    let perform = [
        "perform.start",
        "perform.keystones",
        "perform.attributes",
        "perform.keystones_after_buffs",
        "perform.charges",
        "perform.misc_buffs",
        "defence.armour_items",
        "defence.pools",
        "defence.resists",
        "defence.block",
        "defence.base_defences",
        "defence.hit_avoidance",
        "defence.mitigation",
        "defence.speed",
        "AfterDefence",
        "defence.damage_taken",
        "defence.taken_from_hit",
        "defence.stun",
        "defence.ehp_pools",
        "defence.hits_to_die",
        "defence.maximum_hit",
        "AfterDefenceEstimations",
    ];
    let skill_level = [
        "offence.skill_data",
        "offence.costs",
        "offence.conversion",
        "offence.pass_list",
    ];
    [ids(&perform, skill, "-"), ids(&skill_level, skill, "-")].concat()
}

const AFTER_LOOP_B: [&str; 3] = [
    "offence.combine_dps",
    "offence.per_second_costs",
    "AfterOffence",
];

const LOOP_B: [&str; 5] = [
    "offence.hand_buffs",
    "offence.crit",
    "offence.damage_effects",
    "offence.hit_damage",
    "offence.average_dps",
];

#[test]
fn run_of_a_spell_pushes_one_skill_pass_after_the_perform_steps() {
    let skill = "FireballPlayer";
    let want = [
        perform_and_skill_level(skill),
        ids(
            &["offence.hit_chance_speed", "offence.combine_speed"],
            skill,
            "-",
        ),
        ids(&LOOP_B, skill, "-"),
        ids(&AFTER_LOOP_B, skill, "-"),
    ]
    .concat();
    let build = fixture("port-offence-conversion-fractional-sorceress-l50");
    assert_eq!(steps_after_setup(&build), want);
}

#[test]
fn run_of_a_bow_attack_pushes_a_main_hand_pass_only() {
    let skill = "IceShotPlayer";
    let want = [
        perform_and_skill_level(skill),
        ids(&["offence.hit_chance_speed"], skill, "MainHand"),
        ids(&["offence.combine_speed"], skill, "-"),
        ids(&LOOP_B, skill, "MainHand"),
        ids(&AFTER_LOOP_B, skill, "-"),
    ]
    .concat();
    let build = fixture("port-skills-barrage-ice-shot-ranger-l50");
    assert_eq!(steps_after_setup(&build), want);
}

#[test]
fn run_of_a_dual_wield_attack_pushes_each_loop_main_hand_then_off_hand() {
    let skill = "BoneshatterPlayer";
    let want = [
        perform_and_skill_level(skill),
        ids(&["offence.hit_chance_speed"], skill, "MainHand"),
        ids(&["offence.hit_chance_speed"], skill, "OffHand"),
        ids(&["offence.combine_speed"], skill, "-"),
        ids(&LOOP_B, skill, "MainHand"),
        ids(&LOOP_B, skill, "OffHand"),
        ids(&AFTER_LOOP_B, skill, "-"),
    ]
    .concat();
    let build = fixture("pass-dual-wield-maces-warrior-l50");
    assert_eq!(steps_after_setup(&build), want);
}

/// A Witch whose one group, the main one, holds Boneshatter, an attack no empty hand can use.
fn disabled_boneshatter() -> Build {
    witch_with("BoneshatterPlayer")
}

/// A level-1 Witch whose one group, the main one, holds `skill`.
fn witch_with(skill: &str) -> Build {
    let skills = format!(
        r#"<Skills><SkillSet id="1"><Skill><Gem skillId="{skill}" level="1" quality="0"/></Skill></SkillSet></Skills>"#
    );
    let spec = format!(r#"{WITCH} nodes="""#);
    let mut build = Xml {
        spec: &spec,
        rest: &skills,
        ..Xml::default()
    }
    .build();
    build.main_socket_group = 1.0;
    build
}

#[test]
fn run_of_a_disabled_skill_pushes_only_skill_data_and_after_offence() {
    let skill = "BoneshatterPlayer";
    let want = [
        perform_and_skill_level(skill)[..22].to_vec(),
        ids(&["offence.skill_data", "AfterOffence"], skill, "-"),
    ]
    .concat();
    assert_eq!(steps_after_setup(&disabled_boneshatter()), want);
}

#[test]
fn calculate_of_a_disabled_skill_writes_zero_combined_dps_and_no_hand_or_dps() {
    let budget = &mut RequestBudget::default();
    let calculation = calculate(&disabled_boneshatter(), &DATA, DATA.oracle(), budget).unwrap();
    let CanonValue::Object(output) = calculation.output() else {
        panic!("{:?}", calculation.output());
    };
    let key = |name: &str| CanonKey::Str(name.into());
    assert_eq!(
        output.get(&key("CombinedDPS")),
        Some(&CanonValue::Number(0.0))
    );
    for absent in ["MainHand", "OffHand", "TotalDPS"] {
        assert!(!output.contains_key(&key(absent)), "{absent}");
    }
    let mechanics: Vec<_> = (calculation.diagnostics().iter())
        .map(|diagnostic| &diagnostic.kind)
        .collect();
    let reservation = DiagnosticKind::Unsupported {
        mechanic: "defence.skill_reservation",
    };
    assert_eq!(mechanics, [&reservation]);
}

#[test]
fn stages_lists_setup_perform_offence_and_build_output_once_each_in_run_order() {
    let build = disabled_boneshatter();
    let budget = &mut RequestBudget::default();
    let resolved = resolve(&build, &DATA, DATA.oracle(), budget).unwrap();
    let setups = Setups::new(resolved, budget).unwrap();
    let env = CalcEnv::new(&build, &DATA, setups.get(SetupKey::Main).unwrap());
    let pipeline = Pipeline::new(&build, &DATA, &setups, &env, DATA.oracle()).unwrap();
    let ids: Vec<&str> = pipeline.stages().map(|stage| stage.id().name()).collect();
    assert_eq!(ids.len(), 47, "{ids:?}");
    assert_eq!(ids[..2], ["setup.class_attributes", "setup.base_mods"]);
    assert_eq!(
        ids[10..15],
        [
            "setup.skills",
            "setup.wipe",
            "setup.skill_data",
            "perform.keystones",
            "perform.attributes",
        ]
    );
    assert_eq!(
        ids[25..34],
        [
            "defence.speed",
            "defence.damage_taken",
            "defence.taken_from_hit",
            "defence.stun",
            "defence.ehp_pools",
            "defence.hits_to_die",
            "defence.maximum_hit",
            "offence.skill_data",
            "offence.costs",
        ]
    );
    assert_eq!(
        ids[43..],
        [
            "offence.combine_dps",
            "offence.per_second_costs",
            "build_output.full_dps",
            "build_output.spec_totals"
        ]
    );
}

#[test]
fn calculate_of_a_warcry_writes_its_cast_time_and_reports_its_skill_type() {
    let id = "skills-multi-effect-warrior-l1";
    let budget = &mut RequestBudget::default();
    let calculation = calculate(&fixture(id), &DATA, DATA.oracle(), budget).unwrap();
    let golden = std::fs::read(common::traced::golden().join(id).join("golden.json")).unwrap();
    let golden: serde_json::Value = serde_json::from_slice(&golden).unwrap();
    let want = golden["actors"]["player"]["output"]["/WarcryCastTime"].as_f64();
    let CanonValue::Object(output) = calculation.output() else {
        panic!("{:?}", calculation.output());
    };
    let got = output.get(&CanonKey::Str("WarcryCastTime".into()));
    assert_eq!(got, want.map(CanonValue::Number).as_ref());
    let skill_type = DiagnosticKind::Unsupported {
        mechanic: "offence.skill_type_stats",
    };
    assert!(
        calculation
            .diagnostics()
            .iter()
            .any(|d| d.kind == skill_type),
        "{:?}",
        calculation.diagnostics()
    );
}

/// Fixture `id`'s `TotalDPS`: ours from `calculate`, then PoB's golden.
fn total_dps(id: &str) -> (Option<f64>, Option<f64>) {
    let budget = &mut RequestBudget::default();
    let calculation = calculate(&fixture(id), &DATA, DATA.oracle(), budget).unwrap();
    let CanonValue::Object(output) = calculation.output() else {
        panic!("{:?}", calculation.output());
    };
    let ours = match output.get(&CanonKey::Str("TotalDPS".into())) {
        Some(CanonValue::Number(dps)) => Some(*dps),
        _ => None,
    };
    let golden = std::fs::read(common::traced::golden().join(id).join("golden.json")).unwrap();
    let golden: serde_json::Value = serde_json::from_slice(&golden).unwrap();
    (
        ours,
        golden["actors"]["player"]["output"]["/TotalDPS"].as_f64(),
    )
}

#[test]
fn calculate_matches_pob_total_dps_on_builds_whose_loadout_and_main_skill_set_conditions() {
    let (ours, pob) = total_dps("pass-dual-wield-maces-warrior-l50");
    assert_eq!(ours, pob);
}

#[test]
fn calculate_matches_pob_total_dps_on_builds_whose_mods_change_the_enemy() {
    let mut diverging = Vec::new();
    for id in [
        "port-attacks-crit-damage-ranger-l50",
        "port-attacks-crit-damage-static-ranger-l50",
        "port-attacks-dual-wield-alternating-warrior-l50",
        "port-attacks-dual-wield-double-warrior-l50",
        "port-attacks-garukhan-bifurcated-monk-l50",
        "port-attacks-garukhan-normal-monk-l50",
        "port-attacks-inevitable-crit-bifurcated-ranger-l50",
        "port-attacks-inevitable-crit-ranger-l50",
        "port-attacks-inevitable-crit-zero-chance-ranger-l50",
    ] {
        let (ours, pob) = total_dps(id);
        if ours != pob {
            diverging.push(format!("{id}: ours {ours:?}, PoB {pob:?}"));
        }
    }
    let known = tc_crosscheck::pin_divergences::PinDivergences::committed().unwrap();
    if let Err(drift) = known
        .check("pipeline.enemy_total_dps")
        .unwrap()
        .verify(diverging)
    {
        panic!("{drift}");
    }
}

fn reports(id: &str, mechanic: &'static str) -> bool {
    let budget = &mut RequestBudget::default();
    let calculation = calculate(&fixture(id), &DATA, DATA.oracle(), budget).unwrap();
    let kind = DiagnosticKind::Unsupported { mechanic };
    calculation.diagnostics().iter().any(|d| d.kind == kind)
}

#[test]
fn calculate_reports_the_unapplied_buffs_of_a_skill_that_grants_any() {
    let buffs = "perform.charges_misc_buffs";
    assert!(reports("port-skills-barrage-ice-shot-ranger-l50", buffs));
    assert!(reports("offence-conversion-skill-global-ranger-l50", buffs));
    assert!(!reports("pass-dual-wield-maces-warrior-l50", buffs));
}

#[test]
fn calculate_answers_every_l4_build_without_an_offence_error() {
    let mut ids: Vec<String> = std::fs::read_dir(golden())
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    ids.sort_unstable();
    assert!(ids.len() > 100, "{} fixtures", ids.len());
    for id in ids {
        let budget = &mut RequestBudget::default();
        let calculation = calculate(&fixture(&id), &DATA, DATA.oracle(), budget);
        let calculation = calculation.unwrap_or_else(|err| panic!("{id}: {err}"));
        let failed = (calculation.diagnostics().iter())
            .find(|diagnostic| matches!(diagnostic.kind, DiagnosticKind::Failed { .. }));
        assert_eq!(failed, None, "{id}");
    }
}

#[test]
fn calculate_drops_offence_and_reports_its_error_but_keeps_setup_and_perform_outputs() {
    let data = data_with(FileName::Enums, |record| {
        let CanonValue::Object(enums) = record else {
            panic!("{record:?}");
        };
        let Some(CanonValue::Object(types)) = enums.get_mut(&CanonKey::Str("SkillType".into()))
        else {
            panic!("{enums:?}");
        };
        let moving = types.remove(&CanonKey::Str("UsableWhileMoving".into()));
        moving.unwrap();
    });
    let build = fixture("port-offence-conversion-fractional-sorceress-l50");
    let budget = &mut RequestBudget::default();
    let calculation = calculate(&build, &data, data.oracle(), budget).unwrap();
    let CanonValue::Object(output) = calculation.output() else {
        panic!("{:?}", calculation.output());
    };
    let key = |name: &str| CanonKey::Str(name.into());
    for kept in ["Life", "Str", "FireResist", "MovementSpeedMod"] {
        assert!(output.contains_key(&key(kept)), "{kept}");
    }
    for dropped in ["ManaCost", "HitChance", "TotalDPS", "MainHand", "Speed"] {
        assert!(!output.contains_key(&key(dropped)), "{dropped}");
    }
    let failed: Vec<_> = (calculation.diagnostics().iter())
        .filter_map(|diagnostic| match &diagnostic.kind {
            DiagnosticKind::Failed { mechanic, message } => Some((
                diagnostic.invocation.to_string(),
                *mechanic,
                message.clone(),
            )),
            _ => None,
        })
        .collect();
    let [(invocation, mechanic, message)] = &failed[..] else {
        panic!("{failed:?}");
    };
    assert_eq!(
        invocation,
        "offence.skill_data|player|FireballPlayer|-|main|1"
    );
    assert_eq!(*mechanic, "offence.error");
    assert!(message.contains("UsableWhileMoving"), "{message}");
    let checkpoints: Vec<String> = (calculation.captures().iter())
        .map(|capture| capture.instance.checkpoint.name().to_owned())
        .collect();
    assert!(
        checkpoints.contains(&"AfterDefence".to_owned()),
        "{checkpoints:?}"
    );
    assert!(
        !checkpoints.contains(&"AfterOffence".to_owned()),
        "{checkpoints:?}"
    );
}

#[test]
fn calculate_reports_an_offence_error_in_a_full_dps_round_and_keeps_the_main_offence() {
    let data = data_with(FileName::Enums, |record| {
        let CanonValue::Object(enums) = record else {
            panic!("{record:?}");
        };
        let Some(CanonValue::Object(types)) = enums.get_mut(&CanonKey::Str("SkillType".into()))
        else {
            panic!("{enums:?}");
        };
        types
            .remove(&CanonKey::Str("ProjectileNumber".into()))
            .unwrap();
    });
    let spark = r#"<Skill enabled="true" includeInFullDPS="true" label="" mainActiveSkill="1" mainActiveSkillCalcs="nil" set1="true" set2="true" set3="true"><Gem corruptLevel="0" corrupted="false" count="1" enableGlobal1="true" enableGlobal2="true" enabled="true" gemId="Metadata/Items/Gems/SkillGemSpark" level="1" nameSpec="Spark" quality="0" skillId="SparkPlayer" variantId="Spark"/></Skill>"#;
    let id = "pass-dual-wield-maces-warrior-l50";
    let xml = fixture_xml(id).replacen("</SkillSet>", &format!("{spark}</SkillSet>"), 1);
    let budget = &mut RequestBudget::default();
    let build = Build::from_xml(xml.as_bytes(), &Limits::default(), budget).unwrap();
    let calculation = calculate(&build, &data, data.oracle(), budget).unwrap();
    let rounds: Vec<(&str, Option<f64>)> = (calculation.full_dps().iter())
        .map(|round| (round.player.name.as_str(), round.player.harvest.total_dps))
        .collect();
    let [("Boneshatter", Some(boneshatter)), ("Spark", None)] = rounds[..] else {
        panic!("{rounds:?}");
    };
    assert!(boneshatter > 0.0, "{boneshatter}");
    let failed: Vec<(String, &str)> = (calculation.diagnostics().iter())
        .filter_map(|diagnostic| match &diagnostic.kind {
            DiagnosticKind::Failed { mechanic, .. } => {
                Some((diagnostic.invocation.to_string(), *mechanic))
            }
            _ => None,
        })
        .collect();
    assert_eq!(
        failed,
        [(
            "offence.skill_data|player|SparkPlayer|-|fulldps|1".to_owned(),
            "offence.error"
        )]
    );
    let unchanged = calculate(&build, &DATA, DATA.oracle(), budget).unwrap();
    let CanonValue::Object(output) = calculation.output() else {
        panic!("{:?}", calculation.output());
    };
    let CanonValue::Object(unchanged) = unchanged.output() else {
        panic!("{:?}", unchanged.output());
    };
    for kept in ["TotalDPS", "HitChance", "Speed", "MainHand", "OffHand"] {
        let key = CanonKey::Str(kept.into());
        assert!(output.contains_key(&key), "{kept}");
        assert_eq!(output.get(&key), unchanged.get(&key), "{kept}");
    }
}

#[test]
fn calculate_adds_the_wolf_and_bear_form_mods_of_the_main_skill() {
    let output = |skill: &str| {
        let budget = &mut RequestBudget::default();
        let calculation = calculate(&witch_with(skill), &DATA, DATA.oracle(), budget).unwrap();
        let CanonValue::Object(output) = calculation.output() else {
            panic!("{:?}", calculation.output());
        };
        let number = |name: &str| match output.get(&CanonKey::Str(name.into())) {
            Some(CanonValue::Number(value)) => *value,
            other => panic!("{skill} {name}: {other:?}"),
        };
        let unsupported = (calculation.diagnostics().iter()).any(|diagnostic| {
            diagnostic.kind
                == DiagnosticKind::Unsupported {
                    mechanic: "perform.main_skill_conditions",
                }
        });
        (number("MovementSpeedMod"), number("Armour"), unsupported)
    };
    assert_eq!(output("BoneshatterPlayer"), (1.0, 0.0, false));
    assert_eq!(
        output("WolfShredPlayer"),
        (1.3, 0.0, false),
        "30% increased movement speed"
    );
    assert_eq!(
        output("BearMaulPlayer"),
        (1.0, 20.0, false),
        "10 armour per level, plus 10"
    );
}

#[test]
fn calculate_fails_when_offence_exceeds_the_budget_rather_than_reporting_it() {
    let build = fixture("port-offence-conversion-fractional-sorceress-l50");
    let mut perform_only = RequestBudget::default();
    let budget = &mut RequestBudget::default();
    let setups = Setups::new(
        resolve(&build, &DATA, DATA.oracle(), budget).unwrap(),
        budget,
    );
    let setups = setups.unwrap();
    let env = CalcEnv::new(&build, &DATA, setups.get(SetupKey::Main).unwrap());
    let pipeline = Pipeline::new(&build, &DATA, &setups, &env, DATA.oracle()).unwrap();
    let perform = pipeline.perform();
    calculate_with(&build, &DATA, DATA.oracle(), perform, &mut perform_only).unwrap();
    let limit = perform_only.used(Counter::ModEvals) + 10;
    let mut full = RequestBudget::default();
    calculate(&build, &DATA, DATA.oracle(), &mut full).unwrap();
    assert!(
        full.used(Counter::ModEvals) > limit,
        "offence evaluates mods"
    );
    let budget = &mut RequestBudget::new(BudgetLimits::default().with(Counter::ModEvals, limit));
    let result = calculate(&build, &DATA, DATA.oracle(), budget);
    assert!(
        matches!(&result, Err(CalcError::BudgetExceeded(exceeded)) if exceeded.counter == Counter::ModEvals),
        "{:?}",
        result.map(|calculation| calculation.diagnostics().to_vec())
    );
}
