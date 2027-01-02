//! The config tab: which options apply for the saved inputs and placeholders, the boss preset's
//! enemy level, and what the engine reports it cannot apply. The goldens check the default
//! config byte for byte (`tc-crosscheck`'s `setup_mods` test).

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use tc_core::RequestBudget;
use tc_core::budget::BudgetLimits;
use tc_core::canon::{self, CanonKey, CanonValue};
use tc_engine::setup::{SetupStages, Setups, new_state, resolve};
use tc_engine::{ActorRef, DiagnosticKind, EnvSetup, Envs, State};

use common::{DATA, WITCH, Xml};

/// The main state after setup of a level-1 Witch whose config set holds `inputs`.
fn set_up(inputs: &str) -> Envs {
    let rest =
        format!(r##"<Config activeConfigSet="1"><ConfigSet id="1">{inputs}</ConfigSet></Config>"##);
    let spec = format!(r##"{WITCH} nodes="""##);
    let build = Xml {
        spec: &spec,
        rest: &rest,
        ..Xml::default()
    }
    .build();
    let mut budget = RequestBudget::new(BudgetLimits::default());
    let setup = resolve(&build, &DATA, DATA.oracle(), &mut budget).unwrap();
    let setups = Setups::new(setup, &mut budget).unwrap();
    let stages = SetupStages::new(&build, &DATA, &setups, DATA.oracle());
    let schedule = stages.schedule(&mut budget).unwrap();
    let mut envs = Envs::new(new_state(&DATA, EnvSetup::MAIN, &mut budget).unwrap());
    schedule.run(&mut envs, &mut budget).unwrap();
    envs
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

#[test]
fn config_enemy_level_follows_the_input_the_boss_preset_and_the_character() {
    let none = r##"<Input name="enemyIsBoss" string="None"/>"##;
    for (input, level) in [
        (String::new(), 82),
        (r##"<Input name="enemyLevel" number="50"/>"##.to_owned(), 50),
        (r##"<Input name="enemyLevel" number="90"/>"##.to_owned(), 85),
        (r##"<Input name="enemyLevel" number="-5"/>"##.to_owned(), 82),
        (none.to_owned(), 1),
        (
            format!(r##"{none}<Input name="enemyLevel" number="60"/>"##),
            60,
        ),
        (
            format!(r##"{none}<Placeholder name="enemyLevel" number="70"/>"##),
            1,
        ),
    ] {
        let envs = set_up(&input);
        let state = envs.main();
        let want = accuracy(monster_table("monsterAccuracyTable", level));
        assert_eq!(
            mods(state, ActorRef::Enemy, "Accuracy"),
            Some(want),
            "{input}"
        );
    }
}

#[test]
fn config_reports_options_and_inputs_it_cannot_apply() {
    let reported = [
        r##"<Input name="conditionMoving" boolean="true"/>"##,
        r##"<Input name="enemyIsBoss" string="Uber"/>"##,
        r##"<Input name="presetBossSkills" string="Uber Atziri"/>"##,
        r##"<Input name="multiplierCombo" string="x"/>"##,
        r##"<Input name="questAct 4Abandoned PrisonGoddess of Justice" string="10% increased Spirit"/>"##,
        r##"<Input name="enemyLevel" number="84"/>"##,
        r##"<Input name="enemyLevel" number="50.5"/>"##,
        r##"<Input name="enemySpeed" number="900"/>"##,
        r##"<Input name="noSuchOption" boolean="false"/>"##,
    ];
    for input in reported {
        let envs = set_up(input);
        let state = envs.main();
        assert_eq!(unsupported(state), ["config.options"], "{input}");
    }
    let read = [
        r##"<Input name="conditionMoving" boolean="false"/>"##,
        r##"<Input name="enemyIsBoss" string="None"/>"##,
        r##"<Input name="multiplierCombo" number="3"/>"##,
        r##"<Input name="overridePowerCharges" number="0"/>"##,
        r##"<Input name="enemyDistance" number="0"/>"##,
        r##"<Input name="enemyDistance" number="20"/>"##,
        r##"<Input name="enemyDistance" number="0"/><Placeholder name="enemyDistance" number="30"/>"##,
        r##"<Input name="enemyIsBoss" string="Pinnacle"/><Input name="enemyLevel" number="82"/>"##,
        r##"<Input name="resistancePenalty" number="-30"/>"##,
        r##"<Input name="ruthlessSupportMode" string="MAX"/>"##,
        r##"<Input name="EEIgnoreHitDamage" boolean="true"/>"##,
        r##"<Input name="ChanceToIgnoreEnemyPhysicalDamageReductionMode" string="MAX"/>"##,
        r##"<Input name="PvpScaling" boolean="true"/>"##,
        r##"<Input name="repeatMode" string="AVERAGE"/>"##,
        r##"<Input name="repeatMode" string="FINAL"/>"##,
        r##"<Input name="repeatMode" string="FINAL_DPS"/>"##,
        r##"<Input name="repeatMode" string="NONE"/>"##,
        r##"<Placeholder name="enemyLevel" number="1"/>"##,
    ];
    for input in read {
        let envs = set_up(input);
        let state = envs.main();
        assert_eq!(unsupported(state), Vec::<&str>::new(), "{input}");
    }
}

/// PoB 0.28.1 adds these options; where the data lacks them, neither side holds their mods.
#[test]
fn config_defaults_add_the_life_percentage_flame_scale_and_dark_whisper_mods_as_pob_does() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/crosscheck/golden/L4/empty-witch-l1/mods.json"
    );
    let golden: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let envs = set_up("");
    let state = envs.main();
    for name in [
        "Multiplier:CurrentLifePercentage",
        "Multiplier:SacrificialFlame",
        "Multiplier:LeviathanScale",
        "CurseEffect",
    ] {
        let ours = mods(state, ActorRef::Player, name).map_or(serde_json::Value::Null, |text| {
            serde_json::from_str(&text).unwrap()
        });
        assert_eq!(
            ours, golden["actors"]["player"]["layers"][0]["mods"][name],
            "{name}"
        );
    }
}
