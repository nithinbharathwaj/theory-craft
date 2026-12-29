//! The buffs and auras stage, `perform.buffs`, run after setup on Witch builds whose skills get
//! buffs from custom mod lines or their gems.

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use tc_build::Build;
use tc_core::canon::{CanonKey, CanonValue};
use tc_core::model::{Modifier, VarId};
use tc_core::{ModSource, ParseResult, RequestBudget};
use tc_engine::offence::BuffMode;
use tc_engine::perform::Buffs;
use tc_engine::setup::{SetupStages, new_state, resolve};
use tc_engine::{
    ActorRef, CalcEnv, DiagnosticKind, Envs, PassEnv, PassKind, Progress, Schedule, Scope, State,
};

use common::{DATA, WITCH, Xml};

const FIREBALL: &str = r#"<Gem skillId="FireballPlayer" level="1" quality="0"/>"#;
const SPARK: &str = r#"<Gem skillId="SparkPlayer" level="1" quality="0"/>"#;

/// Custom mod lines, each the canon JSON of its one mod.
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

/// An `ExtraSkillMod` that gives every skill a global effect mod `BuffTest` `BASE` `value`,
/// with the `GlobalEffect` fields `fields` (canon JSON members).
fn effect(value: u8, fields: &str) -> String {
    format!(
        r##"{{"flags":0,"keywordFlags":0,"name":"ExtraSkillMod","type":"LIST","value":{{"mod":{{"#1":{{{fields},"type":"GlobalEffect"}},"flags":0,"keywordFlags":0,"name":"BuffTest","type":"BASE","value":{value}}}}}}}"##
    )
}

/// A plain player mod line.
fn line(name: &str, kind: &str, value: &str) -> String {
    format!(r#"{{"flags":0,"keywordFlags":0,"name":"{name}","type":"{kind}","value":{value}}}"#)
}

/// A level-1 Witch with one group of `gems`, main, and the custom mod `lines`.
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

/// Setup, then the stage in `mode`, for the main skill setup chose.
fn run(build: &Build, mode: BuffMode) -> Envs {
    let budget = &mut RequestBudget::default();
    let setup = resolve(build, &DATA, budget).unwrap();
    let env = CalcEnv::new(build, &DATA, &setup).unwrap();
    let stages = SetupStages::new(build, &DATA, &setup, &env, &Json);
    let buffs = Buffs::new(&DATA, mode);
    let mut envs = Envs::new(new_state(&DATA, budget).unwrap());
    let mut schedule = Schedule::new();
    let mut progress = Progress::new();
    schedule
        .begin_pass(PassKind::Main, PassEnv::Main, budget)
        .unwrap();
    stages.push(&mut schedule, budget).unwrap();
    schedule
        .run_pending(&mut progress, &mut envs, budget)
        .unwrap();
    let state = envs.get(PassEnv::Main);
    let main = state.main_skill(ActorRef::Player).unwrap().unwrap().clone();
    let scope = Scope::in_perform(ActorRef::Player, main);
    schedule.invoke(&buffs, scope, budget).unwrap();
    schedule.end_pass(budget).unwrap();
    schedule
        .run_pending(&mut progress, &mut envs, budget)
        .unwrap();
    envs
}

/// The values of the player's mods named `name`, in insertion order.
fn values(state: &State, name: &str) -> Vec<CanonValue> {
    let snapshot = state.mods_snapshot(ActorRef::Player).unwrap();
    let key = |k: &str| CanonKey::Str(k.into());
    let CanonValue::Object(top) = snapshot else {
        panic!("{snapshot:?}")
    };
    let CanonValue::Array(layers) = &top[&key("layers")] else {
        panic!()
    };
    let CanonValue::Object(layer) = &layers[0] else {
        panic!()
    };
    let Some(CanonValue::Object(mods)) = layer.get(&key("mods")) else {
        return Vec::new();
    };
    let Some(CanonValue::Array(list)) = mods.get(&key(name)) else {
        return Vec::new();
    };
    list.iter()
        .map(|m| match m {
            CanonValue::Object(fields) => fields[&key("value")].clone(),
            other => panic!("{other:?}"),
        })
        .collect()
}

fn numbers(values: &[f64]) -> Vec<CanonValue> {
    values.iter().map(|&x| CanonValue::Number(x)).collect()
}

fn condition(state: &State, name: &str) -> bool {
    state
        .condition(ActorRef::Player, &VarId::from_pob(name))
        .unwrap()
}

fn multiplier(state: &State, name: &str) -> f64 {
    state
        .multiplier(ActorRef::Player, &VarId::from_pob(name))
        .unwrap()
}

/// The mechanics the stage reported unsupported.
fn unsupported(state: &State) -> Vec<&'static str> {
    (state.diagnostics().iter())
        .filter(|d| d.invocation.stage.name() == "perform.buffs")
        .map(|d| match d.kind {
            DiagnosticKind::Unsupported { mechanic } => mechanic,
            ref other => panic!("{other:?}"),
        })
        .collect()
}

