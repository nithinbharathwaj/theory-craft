//! The config tab's state for the config screen: the effective inputs, the placeholders after the
//! boss preset, how much of each option the engine applies, and the active skills' types.

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use tc_build::{Build, Level};
use tc_core::RequestBudget;
use tc_core::canon::{CanonKey, CanonValue};
use tc_core::model::SkillTypeId;
use tc_data::{ConfigInput, Control};
use tc_engine::setup::{ConfigState, Coverage, SetupStages, config_state, new_state, resolve};
use tc_engine::{DiagnosticKind, Envs, PassEnv};

use common::{DATA, WITCH, Xml};

/// A Witch of `level` with the `<Skills>` children `skills` and `inputs` in her config set.
fn build(level: u8, skills: &str, inputs: &str) -> Build {
    let rest = format!(
        r#"<Skills><SkillSet id="1">{skills}</SkillSet></Skills><Config activeConfigSet="1"><ConfigSet id="1">{inputs}</ConfigSet></Config>"#
    );
    let spec = format!(r#"{WITCH} nodes="""#);
    let mut build = Xml {
        spec: &spec,
        rest: &rest,
        ..Xml::default()
    }
    .build();
    build.level = Level::new(level).unwrap();
    build
}

fn state_of(build: &Build) -> ConfigState {
    config_state(build, &DATA, DATA.oracle(), &mut RequestBudget::default()).unwrap()
}

fn state(level: u8, inputs: &str) -> ConfigState {
    state_of(&build(level, "", inputs))
}

fn number(state: &ConfigState, var: &str) -> Option<f64> {
    match state.placeholders.get(var) {
        Some(ConfigInput::Number(number)) => Some(*number),
        Some(other) => panic!("{var}: {other:?}"),
        None => None,
    }
}

/// `data.<table>` of the committed constants.
fn table(name: &str) -> &'static CanonValue {
    let CanonValue::Object(tables) = DATA.constants() else {
        panic!("constants are a table");
    };
    &tables[&CanonKey::Str(name.into())]
}

fn number_of(value: &CanonValue) -> f64 {
    let CanonValue::Number(number) = value else {
        panic!("{value:?}");
    };
    *number
}

/// `data.misc[key]`.
fn misc(key: &str) -> f64 {
    let CanonValue::Object(fields) = table("misc") else {
        panic!("misc is a table");
    };
    number_of(&fields[&CanonKey::Str(key.into())])
}

/// `data.<name>[level]`.
fn monster(name: &str, level: usize) -> f64 {
    let CanonValue::Array(entries) = table(name) else {
        panic!("{name} is a list");
    };
    number_of(&entries[level - 1])
}

/// `SkillType[name]`.
fn skill_type(name: &str) -> f64 {
    let CanonValue::Object(enums) = DATA.enums() else {
        panic!("enums are a table");
    };
    let CanonValue::Object(names) = &enums[&CanonKey::Str("SkillType".into())] else {
        panic!("SkillType is a table");
    };
    number_of(&names[&CanonKey::Str(name.into())])
}

#[test]
fn config_state_of_a_new_build_has_the_default_configs_placeholders() {
    let state = state(1, "");
    assert_eq!(number(&state, "enemyFireResist"), Some(50.0));
    let snapshot = &DATA.config_defaults().placeholders;
    assert!(snapshot.contains_key("enemyArmour"), "{snapshot:?}");
    for (var, value) in snapshot {
        assert_eq!(number(&state, var), Some(*value), "{var}");
    }
    assert!(state.unknown_placeholders.is_empty());
    assert_eq!(
        state.inputs.get("enemyIsBoss"),
        Some(&ConfigInput::Text("Pinnacle".into()))
    );
    assert_eq!(
        state.placeholders.get("conditionMoving"),
        Some(&ConfigInput::Boolean(false))
    );
    assert_eq!(
        state.placeholders.get("enemyIsBoss"),
        Some(&ConfigInput::Text("Pinnacle".into()))
    );
}

