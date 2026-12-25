//! `Pipeline`: the schedule production `calculate` builds after setup, for the main skill setup
//! chose, and what a disabled main skill writes.

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic)]

mod common;

use tc_build::{Build, Limits};
use tc_core::RequestBudget;
use tc_core::canon::{CanonKey, CanonValue};
use tc_engine::setup::resolve;
use tc_engine::{CalcEnv, DiagnosticKind, Pipeline, Step, calculate};

use common::traced::fixture_xml;
use common::{DATA, WITCH, Xml};

/// Each step after setup's last checkpoint, as its invocation id or checkpoint instance.
fn steps_after_setup(build: &Build) -> Vec<String> {
    let budget = &mut RequestBudget::default();
    let resolved = resolve(build, &DATA, budget).unwrap();
    let env = CalcEnv::new(build, &DATA, &resolved).unwrap();
    let pipeline = Pipeline::new(build, &DATA, &resolved, &env, DATA.oracle()).unwrap();
    let run = pipeline.run(budget).unwrap();
    let steps = run.schedule.steps();
    let setup_end = steps
        .iter()
        .rposition(|step| {
            matches!(step, Step::Checkpoint { instance } if instance.checkpoint.name() == "SetupModDb")
        })
        .unwrap();
    steps[setup_end + 1..]
        .iter()
        .filter_map(|step| match step {
            Step::Run { id, .. } => Some(id.to_string()),
            Step::Checkpoint { instance } => Some(instance.to_string()),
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
        "perform.attributes",
        "defence.pools",
        "defence.resists",
        "defence.base_defences",
        "defence.speed",
        "AfterDefence",
    ];
    let skill_level = [
        "offence.skill_data",
        "offence.costs",
        "offence.conversion",
        "offence.pass_list",
    ];
    [ids(&perform, skill, "-"), ids(&skill_level, skill, "-")].concat()
}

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
        ids(&["offence.combine_dps", "AfterOffence"], skill, "-"),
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
        ids(&["offence.combine_dps", "AfterOffence"], skill, "-"),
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
        ids(&["offence.combine_dps", "AfterOffence"], skill, "-"),
    ]
    .concat();
    let build = fixture("pass-dual-wield-maces-warrior-l50");
    assert_eq!(steps_after_setup(&build), want);
}

/// A Witch whose one group, the main one, holds Boneshatter, an attack no empty hand can use.
fn disabled_boneshatter() -> Build {
    let skills = r#"<Skills><SkillSet id="1"><Skill><Gem skillId="BoneshatterPlayer" level="1" quality="0"/></Skill></SkillSet></Skills>"#;
    let spec = format!(r#"{WITCH} nodes="""#);
    let mut build = Xml {
        spec: &spec,
        rest: skills,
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
        perform_and_skill_level(skill)[..6].to_vec(),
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
fn stages_lists_setup_perform_and_offence_once_each_in_run_order() {
    let build = disabled_boneshatter();
    let budget = &mut RequestBudget::default();
    let resolved = resolve(&build, &DATA, budget).unwrap();
    let env = CalcEnv::new(&build, &DATA, &resolved).unwrap();
    let pipeline = Pipeline::new(&build, &DATA, &resolved, &env, DATA.oracle()).unwrap();
    let ids: Vec<&str> = pipeline.stages().map(|stage| stage.id().name()).collect();
    assert_eq!(ids.len(), 28, "{ids:?}");
    assert_eq!(ids[..2], ["setup.class_attributes", "setup.base_mods"]);
    assert_eq!(
        ids[10..18],
        [
            "setup.skills",
            "perform.attributes",
            "defence.pools",
            "defence.resists",
            "defence.base_defences",
            "defence.speed",
            "offence.skill_data",
            "offence.costs",
        ]
    );
    assert_eq!(ids[27], "offence.combine_dps");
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
        assert_eq!(ours, pob, "{id}");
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