#[test]
fn buffs_buff_is_scaled_by_buff_effect_and_added_once_per_name() {
    let lines = [
        effect(10, r#""effectType":"Buff","effectName":"Test Buff""#),
        line("BuffEffect", "INC", "50"),
    ];
    let envs = run(&witch(&[FIREBALL, SPARK], &lines), BuffMode::Effective);
    let state = envs.get(PassEnv::Main);
    assert_eq!(values(state, "BuffTest"), numbers(&[15.0]));
    assert!(condition(state, "AffectedByTestBuff"));
    assert_eq!(multiplier(state, "BuffOnSelf"), 1.0);
    assert_eq!(unsupported(state), Vec::<&str>::new());
}

#[test]
fn buffs_aura_is_scaled_by_aura_effect_and_sets_the_aura_conditions() {
    let lines = [
        effect(10, r#""effectType":"Aura","effectName":"Vaal Test""#),
        line("AuraEffect", "INC", "100"),
        line("Magnitude", "MORE", "50"),
    ];
    let envs = run(&witch(&[FIREBALL], &lines), BuffMode::Effective);
    let state = envs.get(PassEnv::Main);
    assert_eq!(values(state, "BuffTest"), numbers(&[30.0]));
    for name in ["AffectedByAura", "AffectedByVaalTest", "AffectedByTest"] {
        assert!(condition(state, name), "{name}");
    }
}

#[test]
fn buffs_in_unbuffed_mode_add_nothing() {
    let lines = [effect(10, r#""effectType":"Buff""#)];
    let envs = run(&witch(&[FIREBALL], &lines), BuffMode::Unbuffed);
    let state = envs.get(PassEnv::Main);
    assert_eq!(values(state, "BuffTest"), Vec::new());
    assert_eq!(multiplier(state, "BuffOnSelf"), 0.0);
}

#[test]
fn buffs_buff_whose_effect_condition_fails_is_skipped() {
    let lines = [effect(10, r#""effectType":"Buff","effectCond":"Never""#)];
    let envs = run(&witch(&[FIREBALL], &lines), BuffMode::Effective);
    assert_eq!(values(envs.get(PassEnv::Main), "BuffTest"), Vec::new());
}

#[test]
fn buffs_guard_takes_its_slot_and_two_other_guards_are_unsupported() {
    let one = [effect(
        10,
        r#""effectType":"Guard","effectName":"Steelskin""#,
    )];
    let envs = run(&witch(&[FIREBALL], &one), BuffMode::Effective);
    let state = envs.get(PassEnv::Main);
    assert_eq!(values(state, "BuffTest"), numbers(&[10.0]));
    for name in [
        "AffectedByGuardSkill",
        "AffectedByNonVaalGuardSkill",
        "AffectedBySteelskin",
    ] {
        assert!(condition(state, name), "{name}");
    }
    let two = [
        effect(10, r#""effectType":"Guard","effectName":"Steelskin""#),
        effect(20, r#""effectType":"Guard","effectName":"Molten Shell""#),
    ];
    let envs = run(&witch(&[FIREBALL], &two), BuffMode::Effective);
    assert_eq!(
        unsupported(envs.get(PassEnv::Main)),
        ["perform.guard_order"]
    );
}

#[test]
fn buffs_effects_the_stage_does_not_apply_are_unsupported_in_the_modes_they_apply() {
    for (fields, mode, want) in [
        (
            r#""effectType":"Curse""#,
            BuffMode::Unbuffed,
            &[][..] as &[&str],
        ),
        (r#""effectType":"Debuff""#, BuffMode::Effective, &[]),
        (r#""effectType":"Debuff""#, BuffMode::Combat, &[]),
        (r#""effectType":"Warcry""#, BuffMode::Unbuffed, &[]),
        (r#""effectType":"Link""#, BuffMode::Effective, &[]),
    ] {
        let envs = run(&witch(&[FIREBALL], &[effect(1, fields)]), mode);
        assert_eq!(
            unsupported(envs.get(PassEnv::Main)),
            want,
            "{fields} {mode:?}"
        );
    }
}

#[test]
fn buffs_added_mods_that_read_later_steps_or_add_keystones_are_unsupported() {
    let charges = r##"{"flags":0,"keywordFlags":0,"name":"ExtraSkillMod","type":"LIST","value":{"mod":{"#1":{"effectType":"Buff","type":"GlobalEffect"},"#2":{"type":"Multiplier","var":"PowerCharge"},"flags":0,"keywordFlags":0,"name":"BuffTest","type":"BASE","value":1}}}"##;
    let keystone = r##"{"flags":0,"keywordFlags":0,"name":"ExtraSkillMod","type":"LIST","value":{"mod":{"#1":{"effectType":"Buff","type":"GlobalEffect"},"flags":0,"keywordFlags":0,"name":"Keystone","type":"LIST","value":"Iron Reflexes"}}}"##;
    for (line, want) in [
        (charges, "perform.charges_misc_buffs"),
        (keystone, "perform.buff_keystones"),
    ] {
        let envs = run(&witch(&[FIREBALL], &[line.to_owned()]), BuffMode::Effective);
        assert_eq!(unsupported(envs.get(PassEnv::Main)), [want]);
    }
}

#[test]
fn buffs_extra_aura_is_scaled_by_effect_on_self_unless_only_for_allies() {
    let extra = |flags: &str| {
        format!(
            r#"{{"flags":0,"keywordFlags":0,"name":"ExtraAura","type":"LIST","value":{{{flags}"mod":{{"flags":0,"keywordFlags":0,"name":"BuffTest","type":"BASE","value":10}}}}}}"#
        )
    };
    let lines = [
        extra(""),
        extra(r#""notBuff":true,"#),
        extra(r#""onlyAllies":true,"#),
        line("AuraEffectOnSelf", "INC", "50"),
    ];
    let envs = run(&witch(&[FIREBALL], &lines), BuffMode::Effective);
    let state = envs.get(PassEnv::Main);
    assert_eq!(values(state, "BuffTest"), numbers(&[15.0, 15.0]));
    assert_eq!(multiplier(state, "BuffOnSelf"), 1.0);
}

#[test]
fn buffs_count_each_herald_and_self_affecting_aura_once() {
    let gems = [
        r#"<Gem skillId="HeraldOfIcePlayer" level="1" quality="0"/>"#,
        r#"<Gem skillId="PurityOfFirePlayer" level="1" quality="0"/>"#,
        FIREBALL,
    ];
    let envs = run(&witch(&gems, &[]), BuffMode::Effective);
    let state = envs.get(PassEnv::Main);
    assert_eq!(multiplier(state, "Herald"), 1.0);
    assert_eq!(multiplier(state, "AuraAffectingSelf"), 1.0);
    assert!(condition(state, "AffectedByHerald"));
    assert!(condition(state, "AffectedByPurityofFire"));
}

const CONFLUX: &str = r#"<Gem skillId="ElementalConfluxPlayer" level="1" quality="0"/>"#;

/// A player mod line with the one tag `tag` (a canon JSON object).
fn tagged(name: &str, kind: &str, value: &str, tag: &str) -> String {
    format!(
        r##"{{"#1":{tag},"flags":0,"keywordFlags":0,"name":"{name}","type":"{kind}","value":{value}}}"##
    )
}

/// An `ExtraSkillMod` that gives the skill `skill_id` alone the mod `name` `kind` `value`.
fn skill_mod(skill_id: &str, name: &str, kind: &str, value: &str) -> String {
    format!(
        r##"{{"#1":{{"skillId":"{skill_id}","type":"SkillId"}},"flags":0,"keywordFlags":0,"name":"ExtraSkillMod","type":"LIST","value":{{"mod":{{"flags":0,"keywordFlags":0,"name":"{name}","type":"{kind}","value":{value}}}}}}}"##
    )
}

#[test]
fn buffs_active_skill_buff_is_scaled_by_its_skills_buff_effect_and_own_effect() {
    let conflux = r#"{"skillId":"ElementalConfluxPlayer","type":"SkillId"}"#;
    let fireball = r#"{"skillId":"FireballPlayer","type":"SkillId"}"#;
    let lines = [
        tagged("BuffEffect", "INC", "25", conflux),
        tagged("BuffEffect", "INC", "100", fireball),
        line("ElementalConfluxEffect", "INC", "25"),
    ];
    let envs = run(&witch(&[CONFLUX, FIREBALL], &lines), BuffMode::Effective);
    let state = envs.get(PassEnv::Main);
    assert_eq!(values(state, "FireDamage"), numbers(&[60.0]));
    assert!(condition(state, "AffectedByElementalConflux"));
    assert_eq!(unsupported(state), Vec::<&str>::new());
}

#[test]
fn buffs_buff_not_player_keeps_an_active_skill_buff_off_the_player() {
    let lines = [line(
        "SkillData",
        "LIST",
        r#"{"key":"buffNotPlayer","value":true}"#,
    )];
    let envs = run(&witch(&[CONFLUX, FIREBALL], &lines), BuffMode::Effective);
    let state = envs.get(PassEnv::Main);
    assert_eq!(values(state, "FireDamage"), Vec::new());
    assert!(!condition(state, "AffectedByElementalConflux"));
}

#[test]
fn buffs_fractional_scale_truncates_the_scaled_value() {
    let lines = [
        effect(10, r#""effectType":"Buff","effectName":"Test Buff""#),
        line("BuffEffect", "INC", "15"),
    ];
    let envs = run(&witch(&[FIREBALL], &lines), BuffMode::Effective);
    assert_eq!(
        values(envs.get(PassEnv::Main), "BuffTest"),
        numbers(&[11.0])
    );
}

#[test]
fn buffs_same_buff_scaled_differently_by_two_skills_keeps_the_larger_value() {
    for gems in [[FIREBALL, SPARK], [SPARK, FIREBALL]] {
        let lines = [
            effect(10, r#""effectType":"Buff","effectName":"Test Buff""#),
            skill_mod("FireballPlayer", "TestBuffEffect", "INC", "50"),
        ];
        let envs = run(&witch(&gems, &lines), BuffMode::Effective);
        let state = envs.get(PassEnv::Main);
        assert_eq!(values(state, "BuffTest"), numbers(&[15.0]), "{gems:?}");
        assert_eq!(multiplier(state, "BuffOnSelf"), 1.0);
    }
}

#[test]
fn buffs_scale_read_of_a_flask_condition_is_unsupported_and_of_a_charge_is_not() {
    for (var, want) in [
        ("UsingFlask", &["perform.charges_misc_buffs"][..]),
        ("Fortified", &[]),
    ] {
        let cond = format!(r#"{{"type":"Condition","var":"{var}"}}"#);
        let lines = [
            effect(10, r#""effectType":"Buff","effectName":"Test Buff""#),
            tagged("BuffEffect", "INC", "50", &cond),
        ];
        let envs = run(&witch(&[FIREBALL], &lines), BuffMode::Effective);
        assert_eq!(unsupported(envs.get(PassEnv::Main)), want, "{var}");
    }
    let power = r#"{"type":"Multiplier","var":"PowerCharge"}"#;
    let lines = [
        line(
            "ExtraAura",
            "LIST",
            r#"{"mod":{"flags":0,"keywordFlags":0,"name":"BuffTest","type":"BASE","value":1}}"#,
        ),
        tagged("AuraEffectOnSelf", "INC", "50", power),
    ];
    let envs = run(&witch(&[FIREBALL], &lines), BuffMode::Effective);
    assert_eq!(
        unsupported(envs.get(PassEnv::Main)),
        ["perform.charges_misc_buffs"]
    );
}

const EFFIGY: &str = r#"<Gem skillId="DarkEffigyPlayer" level="1" quality="0"/>"#;

/// An `ExtraSkillMod` that gives every skill the aura `Test Aura` with the mod `name` `BASE`
/// `value`.
fn aura_mod(name: &str, value: &str) -> String {
    format!(
        r##"{{"flags":0,"keywordFlags":0,"name":"ExtraSkillMod","type":"LIST","value":{{"mod":{{"#1":{{"effectName":"Test Aura","effectType":"Aura","type":"GlobalEffect"}},"flags":0,"keywordFlags":0,"name":"{name}","type":"BASE","value":{value}}}}}}}"##
    )
}

/// The values of the player's mods named `name` that `lines` add to a Dark Effigy Witch.
fn effigy_added(lines: &[String], name: &str) -> Vec<CanonValue> {
    let bare = run(&witch(&[EFFIGY], &[]), BuffMode::Effective);
    let before = values(bare.get(PassEnv::Main), name).len();
    let envs = run(&witch(&[EFFIGY], lines), BuffMode::Effective);
    values(envs.get(PassEnv::Main), name)[before..].to_vec()
}

#[test]
fn buffs_main_totem_skill_copies_aura_defences_scaled_by_aura_effect_as_a_buff() {
    let lines = [
        aura_mod("FireResist", "10"),
        aura_mod("Armour", "0.5"),
        aura_mod("Life", "10"),
        line("AuraEffect", "INC", "55"),
        line("AuraEffectOnSelf", "INC", "50"),
    ];
    let envs = run(&witch(&[EFFIGY], &lines), BuffMode::Effective);
    let state = envs.get(PassEnv::Main);
    assert_eq!(effigy_added(&lines, "TotemFireResist"), numbers(&[15.0]));
    assert_eq!(effigy_added(&lines, "TotemArmour"), numbers(&[0.5 * 1.55]));
    assert_eq!(effigy_added(&lines, "TotemLife"), Vec::new());
    let effigy_aura_and_copy = 2.0;
    assert_eq!(multiplier(state, "BuffOnSelf"), effigy_aura_and_copy + 2.0);
    assert_eq!(unsupported(state), Vec::<&str>::new());

    let spared = [
        aura_mod("FireResist", "10"),
        line("SelfAurasCannotAffectAllies", "FLAG", "true"),
    ];
    let envs = run(&witch(&[EFFIGY], &spared), BuffMode::Effective);
    let state = envs.get(PassEnv::Main);
    assert_eq!(effigy_added(&spared, "TotemFireResist"), Vec::new());
    assert_eq!(multiplier(state, "BuffOnSelf"), 2.0);
}

#[test]
fn buffs_main_totem_skill_copies_extra_auras_unscaled_but_not_speed_or_crit() {
    let extra = |name: &str| {
        format!(
            r#"{{"flags":0,"keywordFlags":0,"name":"ExtraAura","type":"LIST","value":{{"mod":{{"flags":0,"keywordFlags":0,"name":"{name}","type":"BASE","value":10}}}}}}"#
        )
    };
    let lines = [
        extra("Life"),
        extra("Condition:Onslaught"),
        extra("CritChance"),
        line("AuraEffectOnSelf", "INC", "50"),
    ];
    let envs = run(&witch(&[EFFIGY], &lines), BuffMode::Effective);
    let state = envs.get(PassEnv::Main);
    assert_eq!(effigy_added(&lines, "TotemLife"), numbers(&[10.0]));
    assert_eq!(
        effigy_added(&lines, "Condition:TotemOnslaught"),
        numbers(&[10.0])
    );
    assert_eq!(effigy_added(&lines, "TotemCritChance"), Vec::new());
    assert_eq!(
        values(state, "Life").last(),
        Some(&CanonValue::Number(15.0))
    );
}

const INFERNAL: &str = r#"<Gem skillId="InfernalCryPlayer" level="1" quality="0"/>"#;

/// A level-1 Witch with Infernal Cry, whose warcry buff also gives `BuffTest` `BASE` 10, at
/// warcry power 30 with one extra empower, and the custom mod `lines`.
fn infernal(lines: &[String]) -> Envs {
    let mut lines = lines.to_vec();
    lines.push(
        r##"{"#1":{"skillId":"InfernalCryPlayer","type":"SkillId"},"flags":0,"keywordFlags":0,"name":"ExtraSkillMod","type":"LIST","value":{"mod":{"#1":{"effectName":"Infernal Cry","effectType":"Warcry","type":"GlobalEffect"},"flags":0,"keywordFlags":0,"name":"BuffTest","type":"BASE","value":10}}}"##
            .to_owned(),
    );
    lines.push(line("WarcryPower", "OVERRIDE", "30"));
    lines.push(line("ExtraEmpoweredAttacks", "BASE", "1"));
    run(&witch(&[INFERNAL], &lines), BuffMode::Effective)
}

#[test]
fn buffs_warcry_empowers_by_power_and_scales_its_buff_by_its_uptime() {
    let envs = infernal(&[]);
    let state = envs.get(PassEnv::Main);
    assert_eq!(
        values(state, "NumInfernalEmpowers"),
        numbers(&[30.0 / 10.0 + 1.0])
    );
    assert_eq!(
        values(state, "Multiplier:EmpoweringWarcryCount"),
        numbers(&[1.0])
    );
    assert!(condition(state, "AffectedByInfernal"));
    let tick: f64 = 1.0 / 0.033;
    let uptime = 8.0 / ((8.0 * tick).ceil() / tick);
    assert_eq!(
        values(state, "BuffTest"),
        numbers(&[((10.0 * uptime * 100.0 + 0.5_f64).floor() / 100.0).trunc()])
    );
    assert_eq!(unsupported(state), Vec::<&str>::new());

    let max_hit = infernal(&[line("Condition:WarcryMaxHit", "FLAG", "true")]);
    assert_eq!(
        values(max_hit.get(PassEnv::Main), "BuffTest"),
        numbers(&[10.0])
    );
}

#[test]
fn buffs_infernal_cry_gives_the_player_its_extra_fire_once_in_buffed_modes() {
    let build = witch(&[INFERNAL, INFERNAL], &[]);
    let envs = run(&build, BuffMode::Effective);
    let state = envs.get(PassEnv::Main);
    assert_eq!(values(state, "InfernalExtraFireDamage"), numbers(&[30.0]));
    assert_eq!(values(state, "InfernalActive"), [CanonValue::Bool(true)]);
    let unbuffed = run(&build, BuffMode::Unbuffed);
    let state = unbuffed.get(PassEnv::Main);
    assert_eq!(values(state, "InfernalExtraFireDamage"), Vec::new());
}

#[test]
fn buffs_warcry_mod_with_a_power_divisor_is_reported_not_applied() {
    let div = r##"{"#1":{"skillId":"InfernalCryPlayer","type":"SkillId"},"flags":0,"keywordFlags":0,"name":"ExtraSkillMod","type":"LIST","value":{"mod":{"#1":{"div":5,"effectName":"Infernal Cry","effectType":"Warcry","type":"GlobalEffect"},"flags":0,"keywordFlags":0,"name":"BuffDiv","type":"BASE","value":10}}}"##;
    let envs = infernal(&[div.to_owned()]);
    let state = envs.get(PassEnv::Main);
    assert_eq!(values(state, "BuffDiv"), Vec::new());
    let reported = state.diagnostics().iter().any(|d| {
        matches!(
            d.kind,
            DiagnosticKind::Unsupported {
                mechanic: "perform.warcry_buffs"
            }
        )
    });
    assert!(reported);
}

#[test]
fn buffs_warcry_that_cannot_be_gained_still_empowers() {
    let envs = infernal(&[line("CannotGainWarcryBuffs", "FLAG", "true")]);
    let state = envs.get(PassEnv::Main);
    assert_eq!(values(state, "NumInfernalEmpowers"), numbers(&[4.0]));
    assert!(!condition(state, "AffectedByInfernal"));
    assert_eq!(values(state, "BuffTest"), Vec::new());
}
