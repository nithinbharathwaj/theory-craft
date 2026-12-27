//! The config stage's options: which apply for the saved inputs and placeholders, the mods they
//! add, the boss preset's enemy placeholders and level, and what the engine reports it cannot
//! apply. The goldens check the default config and the fixtures' options byte for byte
//! (`tc-crosscheck`'s `setup_mods` test).

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use tc_core::budget::BudgetLimits;
use tc_core::canon::{self, CanonKey, CanonValue};
use tc_core::model::Modifier;
use tc_core::{ModSource, ParseResult, RequestBudget};
use tc_engine::setup::{SetupStages, new_state, resolve};
use tc_engine::{ActorRef, DiagnosticKind, Envs, PassEnv, State};

use common::{DATA, WITCH, Xml};

/// The main state after setup of a level-1 Witch whose config set holds `inputs`.
fn set_up_with(inputs: &str, source: &dyn ModSource) -> Envs {
    set_up_skills("", inputs, source)
}

/// [`set_up_with`], with `skills` as the build's XML before the config.
fn set_up_skills(skills: &str, inputs: &str, source: &dyn ModSource) -> Envs {
    let rest = format!(
        r##"{skills}<Config activeConfigSet="1"><ConfigSet id="1">{inputs}</ConfigSet></Config>"##
    );
    let spec = format!(r##"{WITCH} nodes="""##);
    let mut build = Xml {
        spec: &spec,
        rest: &rest,
        ..Xml::default()
    }
    .build();
    build.main_socket_group = "1".parse().unwrap();
    let mut budget = RequestBudget::new(BudgetLimits::default());
    let setup = resolve(&build, &DATA, &mut budget).unwrap();
    let stages = SetupStages::new(&build, &DATA, &setup, source);
    let schedule = stages.schedule(&mut budget).unwrap();
    let mut envs = Envs::new(new_state(&DATA, &mut budget).unwrap());
    schedule.run(&mut envs, &mut budget).unwrap();
    envs
}

fn set_up(inputs: &str) -> Envs {
    set_up_with(inputs, DATA.oracle())
}

/// `actor`'s mods named `name`, in canon.
fn mods(state: &State, actor: ActorRef, name: &str) -> Option<String> {
    let snapshot = state.mods_snapshot(actor).unwrap();
    let field = |value: &CanonValue, key: &str| match value {
        CanonValue::Object(fields) => fields.get(&CanonKey::Str(key.into())).cloned(),
        other => panic!("{other:?}"),
    };
    let CanonValue::Array(layers) = field(&snapshot, "layers").unwrap() else {
        panic!("{snapshot:?}");
    };
    match field(&layers[0], "mods").unwrap() {
        CanonValue::Empty => None,
        mods => field(&mods, name).map(|list| canon::encode(&list)),
    }
}

fn unsupported(state: &State) -> Vec<&'static str> {
    state
        .diagnostics()
        .iter()
        .filter_map(|diagnostic| match diagnostic.kind {
            DiagnosticKind::Unsupported { mechanic } => Some(mechanic),
            _ => None,
        })
        .collect()
}

/// `data.<table>[level]` of the committed constants.
fn monster_table(table: &str, level: usize) -> f64 {
    let CanonValue::Object(tables) = DATA.constants() else {
        panic!("constants are a table");
    };
    let CanonValue::Array(entries) = &tables[&CanonKey::Str(table.into())] else {
        panic!("{table} is a list");
    };
    let CanonValue::Number(value) = entries[level - 1] else {
        panic!("{table}[{level}]");
    };
    value
}

fn accuracy(value: f64) -> String {
    format!(
        r##"[{{"flags":0,"keywordFlags":0,"name":"Accuracy","source":"Base","type":"BASE","value":{}}}]"##,
        canon::encode(&CanonValue::Number(value))
    )
}

fn touched(value: i32, stacks: u32) -> String {
    format!(
        r##"[{{"#1":{{"effectType":"Debuff","type":"GlobalEffect"}},"#2":{{"type":"Condition","var":"AffectedByGloriousMadness"}},"flags":0,"keywordFlags":0,"name":"FlaskEffect","source":"{stacks} Diluting Touch Stacks","type":"INC","value":{value}}}]"##
    )
}

const COMBAT: &str = r##""#1":{"type":"Condition","var":"Combat"},"##;

