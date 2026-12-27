//! The config tab's state for the config screen: the effective inputs, the placeholders after the
//! boss preset, how much of each option the engine applies, and the active skills' types.

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use tc_build::{Build, Level};
use tc_core::RequestBudget;
use tc_core::canon::{CanonKey, CanonValue};
use tc_core::model::SkillTypeId;
use tc_data::ConfigInput;
use tc_engine::setup::{ConfigState, Coverage, config_state};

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
    let fractional = state_of(&build(1, "", r#"<Input name="enemyLevel" number="50.5"/>"#));
    assert!(
        fractional
            .unknown_placeholders
            .iter()
            .any(|var| &**var == "enemyChaosDamage")
    );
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
        ("conditionStationary", Coverage::Missing),
        ("enemyDamageType", Coverage::Missing),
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
    let CanonValue::Object(enums) = DATA.enums() else {
        panic!("enums are a table");
    };
    let CanonValue::Object(names) = &enums[&CanonKey::Str("SkillType".into())] else {
        panic!("SkillType is a table");
    };
    let CanonValue::Number(spell) = names[&CanonKey::Str("Spell".into())] else {
        panic!("SkillType.Spell");
    };
    let spell = SkillTypeId::from_pob(spell).unwrap();
    assert!(types.contains(&spell), "{types:?}");
    assert!(types.windows(2).all(|pair| pair[0] < pair[1]));
    assert!(state(1, "").skill_types.is_empty());
}