#[test]
fn config_state_boss_preset_scales_the_placeholders_with_the_character_level() {
    let state = state(50, r#"<Input name="enemyIsBoss" string="Boss"/>"#);
    let damage = (monster("monsterDamageTable", 50) * 1.5 * misc("stdBossDPSMult") + 0.5).floor();
    for (var, want) in [
        ("enemyLevel", 50.0),
        ("enemyLightningResist", 30.0),
        ("enemyChaosResist", 0.0),
        ("enemyArmour", monster("monsterArmourTable", 50)),
        ("enemyEvasion", monster("monsterEvasionTable", 50)),
        ("enemyFireDamage", damage),
        ("enemyChaosDamage", (damage / 2.5 + 0.5).floor()),
        ("enemyFirePen", 0.0),
        ("enemyPhysicalOverwhelm", 0.0),
        ("enemySpeed", 700.0),
    ] {
        assert_eq!(number(&state, var), Some(want), "{var}");
    }
    let none = state_of(&build(
        50,
        "",
        r#"<Input name="enemyIsBoss" string="None"/><Input name="enemyLevel" number="60"/>"#,
    ));
    assert_eq!(number(&none, "enemyLevel"), Some(50.0));
    assert_eq!(number(&none, "enemyColdResist"), Some(0.0));
    assert_eq!(
        number(&none, "enemyArmour"),
        Some(monster("monsterArmourTable", 60))
    );
}

#[test]
fn config_state_boss_preset_overrides_saved_placeholders() {
    let state = state(
        1,
        r#"<Placeholder name="enemyColdResist" number="12"/><Placeholder name="enemyDistance" number="40"/>"#,
    );
    assert_eq!(number(&state, "enemyColdResist"), Some(50.0));
    assert_eq!(number(&state, "enemyDistance"), Some(40.0));
}

#[test]
fn config_state_marks_placeholders_from_missing_boss_stats_unknown() {
    let state = state(1, r#"<Input name="enemyIsBoss" string="Uber"/>"#);
    let unknown: Vec<&str> = state.unknown_placeholders.iter().map(|v| &**v).collect();
    assert_eq!(unknown, ["enemyArmour", "enemyEvasion"]);
    assert_eq!(number(&state, "enemyArmour"), None);
    assert_eq!(number(&state, "enemyColdPen"), Some(misc("uberBossPen")));
}

#[test]
fn config_state_fractional_enemy_level_is_unknown_only_where_pob_reads_it() {
    let level = r#"<Input name="enemyLevel" number="50.5"/>"#;
    let pinnacle = state(1, level);
    assert!(pinnacle.unknown_placeholders.is_empty());
    assert_eq!(number(&pinnacle, "enemyFireDamage"), Some(965.0));
    let boss = state(
        1,
        &format!(r#"<Input name="enemyIsBoss" string="Boss"/>{level}"#),
    );
    let unknown: Vec<&str> = boss.unknown_placeholders.iter().map(|v| &**v).collect();
    assert_eq!(
        unknown,
        [
            "enemyArmour",
            "enemyChaosDamage",
            "enemyColdDamage",
            "enemyEvasion",
            "enemyFireDamage",
            "enemyLightningDamage",
            "enemyPhysicalDamage",
        ]
    );
}

#[test]
fn config_state_boss_skill_preset_marks_what_its_data_sets_unknown() {
    let state = state(
        1,
        r#"<Input name="presetBossSkills" string="Atziri Flameblast"/><Input name="enemyDamageType" string="Fire"/>"#,
    );
    let unknown: Vec<&str> = state.unknown_placeholders.iter().map(|v| &**v).collect();
    assert_eq!(
        unknown,
        [
            "enemyChaosDamage",
            "enemyColdDamage",
            "enemyColdPen",
            "enemyCritChance",
            "enemyFireDamage",
            "enemyFirePen",
            "enemyLightningDamage",
            "enemyLightningPen",
            "enemyPhysicalDamage",
            "enemyPhysicalOverwhelm",
            "enemySpeed",
        ]
    );
    assert_eq!(number(&state, "enemyFireDamage"), None);
    assert_eq!(number(&state, "enemyFireResist"), Some(50.0));
    let inputs: Vec<&str> = state.unknown_inputs.iter().map(|v| &**v).collect();
    assert_eq!(inputs, ["enemyDamageType"]);
    assert_eq!(state.inputs.get("enemyDamageType"), None);
    let none = self::state(1, r#"<Input name="presetBossSkills" string="None"/>"#);
    assert!(none.unknown_inputs.is_empty() && none.unknown_placeholders.is_empty());
}

#[test]
fn config_state_inputs_are_the_defaults_then_the_saved_inputs_after_load_renames() {
    let state = state(
        1,
        r#"<Input name="enemyIsBoss" string="Shaper"/><Input name="noSuchOption" number="3"/>"#,
    );
    assert_eq!(
        state.inputs.get("enemyIsBoss"),
        Some(&ConfigInput::Text("Pinnacle".into()))
    );
    assert_eq!(
        state.inputs.get("noSuchOption"),
        Some(&ConfigInput::Number(3.0))
    );
    assert_eq!(
        state.inputs.get("multiplierCurrentManaPercentage"),
        Some(&ConfigInput::Number(100.0))
    );
    assert_eq!(state.inputs.get("conditionMoving"), None);
}

#[test]
fn config_state_modelled_says_which_values_the_engine_applies() {
    let state = state(1, "");
    let text = |value: &str| ConfigInput::Text(value.into());
    let presets = Coverage::Partial(Some([text("None"), text("Boss"), text("Pinnacle")].into()));
    for (var, want) in [
        ("conditionMoving", Coverage::Full),
        ("resistancePenalty", Coverage::Full),
        ("questAct 1ClearfellBeira", Coverage::Full),
        ("enemyIsBoss", presets),
        (
            "presetBossSkills",
            Coverage::Partial(Some([text("None")].into())),
        ),
        ("enemyFireResist", Coverage::Partial(None)),
        ("repeatMode", Coverage::Partial(None)),
        ("conditionLowLife", Coverage::Partial(None)),
        ("conditionStationary", Coverage::Full),
        ("conditionHaveArborix", Coverage::Missing),
        ("enemyDamageType", Coverage::Missing),
        ("enemyLevel", Coverage::Partial(None)),
    ] {
        assert_eq!(state.modelled.get(var), Some(&want), "{var}");
    }
    let options = DATA
        .config_options()
        .iter()
        .filter_map(|entry| match entry {
            tc_data::ConfigEntry::Option(option) => Some(&*option.var),
            _ => None,
        });
    assert!(
        options
            .into_iter()
            .all(|var| state.modelled.contains_key(var))
    );
}

#[test]
fn config_state_lists_the_active_skills_types_once_each() {
    let fireball = r#"<Skill><Gem skillId="FireballPlayer"/></Skill>"#;
    let types = state_of(&build(1, &format!("{fireball}{fireball}"), "")).skill_types;
    let spell = SkillTypeId::from_pob(skill_type("Spell")).unwrap();
    assert!(types.contains(&spell), "{types:?}");
    assert!(types.windows(2).all(|pair| pair[0] < pair[1]));
    let attack = SkillTypeId::from_pob(skill_type("Attack")).unwrap();
    let unarmed = state(1, "").skill_types;
    assert!(unarmed.contains(&attack), "{unarmed:?}");
    assert!(!unarmed.contains(&spell), "{unarmed:?}");
}

/// Whether setup reports `config.options` for a build that saves `inputs`.
fn reported(inputs: &str) -> bool {
    let build = build(1, "", inputs);
    let mut budget = RequestBudget::default();
    let setup = resolve(&build, &DATA, &mut budget).unwrap();
    let stages = SetupStages::new(&build, &DATA, &setup, DATA.oracle());
    let schedule = stages.schedule(&mut budget).unwrap();
    let mut envs = Envs::new(new_state(&DATA, &mut budget).unwrap());
    schedule.run(&mut envs, &mut budget).unwrap();
    envs.get(PassEnv::Main)
        .diagnostics()
        .iter()
        .any(|diagnostic| {
            matches!(
                diagnostic.kind,
                DiagnosticKind::Unsupported {
                    mechanic: "config.options"
                }
            )
        })
}

fn saved(var: &str, value: &ConfigInput) -> String {
    let var = var
        .replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;");
    match value {
        ConfigInput::Number(number) => format!(r#"<Input name="{var}" number="{number}"/>"#),
        ConfigInput::Text(text) => format!(r#"<Input name="{var}" string="{text}"/>"#),
        ConfigInput::Boolean(flag) => format!(r#"<Input name="{var}" boolean="{flag}"/>"#),
    }
}

/// `modelled` agrees with `config.options` on a new build: a covered value is not reported, and
/// any other value but the default is.
#[test]
fn config_state_modelled_agrees_with_what_setup_reports() {
    let state = state(1, "");
    let mut disagree = Vec::new();
    for entry in DATA.config_options() {
        let tc_data::ConfigEntry::Option(option) = entry else {
            continue;
        };
        let values: Vec<ConfigInput> = match &option.control {
            Control::Check => vec![ConfigInput::Boolean(true)],
            Control::List { items, .. } => items.iter().map(|item| item.value.clone()).collect(),
            Control::Text { .. } => Vec::new(),
            _ => vec![ConfigInput::Number(1.0), ConfigInput::Number(83.0)],
        };
        let var = &*option.var;
        let coverage = &state.modelled[var];
        for value in values {
            let covered = match coverage {
                Coverage::Full => true,
                Coverage::Partial(Some(values)) => values.contains(&value),
                Coverage::Missing => state.inputs.get(var) == Some(&value),
                _ => continue,
            };
            if covered == reported(&saved(var, &value)) {
                disagree.push(format!("{var} = {value:?}: {coverage:?}"));
            }
        }
    }
    assert!(disagree.is_empty(), "{disagree:#?}");
}
