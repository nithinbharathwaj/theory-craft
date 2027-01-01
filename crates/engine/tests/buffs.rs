//! The buffs and auras stage, `perform.buffs`, run after setup on Witch builds whose skills get
//! global effects from custom mod lines.

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use tc_build::Build;
use tc_core::model::{Modifier, VarId};
use tc_core::{ModSource, ParseResult, RequestBudget};
use tc_engine::offence::BuffMode;
use tc_engine::perform::{Buffs, DEFAULT_MAIN_SKILL};
use tc_engine::setup::{SetupStages, new_state, resolve};
use tc_engine::{
    ActorRef, CalcEnv, DiagnosticKind, Envs, PassEnv, PassKind, Schedule, Scope, SkillId, StageId,
    State,
};

use common::stage::mods;
use common::{DATA, WITCH, Xml};

const FIREBALL: &str = r#"<Gem skillId="FireballPlayer" level="1" quality="0"/>"#;
const SPARK: &str = r#"<Gem skillId="SparkPlayer" level="1" quality="0"/>"#;
const B: &str = r#""effectName":"B","effectType":"Buff""#;
const TEST_BUFF: &str = r#""effectName":"Test Buff","effectType":"Buff""#;
const VAAL_GRACE: &str = r#""effectName":"Vaal Grace","effectType":"Aura""#;

struct Json;

impl ModSource for Json {
    fn parse(
        &self,
        line: &str,
        _: &mut RequestBudget,
    ) -> Result<Option<ParseResult>, tc_core::Error> {
        let modifier = Modifier::try_from(&tc_core::canon::decode(line.as_bytes()).unwrap())?;
        Ok(Some(ParseResult {
            mods: Some(vec![modifier]),
            extra: None,
        }))
    }
}

fn effect(name: &str, value: u8, fields: &str) -> String {
    format!(
        r##"{{"flags":0,"keywordFlags":0,"name":"ExtraSkillMod","type":"LIST","value":{{"mod":{{"#1":{{{fields},"type":"GlobalEffect"}},"flags":0,"keywordFlags":0,"name":"{name}","type":"BASE","value":{value}}}}}}}"##
    )
}