#[test]
fn config_options_add_their_mods_for_the_saved_value() {
    for (input, actor, name, want) in [
        (
            r##"<Input name="conditionMoving" boolean="true"/>"##,
            ActorRef::Player,
            "Condition:Moving",
            r##"[{"flags":0,"keywordFlags":0,"name":"Condition:Moving","source":"Config","type":"FLAG","value":true}]"##.to_owned(),
        ),
        (
            r##"<Input name="overridePowerCharges" number="2"/>"##,
            ActorRef::Player,
            "PowerCharges",
            format!(r##"[{{{COMBAT}"flags":0,"keywordFlags":0,"name":"PowerCharges","source":"Config","type":"OVERRIDE","value":2}}]"##),
        ),
        (
            r##"<Input name="multiplierCurrentManaPercentage" number="150"/>"##,
            ActorRef::Player,
            "Multiplier:CurrentManaPercentage",
            r##"[{"flags":0,"keywordFlags":0,"name":"Multiplier:CurrentManaPercentage","source":"Config","type":"BASE","value":100}]"##.to_owned(),
        ),
        (
            r##"<Input name="touchedDebuffsCount" number="3"/>"##,
            ActorRef::Player,
            "FlaskEffect",
            touched(-27, 3),
        ),
        (
            r##"<Input name="touchedDebuffsCount" number="12"/>"##,
            ActorRef::Player,
            "FlaskEffect",
            touched(-90, 10),
        ),
        (
            r##"<Input name="conditionEnemyFrozen" boolean="true"/>"##,
            ActorRef::Enemy,
            "Condition:Frozen",
            r##"[{"#1":{"type":"Condition","var":"Effective"},"flags":0,"keywordFlags":0,"name":"Condition:Frozen","source":"Config","type":"FLAG","value":true}]"##.to_owned(),
        ),
        (
            r##"<Input name="repeatMode" string="FINAL"/>"##,
            ActorRef::Player,
            "MinionModifier",
            r##"[{"flags":0,"keywordFlags":0,"name":"MinionModifier","type":"LIST","value":{"mod":{"flags":0,"keywordFlags":0,"name":"Condition:alwaysFinalRepeat","source":"Config","type":"FLAG","value":true}}}]"##.to_owned(),
        ),
        (
            r##"<Input name="SecondsSinceInevitableCrit" number="2"/>"##,
            ActorRef::Player,
            "Condition:CritRecently",
            format!(r##"[{{{COMBAT}"flags":0,"keywordFlags":0,"name":"Condition:CritRecently","source":"Config","type":"FLAG","value":true}}]"##),
        ),
    ] {
        let envs = set_up(input);
        let state = envs.get(PassEnv::Main);
        assert_eq!(mods(state, actor, name), Some(want), "{input}");
        let read_directly = input.contains("repeatMode");
        let want: &[&str] = if read_directly { &["config.options"] } else { &[] };
        assert_eq!(unsupported(state), want, "{input}");
    }
}

fn config_mod(name: &str, kind: &str, value: &str, tag: Option<&str>) -> String {
    let tag = tag.map_or(String::new(), |tag| {
        format!(r##""#1":{{"type":"Condition","var":"{tag}"}},"##)
    });
    format!(
        r##"{{{tag}"flags":0,"keywordFlags":0,"name":"{name}","source":"Config","type":"{kind}","value":{value}}}"##
    )
}

type Shaped<'a> = (&'a str, ActorRef, &'a [&'a str], Option<&'a str>);

/// Each option `(var, actor, names, tag)` set to `input(var)` adds one `kind` mod of `value`
/// per name to `actor`, and nothing is reported.
fn assert_shaped(input: fn(&str) -> String, kind: &str, value: &str, cases: &[Shaped<'_>]) {
    for &(var, actor, names, tag) in cases {
        let input = input(var);
        let envs = set_up(&input);
        let state = envs.get(PassEnv::Main);
        for name in names {
            let want = format!("[{}]", config_mod(name, kind, value, tag));
            assert_eq!(mods(state, actor, name), Some(want), "{input}");
        }
        assert_eq!(unsupported(state), Vec::<&str>::new(), "{input}");
    }
}

#[test]
fn config_shaped_check_options_add_a_flag_per_name() {
    let (player, enemy) = (ActorRef::Player, ActorRef::Enemy);
    let (combat, effective) = (Some("Combat"), Some("Effective"));
    let check = |var: &str| format!(r##"<Input name="{var}" boolean="true"/>"##);
    assert_shaped(
        check,
        "FLAG",
        "true",
        &[
            ("conditionFocused", player, &["Condition:Focused"], combat),
            (
                "conditionLowRunicWard",
                player,
                &["Condition:LowRunicWard", "Condition:MissingRunicWard"],
                None,
            ),
            (
                "conditionEnemyMoving",
                enemy,
                &["Condition:Moving"],
                effective,
            ),
            (
                "conditionBleedAggravated",
                enemy,
                &["Condition:BleedAggravated"],
                effective,
            ),
            (
                "conditionEnemyExitedPresenceRecently",
                enemy,
                &[
                    "Condition:ExitedPresenceRecently",
                    "Condition:EnteredPresenceRecently",
                ],
                effective,
            ),
            (
                "conditionAilmentConsumed",
                player,
                &["Condition:AilmentConsumed"],
                effective,
            ),
        ],
    );
}

#[test]
fn config_shaped_count_options_add_their_value_per_name() {
    let (player, enemy) = (ActorRef::Player, ActorRef::Enemy);
    let (combat, effective) = (Some("Combat"), Some("Effective"));
    let count = |var: &str| format!(r##"<Input name="{var}" number="3"/>"##);
    assert_shaped(
        count,
        "BASE",
        "3",
        &[
            (
                "unwillingOfferingPower",
                player,
                &["Multiplier:UnwillingOfferingPower"],
                None,
            ),
            ("multiplierRampage", player, &["Multiplier:Rampage"], combat),
            (
                "multiplierPoisonOnEnemy",
                enemy,
                &["Multiplier:PoisonStacks"],
                effective,
            ),
            ("skillChainCount", player, &["ChainCount"], effective),
        ],
    );
    let cases: &[Shaped<'_>] = &[("overrideCrabBarriers", player, &["CrabBarriers"], combat)];
    assert_shaped(count, "OVERRIDE", "3", cases);
}

fn number_input(var: &str, value: &str) -> String {
    format!(r##"<Input name="{var}" number="{value}"/>"##)
}

fn assert_adds(var: &str, value: &str, actor: ActorRef, name: &str, want: &str) {
    let input = number_input(var, value);
    let envs = set_up(&input);
    let state = envs.get(PassEnv::Main);
    assert_eq!(
        mods(state, actor, name),
        Some(format!("[{want}]")),
        "{input} {name}"
    );
    assert_eq!(unsupported(state), Vec::<&str>::new(), "{input}");
}

#[test]
fn config_options_scale_and_clamp_their_value() {
    let (player, enemy) = (ActorRef::Player, ActorRef::Enemy);
    let combat = Some("Combat");
    let stationary = "Multiplier:StationarySeconds";
    assert_adds(
        "conditionStationary",
        "5",
        player,
        stationary,
        &config_mod(stationary, "BASE", "5", None),
    );
    let flag = config_mod("Condition:Stationary", "FLAG", "true", None);
    assert_adds(
        "conditionStationary",
        "5",
        player,
        "Condition:Stationary",
        &flag,
    );
    assert_adds(
        "conditionStationary",
        "-3",
        player,
        stationary,
        &config_mod(stationary, "BASE", "0", None),
    );
    let envs = set_up(&number_input("conditionStationary", "-3"));
    assert_eq!(
        mods(envs.get(PassEnv::Main), player, "Condition:Stationary"),
        None
    );
    let after_first = "Multiplier:WhirlwindStageAfterFirst";
    for (value, want) in [("6", "3"), ("2", "1")] {
        let want = config_mod(after_first, "BASE", want, combat);
        assert_adds("whirlwindStages", value, player, after_first, &want);
    }
    let stages = "Multiplier:WhirlwindStages";
    assert_adds(
        "whirlwindStages",
        "6",
        player,
        stages,
        &config_mod(stages, "BASE", "4", combat),
    );
    let hoarfrost = config_mod("HoarfrostFreezeDuration", "INC", "40", Some("Effective"));
    assert_adds(
        "HoarfrostStacks",
        "2",
        enemy,
        "HoarfrostFreezeDuration",
        &hoarfrost,
    );
    let pvp = config_mod("PvpDamageMultiplier", "MORE", "50", None);
    assert_adds(
        "multiplierPvpDamage",
        "150",
        player,
        "PvpDamageMultiplier",
        &pvp,
    );
    let size = config_mod("EnemyRadius", "BASE", "3", None);
    let radius = config_mod("EnemyRadius", "OVERRIDE", "1", None);
    assert_adds(
        "enemyRadius",
        "0",
        player,
        "EnemyRadius",
        &format!("{size},{radius}"),
    );
}

#[test]
fn config_stationary_reads_a_saved_boolean_as_one_or_zero() {
    let player = ActorRef::Player;
    let saved = |flag: &str| format!(r##"<Input name="conditionStationary" boolean="{flag}"/>"##);
    let envs = set_up(&saved("true"));
    let state = envs.get(PassEnv::Main);
    let seconds = "Multiplier:StationarySeconds";
    let want = config_mod(seconds, "BASE", "1", None);
    assert_eq!(mods(state, player, seconds), Some(format!("[{want}]")));
    let flag = config_mod("Condition:Stationary", "FLAG", "true", None);
    assert_eq!(
        mods(state, player, "Condition:Stationary"),
        Some(format!("[{flag}]"))
    );
    let envs = set_up(&saved("false"));
    assert_eq!(mods(envs.get(PassEnv::Main), player, seconds), None);
}

#[test]
fn config_options_compare_their_value_for_flags() {
    let (player, enemy) = (ActorRef::Player, ActorRef::Enemy);
    let flag = |name: &str, value: &str| config_mod(name, "FLAG", value, Some("Combat"));
    let only_one = "Condition:OnlyOneNearbyEnemy";
    assert_adds(
        "multiplierNearbyEnemies",
        "1",
        player,
        only_one,
        &flag(only_one, "true"),
    );
    assert_adds(
        "multiplierNearbyEnemies",
        "2",
        player,
        only_one,
        &flag(only_one, "false"),
    );
    let rare = "multiplierNearbyRareOrUniqueEnemies";
    let at_most = "Condition:AtMostOneNearbyRareOrUniqueEnemy";
    assert_adds(rare, "0", player, at_most, &flag(at_most, "true"));
    let nearby = "Condition:NearbyRareOrUniqueEnemy";
    assert_adds(rare, "0", enemy, nearby, &flag(nearby, "false"));
    assert_adds(rare, "2", enemy, nearby, &flag(nearby, "true"));
    assert_adds(rare, "1", enemy, nearby, &flag(nearby, "true"));
    assert_adds(rare, "1", player, at_most, &flag(at_most, "true"));
    assert_adds(rare, "2", player, at_most, &flag(at_most, "false"));
}

#[test]
fn config_options_write_their_tags_as_pob_does() {
    let check = |var: &str| format!(r##"<Input name="{var}" boolean="true"/>"##);
    for (input, actor, name, want) in [
        (
            check("conditionInDodgeRoll"),
            ActorRef::Player,
            "Condition:InDodgeRoll",
            format!(r##"[{{{COMBAT}"#2":{{"neg":true,"type":"Condition","var":"CannotDodgeRoll"}},"flags":0,"keywordFlags":0,"name":"Condition:InDodgeRoll","source":"Config","type":"FLAG","value":true}}]"##),
        ),
        (
            check("buffVaalArcLuckyHits"),
            ActorRef::Player,
            "LuckyHits",
            r##"[{"#1":{"type":"Condition","var":"LuckyHits"},"flags":0,"keywordFlags":0,"name":"LuckyHits","source":"Base","type":"FLAG","value":true},{"#1":{"type":"Condition","varList":["Combat","CanBeLucky"]},"#2":{"includeTransfigured":true,"skillName":"Arc","type":"SkillName"},"flags":0,"keywordFlags":0,"name":"LuckyHits","source":"Config","type":"FLAG","value":true}]"##.to_owned(),
        ),
    ] {
        let envs = set_up(&input);
        let state = envs.get(PassEnv::Main);
        assert_eq!(mods(state, actor, name), Some(want), "{input}");
        assert_eq!(unsupported(state), Vec::<&str>::new(), "{input}");
    }
    let corroded = r##"{"#1":{"type":"Multiplier","var":"CorrosionStack"},"#2":{"actor":"enemy","type":"ActorCondition","var":"CanCorrode"},"flags":0,"keywordFlags":0,"name":"Armour","source":"Corrosion","type":"BASE","value":-5000}"##;
    let envs = set_up(&number_input("multiplierCorrosionStackCount", "2"));
    let armour = mods(envs.get(PassEnv::Main), ActorRef::Enemy, "Armour").unwrap();
    assert!(armour.starts_with(&format!("[{corroded},")), "{armour}");
}

fn list_mod(name: &str, source: Option<&str>, tag: &str, value: &str) -> String {
    let source = source.map_or(String::new(), |source| format!(r##""source":"{source}","##));
    format!(
        r##"{{{tag}"flags":0,"keywordFlags":0,"name":"{name}",{source}"type":"LIST","value":{value}}}"##
    )
}

#[test]
fn config_options_add_skill_data_and_nested_mods() {
    let skill = |name: &str, transfigured: bool| {
        let extra = if transfigured {
            r##""includeTransfigured":true,"##
        } else {
            ""
        };
        format!(r##""#1":{{{extra}"skillName":"{name}","type":"SkillName"}},"##)
    };
    let nested = |body: &str| format!(r##"{{"mod":{{{body}}}}}"##);
    let power = format!(
        r##"{COMBAT}"flags":0,"keywordFlags":0,"name":"PowerCharges","source":"Config","type":"OVERRIDE","value":3"##
    );
    let onslaught = format!(
        r##"{COMBAT}"flags":0,"keywordFlags":0,"name":"Condition:Onslaught","source":"Config","type":"FLAG","value":true"##
    );
    let web = r##""flags":0,"keywordFlags":0,"name":"Multiplier:SpiderWebApplyStack","type":"BASE","value":3"##;
    let config = Some("Config");
    for (input, name, want) in [
        (
            number_input("detonateDeadCorpseLife", "5000"),
            "SkillData",
            list_mod(
                "SkillData",
                config,
                "",
                r##"{"key":"corpseLife","value":5000}"##,
            ),
        ),
        (
            number_input("manabondMissingUnreservedManaPercentage", "150"),
            "SkillData",
            list_mod(
                "SkillData",
                config,
                &skill("Manabond", false),
                r##"{"key":"ManabondMissingUnreservedManaPercentage","value":100}"##,
            ),
        ),
        (
            r##"<Input name="raiseSpectreEnableSlashingHorrorEnrage" boolean="true"/>"##.to_owned(),
            "SkillData",
            list_mod(
                "SkillData",
                config,
                r##""#1":{"skillId":"AzmeriDualStrikeDemonFireEnrage","type":"SkillId"},"##,
                r##"{"key":"enable","value":false}"##,
            ),
        ),
        (
            number_input("minionsOverridePowerCharges", "3"),
            "MinionModifier",
            list_mod("MinionModifier", config, "", &nested(&power)),
        ),
        (
            r##"<Input name="minionBuffOnslaught" boolean="true"/>"##.to_owned(),
            "MinionModifier",
            list_mod("MinionModifier", None, "", &nested(&onslaught)),
        ),
        (
            number_input("aspectOfTheSpiderWebStacks", "3"),
            "ExtraSkillMod",
            list_mod(
                "ExtraSkillMod",
                config,
                &skill("Aspect of the Spider", false),
                &nested(web),
            ),
        ),
    ] {
        let envs = set_up(&input);
        let state = envs.get(PassEnv::Main);
        let got = mods(state, ActorRef::Player, name).unwrap();
        assert!(got.contains(&want), "{input}: {got}");
        assert_eq!(unsupported(state), Vec::<&str>::new(), "{input}");
    }
}

#[test]
fn config_list_options_add_the_mods_of_the_chosen_item() {
    let text = |var: &str, value: &str| format!(r##"<Input name="{var}" string="{value}"/>"##);
    let flag =
        |name: &str, tag: Option<&str>| format!("[{}]", config_mod(name, "FLAG", "true", tag));
    let combat = Some("Combat");
    let player = ActorRef::Player;
    for (input, present, absent) in [
        (
            text("buffConflux", "ALL"),
            &[
                "Condition:ChillingConflux",
                "Condition:ShockingConflux",
                "Condition:IgnitingConflux",
            ][..],
            &[][..],
        ),
        (
            text("buffConflux", "CHILLING"),
            &["Condition:ChillingConflux"][..],
            &["Condition:ShockingConflux", "Condition:IgnitingConflux"][..],
        ),
    ] {
        let envs = set_up(&input);
        let state = envs.get(PassEnv::Main);
        for name in present {
            assert_eq!(
                mods(state, player, name),
                Some(flag(name, combat)),
                "{input}"
            );
        }
        for name in absent {
            assert_eq!(mods(state, player, name), None, "{input}");
        }
    }
    let envs = set_up(&text("highestDamageType", "Fire"));
    let state = envs.get(PassEnv::Main);
    for name in [
        "Condition:FireIsHighestDamageType",
        "IsHighestDamageTypeOVERRIDE",
    ] {
        assert_eq!(mods(state, player, name), Some(flag(name, None)), "{name}");
    }
    let envs = set_up(&text("highestDamageType", "NONE"));
    let state = envs.get(PassEnv::Main);
    assert_eq!(mods(state, player, "IsHighestDamageTypeOVERRIDE"), None);
    assert_eq!(unsupported(state), Vec::<&str>::new());
    let envs = set_up(&text("conditionUnravelling", "Cold"));
    let unravel = mods(envs.get(PassEnv::Main), player, "Condition:ColdUnravel");
    assert_eq!(unravel, Some(flag("Condition:ColdUnravel", None)));
    let envs = set_up(&text("deliriousPercentage", "40Percent"));
    let state = envs.get(PassEnv::Main);
    let taken = r##"{"flags":0,"keywordFlags":0,"name":"DamageTaken","source":"40% Delirious","type":"MORE","value":-32}]"##;
    let got = mods(state, ActorRef::Enemy, "DamageTaken").unwrap();
    assert!(got.ends_with(taken), "{got}");
}

#[test]
fn config_options_that_do_not_apply_add_nothing() {
    for (input, actor, name) in [
        (
            r##"<Input name="conditionMoving" boolean="false"/>"##,
            ActorRef::Player,
            "Condition:Moving",
        ),
        (
            r##"<Input name="overridePowerCharges" number="0"/>"##,
            ActorRef::Player,
            "PowerCharges",
        ),
        ("", ActorRef::Player, "Condition:CritRecently"),
        (
            r##"<Input name="repeatMode" string="NONE"/>"##,
            ActorRef::Player,
            "MinionModifier",
        ),
    ] {
        let envs = set_up(input);
        assert_eq!(mods(envs.get(PassEnv::Main), actor, name), None, "{input}");
    }
}

#[test]
fn config_count_at_zero_takes_its_placeholder_and_count_allow_zero_applies_zero() {
    let distance = |value: u32| {
        format!(
            r##"[{{"#1":{{"type":"Condition","var":"Effective"}},"flags":0,"keywordFlags":0,"name":"Multiplier:enemyDistance","source":"Config","type":"BASE","value":{value}}}]"##
        )
    };
    for (input, want) in [
        (
            r##"<Input name="enemyDistance" number="0"/>"##,
            distance(20),
        ),
        (
            r##"<Input name="enemyDistance" number="0"/><Placeholder name="enemyDistance" number="30"/>"##,
            distance(30),
        ),
        (
            r##"<Input name="enemyDistance" number="45"/>"##,
            distance(45),
        ),
    ] {
        let envs = set_up(input);
        let state = envs.get(PassEnv::Main);
        assert_eq!(
            mods(state, ActorRef::Player, "Multiplier:enemyDistance"),
            Some(want),
            "{input}"
        );
    }
    let envs = set_up(
        r##"<Input name="enemyIsBoss" string="None"/><Input name="enemyFireResist" number="0"/>"##,
    );
    let fire = r##"[{"flags":0,"keywordFlags":0,"name":"FireResist","source":"EnemyConfig","type":"BASE","value":0}]"##;
    assert_eq!(
        mods(envs.get(PassEnv::Main), ActorRef::Enemy, "FireResist"),
        Some(fire.to_owned())
    );
}

#[test]
fn config_boss_preset_sets_the_enemy_level_resists_and_defences() {
    let none = r##"<Input name="enemyIsBoss" string="None"/>"##;
    for (input, level) in [
        (none.to_owned(), 1),
        (
            format!(r##"{none}<Input name="enemyLevel" number="60"/>"##),
            60,
        ),
        (
            format!(r##"{none}<Input name="enemyLevel" number="90"/>"##),
            85,
        ),
        (
            format!(r##"{none}<Placeholder name="enemyLevel" number="70"/>"##),
            1,
        ),
        (String::new(), 82),
        (r##"<Input name="enemyLevel" number="50"/>"##.to_owned(), 50),
        (r##"<Input name="enemyLevel" number="-5"/>"##.to_owned(), 82),
    ] {
        let envs = set_up(&input);
        let state = envs.get(PassEnv::Main);
        let want = accuracy(monster_table("monsterAccuracyTable", level));
        assert_eq!(
            mods(state, ActorRef::Enemy, "Accuracy"),
            Some(want),
            "{input}"
        );
        assert_eq!(unsupported(state), Vec::<&str>::new(), "{input}");
    }
    let envs = set_up(none);
    let state = envs.get(PassEnv::Main);
    for resist in ["LightningResist", "ColdResist", "FireResist", "ChaosResist"] {
        assert_eq!(mods(state, ActorRef::Enemy, resist), None, "{resist}");
    }
    let armour = monster_table("monsterArmourTable", 1);
    let want = format!(
        r##"[{{"flags":0,"keywordFlags":0,"name":"Armour","source":"Config","type":"BASE","value":{}}}]"##,
        canon::encode(&CanonValue::Number(armour))
    );
    assert_eq!(mods(state, ActorRef::Enemy, "Armour"), Some(want));
    let envs = set_up(r##"<Input name="enemyIsBoss" string="Boss"/>"##);
    let state = envs.get(PassEnv::Main);
    let resist = |name: &str, value: u32| {
        format!(
            r##"[{{"flags":0,"keywordFlags":0,"name":"{name}","source":"EnemyConfig","type":"BASE","value":{value}}}]"##
        )
    };
    assert_eq!(
        mods(state, ActorRef::Enemy, "ColdResist"),
        Some(resist("ColdResist", 30))
    );
    assert_eq!(
        mods(state, ActorRef::Enemy, "ChaosResist"),
        Some(resist("ChaosResist", 0))
    );
    assert_eq!(mods(state, ActorRef::Enemy, "Condition:PinnacleBoss"), None);
}

#[test]
fn config_reports_options_and_inputs_it_cannot_apply() {
    let reported = [
        r##"<Input name="conditionHaveArborix" boolean="true"/>"##,
        r##"<Input name="enemyMaxResist" boolean="true"/>"##,
        r##"<Input name="enemySpeed" number="900"/>"##,
        r##"<Input name="enemyIsBoss" string="Uber"/>"##,
        r##"<Input name="enemyLevel" number="84"/>"##,
        r##"<Input name="enemyLevel" number="50.5"/>"##,
        r##"<Input name="presetBossSkills" string="Atziri Flameblast"/>"##,
        r##"<Input name="elementalConfluxElement" number="7"/>"##,
        r##"<Input name="multiplierCombo" string="x"/>"##,
        r##"<Input name="multiplierRampage" string="x"/>"##,
        r##"<Input name="highestDamageType" string="Arcane"/>"##,
        r##"<Input name="buffOnslaught" boolean="true"/>"##,
        r##"<Input name="noSuchOption" boolean="false"/>"##,
        r##"<Input name="conditionLowEnergyShield" boolean="true"/>"##,
        r##"<Input name="conditionLowLife" boolean="true"/>"##,
        r##"<Input name="enemyFireResist" number="76"/>"##,
        r##"<Input name="enemyDistance" string="far"/>"##,
        r##"<Input name="enemyDistance" boolean="true"/>"##,
        r##"<Input name="detonateDeadCorpseLife" boolean="true"/>"##,
        r##"<Input name="enemyCritChance" number="10"/>"##,
    ];
    for input in reported {
        let envs = set_up(input);
        assert_eq!(
            unsupported(envs.get(PassEnv::Main)),
            ["config.options"],
            "{input}"
        );
    }
    let read = [
        "",
        r##"<Input name="conditionLowEnergyShield" boolean="false"/>"##,
        r##"<Input name="enemyFireResist" number="75"/>"##,
        r##"<Input name="enemyIsBoss" string="None"/>"##,
        r##"<Input name="resistancePenalty" number="-30"/>"##,
        r##"<Input name="enemyDistance" number="1005"/>"##,
        r##"<Input name="enemyDistance" boolean="false"/>"##,
        r##"<Input name="conditionStationary" boolean="true"/>"##,
        r##"<Input name="conditionStationary" boolean="false"/>"##,
        r##"<Placeholder name="enemyLevel" number="1"/>"##,
        r##"<Input name="enemyIsBoss" string="Pinnacle"/><Input name="enemyLevel" number="82"/>"##,
    ];
    for input in read {
        let envs = set_up(input);
        assert_eq!(
            unsupported(envs.get(PassEnv::Main)),
            Vec::<&str>::new(),
            "{input}"
        );
    }
}

/// A mod source that knows one line.
struct Life;

impl ModSource for Life {
    fn parse(
        &self,
        line: &str,
        _: &mut RequestBudget,
    ) -> Result<Option<ParseResult>, tc_core::Error> {
        let life = r##"{"flags":0,"keywordFlags":0,"name":"Life","type":"BASE","value":1}"##;
        let life = Modifier::try_from(&canon::decode(life.as_bytes()).unwrap()).unwrap();
        Ok((line == "life").then(|| ParseResult {
            mods: Some(vec![life]),
            extra: None,
        }))
    }
}

#[test]
fn config_quest_rewards_add_their_mods_with_the_quest_as_source() {
    let source = |state: &State| mods(state, ActorRef::Player, "Life").unwrap_or_default();
    let envs = set_up("");
    assert!(source(envs.get(PassEnv::Main)).contains(r##""source":"Quest:Act 1: Ogham Manor""##));
    let skipped = r##"<Input name="questAct 1Ogham ManorCandlemass" boolean="false"/>"##;
    let envs = set_up(skipped);
    assert!(!source(envs.get(PassEnv::Main)).contains("Ogham Manor"));
    let choice = |text: &str| {
        format!(r##"<Input name="questAct 4Halls Of The DeadTawhoa's Test" string="{text}"/>"##)
    };
    let envs = set_up_with(&choice("^7life?"), &Life);
    let state = envs.get(PassEnv::Main);
    assert!(
        source(state)
            .contains(r##""source":"Quest:Act 4: Halls Of The Dead","type":"BASE","value":1"##)
    );
    assert_eq!(unsupported(state), Vec::<&str>::new());
    let envs = set_up_with(&choice("unknown"), &Life);
    assert_eq!(unsupported(envs.get(PassEnv::Main)), ["config.options"]);
}

/// A mod source that knows one line: one maximum stage of Punch and of Fireball, each ramping
/// from 1 at distance 0 to 0 at 64.
struct Ramp;

impl ModSource for Ramp {
    fn parse(
        &self,
        line: &str,
        _: &mut RequestBudget,
    ) -> Result<Option<ParseResult>, tc_core::Error> {
        let ramp = |skill: &str| {
            let json = format!(
                r##"{{"#1":{{"ramp":[[0,1],[64,0]],"type":"DistanceRamp"}},"flags":0,"keywordFlags":0,"name":"Multiplier:{skill}MaxStages","type":"BASE","value":1}}"##
            );
            Modifier::try_from(&canon::decode(json.as_bytes()).unwrap()).unwrap()
        };
        Ok((line == "ramp").then(|| ParseResult {
            mods: Some(vec![ramp("Punch"), ramp("Fireball")]),
            extra: None,
        }))
    }
}

#[test]
fn config_distance_reaches_the_skill_cfg_of_the_main_and_default_skills() {
    let skills = r##"<Skills><SkillSet id="1"><Skill><Gem skillId="FireballPlayer" level="1"/></Skill></SkillSet></Skills>"##;
    let quest = r##"<Input name="questAct 4Halls Of The DeadTawhoa's Test" string="ramp"/>"##;
    let stage = |state: &State, skill: &tc_engine::ActiveSkill, name: &str| {
        let list = state.skill_mods(&skill.mod_list).unwrap();
        let name = format!("Multiplier:{name}Stage");
        let mut found = list.iter().map(|m| canon::encode(&CanonValue::from(m)));
        found.find(|text| text.contains(&format!(r##""name":"{name}""##)))
    };
    let want = |value: &str, name: &str| {
        format!(
            r##"{{"flags":0,"keywordFlags":0,"name":"Multiplier:{name}Stage","source":"Base","type":"BASE","value":{value}}}"##
        )
    };
    for (distance, value) in [
        ("", Some("0.6875")),
        (
            r##"<Placeholder name="enemyDistance" number="32"/>"##,
            Some("0.5"),
        ),
        (
            r##"<Input name="enemyDistance" number="48"/>"##,
            Some("0.25"),
        ),
        (r##"<Input name="enemyDistance" string="far"/>"##, None),
    ] {
        let inputs = format!("{quest}{distance}");
        let envs = set_up_skills(skills, &inputs, &Ramp);
        let state = envs.get(PassEnv::Main);
        let want = |name| value.map(|value| want(value, name));
        let fireball = &state.effects()[0].skill;
        assert_eq!(
            stage(state, fireball, "Fireball"),
            want("Fireball"),
            "{distance}"
        );
        let envs = set_up_with(&inputs, &Ramp);
        let state = envs.get(PassEnv::Main);
        let punch = state.default_skill().unwrap();
        assert_eq!(stage(state, punch, "Punch"), want("Punch"), "{distance}");
    }
}
