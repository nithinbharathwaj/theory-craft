use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use serde_json::Value;
use tc_core::canon::{self, CanonValue};
use tc_data::{ConfigEntry, ConfigInput, ConfigOption, Control};

use super::rules::Effect;
use crate::ActorRef;
use crate::stages::setup::tables::Tables;
use crate::test_data::DATA;

const CORPUS: &str = "../../tests/crosscheck/golden/config/applies.jsonl";

const STILL_REPORTED: [&str; 33] = [
    "bannerPlanted",
    "bannerValour",
    "linkedToMinion",
    "buffOnslaught",
    "buffArcaneSurge",
    "buffUnholyMight",
    "buffChaoticMight",
    "overrideFortification",
    "buffAdrenaline",
    "buffAlchemistsGenius",
    "buffElusive",
    "overrideBuffElusive",
    "multiplierRage",
    "conditionOnConsecratedGround",
    "conditionOnChilledGround",
    "conditionBlinded",
    "conditionChilled",
    "conditionChilledEffect",
    "conditionSelfChill",
    "conditionCanBeCurseImmune",
    "conditionConvergence",
    "buffHerEmbrace",
    "conditionHaveArborix",
    "conditionHaveAugyre",
    "conditionHaveVulconus",
    "buffFanaticism",
    "multiplierArmourBreak",
    "decayInflictedPerSecond",
    "conditionEnemyAlwaysDecayed",
    "multiplierEnsnaredStackCount",
    "conditionEnemyCoveredInAsh",
    "conditionEnemyCoveredInFrost",
    "enemyMaxResist",
];

struct Record {
    id: String,
    key: String,
    value: Value,
    player: Vec<Value>,
    enemy: Vec<Value>,
}

impl Record {
    fn parse(line: &str) -> Self {
        let Value::Object(mut fields) = serde_json::from_str(line).unwrap() else {
            panic!("{line}");
        };
        let mut take = |name: &str| fields.remove(name).unwrap();
        let text = |value: Value| value.as_str().unwrap().to_owned();
        let list = |value: Value| match value {
            Value::Array(items) => items,
            other => panic!("{other}"),
        };
        Self {
            id: text(take("id")),
            key: text(take("key")),
            value: take("value"),
            player: list(take("player")),
            enemy: list(take("enemy")),
        }
    }
}

fn input(value: &Value) -> ConfigInput {
    match value {
        Value::Bool(flag) => ConfigInput::Boolean(*flag),
        Value::Number(number) => ConfigInput::Number(number.as_f64().unwrap()),
        Value::String(text) => ConfigInput::Text(text.as_str().into()),
        other => panic!("{other}"),
    }
}

fn options() -> BTreeMap<&'static str, &'static ConfigOption> {
    DATA.config_options()
        .iter()
        .filter_map(|entry| match entry {
            ConfigEntry::Option(option) => {
                let key = option.apply.as_ref()?.key.strip_prefix("configOption:")?;
                Some((key.strip_suffix("/apply")?, &**option))
            }
            _ => None,
        })
        .collect()
}

#[derive(Debug, Default, PartialEq, Eq)]
struct Tally {
    matched: usize,
    uncovered: usize,
    reported: usize,
}

#[test]
fn config_rules_add_the_mods_pob_applies_add() {
    let text = fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join(CORPUS)).unwrap();
    let (options, tables) = (options(), Tables::new(&DATA));
    let mut tally = Tally::default();
    let mut wrong = Vec::new();
    for line in text.lines() {
        let record = Record::parse(line);
        let option = options[&*record.key];
        let value = input(&record.value);
        let Some(Effect::Mods(rule)) = Effect::of(option) else {
            assert!(
                STILL_REPORTED.contains(&&*record.key),
                "{} has no rule",
                record.id
            );
            tally.reported += 1;
            continue;
        };
        assert!(
            !STILL_REPORTED.contains(&&*record.key),
            "{} has a rule",
            record.key
        );
        if !rule.covers(&value) {
            let legacy = matches!(value, ConfigInput::Boolean(_))
                && !matches!(option.control, Control::Check);
            assert!(
                legacy || record.key == "presetBossSkills",
                "{} is not covered",
                record.id
            );
            tally.uncovered += 1;
            continue;
        }
        let got = |side| -> Vec<Value> {
            let mods = rule.mods(side, &value, tables).unwrap();
            mods.iter()
                .map(|modifier| {
                    let text = canon::encode(&CanonValue::from(modifier));
                    serde_json::from_str(&text).unwrap()
                })
                .collect()
        };
        if got(ActorRef::Player) == record.player && got(ActorRef::Enemy) == record.enemy {
            tally.matched += 1;
        } else {
            wrong.push(record.id);
        }
    }
    assert_eq!(wrong, Vec::<String>::new());
    let want = Tally {
        matched: 1596,
        uncovered: 284,
        reported: 96,
    };
    assert_eq!(tally, want);
}