fn line(name: &str, kind: &str, value: &str) -> String {
    format!(r#"{{"flags":0,"keywordFlags":0,"name":"{name}","type":"{kind}","value":{value}}}"#)
}

fn witch(gems: &[&str], lines: &[String]) -> Build {
    let rest = format!(
        r#"<Skills><SkillSet id="1"><Skill>{}</Skill></SkillSet></Skills><Config activeConfigSet="1"><ConfigSet id="1"><CustomModifierBlock enabled="true" title="T">{}</CustomModifierBlock></ConfigSet></Config>"#,
        gems.concat(),
        lines.join("\n")
    );
    let spec = format!(r#"{WITCH} nodes="""#);
    let mut build = Xml {
        spec: &spec,
        rest: &rest,
        ..Xml::default()
    }
    .build();
    build.main_socket_group = 1.0;
    build
}

fn run_mode(gems: &[&str], lines: &[String], mode: BuffMode) -> Envs {
    let build = witch(gems, lines);
    let budget = &mut RequestBudget::default();
    let resolved = resolve(&build, &DATA, &Json, budget).unwrap();
    let env = CalcEnv::new(&build, &DATA, &resolved);
    let setup = SetupStages::new(&build, &DATA, &resolved, &env, &Json);
    let mut state = new_state(&DATA, budget).unwrap();
    let id = SkillId::new(DEFAULT_MAIN_SKILL).unwrap();
    let main = state.add_skill(ActorRef::Player, id, budget).unwrap();
    let buffs = Buffs::new(&DATA, mode);
    let mut schedule = Schedule::new();
    schedule
        .begin_pass(PassKind::Main, PassEnv::Main, budget)
        .unwrap();
    setup.push(&mut schedule, budget).unwrap();
    let scope = Scope::in_perform(ActorRef::Player, main);
    schedule.invoke(&buffs, scope, budget).unwrap();
    schedule.end_pass(budget).unwrap();
    let mut envs = Envs::new(state);
    schedule.run(&mut envs, budget).unwrap();
    envs
}

fn run(gems: &[&str], lines: &[String]) -> Envs {
    run_mode(gems, lines, BuffMode::Effective)
}

fn player(state: &State, name: &str) -> Option<String> {
    mods(state, ActorRef::Player, name)
}

fn condition(state: &State, name: &str) -> bool {
    (state.condition(ActorRef::Player, &VarId::from_pob(name))).unwrap()
}

fn multiplier(state: &State, name: &str) -> f64 {
    (state.multiplier(ActorRef::Player, &VarId::from_pob(name))).unwrap()
}

fn reported(envs: &Envs) -> Vec<&'static str> {
    (envs.get(PassEnv::Main).diagnostics().iter())
        .filter(|d| d.invocation.stage == StageId::new("perform.buffs"))
        .map(|d| match d.kind {
            DiagnosticKind::Unsupported { mechanic } => mechanic,
            ref other => panic!("{other:?}"),
        })
        .collect()
}

fn values(state: &State, name: &str) -> Vec<f64> {
    let Some(json) = player(state, name) else {
        return Vec::new();
    };
    let list: serde_json::Value = serde_json::from_str(&json).unwrap();
    (list.as_array().unwrap().iter())
        .map(|m| m["value"].as_f64().unwrap())
        .collect()
}

#[test]
fn buff_scales_by_buff_effect_truncates_and_counts_as_a_buff_on_self() {
    for (name, inc, want) in [
        ("BuffEffect", "50", 15.0),
        ("BuffEffect", "25", 12.0),
        ("BuffEffect", "0", 10.0),
        ("TestBuffEffect", "50", 15.0),
        ("AuraEffect", "50", 10.0),
    ] {
        let lines = [effect("BuffTest", 10, TEST_BUFF), line(name, "INC", inc)];
        let envs = run(&[FIREBALL], &lines);
        let state = envs.get(PassEnv::Main);
        assert_eq!(values(state, "BuffTest"), [want], "{inc}% increased {name}");
        assert!(condition(state, "AffectedByTestBuff"));
        assert!(!condition(state, "AffectedByAura"));
        assert!((multiplier(state, "BuffOnSelf") - 1.0).abs() < f64::EPSILON);
        assert_eq!(reported(&envs), Vec::<&str>::new());
    }
}

#[test]
fn one_buff_from_two_skills_keeps_the_larger_of_each_mod() {
    let lines = [effect("BuffTest", 10, B), line("BuffEffect", "INC", "50")];
    let envs = run(&[FIREBALL, SPARK], &lines);
    let state = envs.get(PassEnv::Main);
    assert_eq!(values(state, "BuffTest"), [15.0]);
    assert!((multiplier(state, "BuffOnSelf") - 1.0).abs() < f64::EPSILON);
}

#[test]
fn aura_scales_its_mods_and_the_extra_aura_effect_by_aura_effect() {
    let extra = r#"{"flags":0,"keywordFlags":0,"name":"ExtraAuraEffect","type":"LIST","value":{"mod":{"flags":0,"keywordFlags":0,"name":"AuraExtra","type":"BASE","value":4}}}"#;
    let lines = [
        effect("AuraTest", 10, VAAL_GRACE),
        line("AuraEffect", "INC", "30"),
        extra.to_owned(),
        extra.to_owned(),
    ];
    let envs = run(&[FIREBALL], &lines);
    let state = envs.get(PassEnv::Main);
    assert_eq!(values(state, "AuraTest"), [13.0]);
    assert_eq!(values(state, "AuraExtra"), [10.0], "(4 + 4) × 1.3 = 10.4");
    for name in ["AffectedByAura", "AffectedByVaalGrace", "AffectedByGrace"] {
        assert!(condition(state, name), "{name}");
    }
    assert!((multiplier(state, "BuffOnSelf") - 1.0).abs() < f64::EPSILON);
}

#[test]
fn nothing_applies_without_buffs_and_a_buff_needs_its_condition_and_the_player() {
    let buff = effect("BuffTest", 10, B);
    let unbuffed = run_mode(&[FIREBALL], &[buff], BuffMode::Unbuffed);
    assert_eq!(player(unbuffed.get(PassEnv::Main), "BuffTest"), None);
    for fields in [
        r#""effectCond":"Never","effectName":"B","effectType":"Buff""#,
        r#""applyNotPlayer":true,"effectName":"B","effectType":"Buff""#,
        r#""effectEnemyCond":"Never","effectName":"B","effectType":"Aura""#,
    ] {
        let envs = run(&[FIREBALL], &[effect("BuffTest", 10, fields)]);
        let state = envs.get(PassEnv::Main);
        assert_eq!(player(state, "BuffTest"), None, "{fields}");
        assert!(!condition(state, "AffectedByB"), "{fields}");
    }
}

#[test]
fn effects_the_stage_does_not_model_are_reported_once_each() {
    let cases = [
        (r#""effectType":"Curse""#, "perform.curses_debuffs"),
        (r#""effectType":"Debuff""#, "perform.curses_debuffs"),
        (r#""effectType":"Warcry""#, "perform.warcry_buffs"),
        (r#""effectType":"Guard""#, "perform.guards"),
        (
            r#""effectCond":"AffectedByFlask","effectType":"Buff""#,
            "perform.charges_misc_buffs",
        ),
    ];
    for (kind, mechanic) in cases {
        let fields = &format!(r#""effectName":"E",{kind}"#);
        let envs = run(&[FIREBALL, SPARK], &[effect("BuffTest", 1, fields)]);
        assert_eq!(reported(&envs), [mechanic], "{fields}");
    }
    let keystone = r##"{"flags":0,"keywordFlags":0,"name":"ExtraSkillMod","type":"LIST","value":{"mod":{"#1":{"effectName":"K","effectType":"Buff","type":"GlobalEffect"},"flags":0,"keywordFlags":0,"name":"Keystone","type":"LIST","value":"Iron Reflexes"}}}"##;
    let envs = run(&[FIREBALL], &[keystone.to_owned()]);
    assert_eq!(reported(&envs), ["perform.buff_keystones"]);
    let extra = r#"{"flags":0,"keywordFlags":0,"name":"ExtraAura","type":"LIST","value":{"mod":{"flags":0,"keywordFlags":0,"name":"Life","type":"BASE","value":5}}}"#;
    let envs = run_mode(&[FIREBALL], &[extra.to_owned()], BuffMode::Unbuffed);
    assert_eq!(reported(&envs), ["perform.extra_auras"]);
}

#[test]
fn a_remnant_skill_with_breach_flame_chaos_gain_is_reported() {
    let frost_bomb = r#"<Gem skillId="FrostBombPlayer" level="1" quality="0"/>"#;
    let gain = line("BreachFlameChaosGain", "BASE", "5");
    let remnants = |gem: &str, lines: &[String]| {
        let envs = run(&[gem], lines);
        reported(&envs).contains(&"perform.remnant_buffs")
    };
    assert!(remnants(frost_bomb, std::slice::from_ref(&gain)));
    assert!(!remnants(frost_bomb, &[]));
    assert!(!remnants(FIREBALL, &[gain]));
}

#[test]
fn a_buff_scale_that_reads_an_unmodelled_condition_is_reported() {
    let cursed = r##"{"#1":{"type":"Condition","var":"Cursed"},"flags":0,"keywordFlags":0,"name":"BuffEffect","type":"INC","value":10}"##;
    let lines = [effect("BuffTest", 10, B), cursed.to_owned()];
    let envs = run(&[FIREBALL], &lines);
    assert_eq!(reported(&envs), ["perform.charges_misc_buffs"]);
}
