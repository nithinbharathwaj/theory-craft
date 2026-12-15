//! `tc_item::parse` computing an item's local stats: weapon and armour data from its base,
//! quality and local mods.

// Tests may unwrap (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used)]

use std::collections::BTreeMap;

use tc_core::model::{
    KeywordFlags, LuaTable, ModFlags, ModKind, ModName, ModValue, Modifier, TableKey, Tag, TagKind,
};
use tc_core::{ModSource, ParseResult, RequestBudget};
use tc_data::{ItemBase, ModScalability};
use tc_item::{BaseCatalog, HighPrecision, Item, ItemData, Limits, StatOrder};

const BASES: &str = r#"[
{"id":"Club1","name":"Wooden Club","req":{},"type":"One Hand Mace","quality":20,"weapon":{"AttackRateBase":1.45,"CritChanceBase":5,"PhysicalMax":10,"PhysicalMin":6,"Range":11}},
{"id":"Hood1","name":"Silk Hood","req":{},"type":"Helmet","quality":20,"armour":{"EnergyShield":15}},
{"id":"Hat1","name":"Iron Hat","req":{},"type":"Helmet","quality":20,"armour":{"Armour":100}},
{"id":"Shield1","name":"Tower Shield","req":{},"type":"Shield","quality":20,"armour":{"Armour":50,"BlockChance":25}}
]"#;

/// Answers each line of a table with one mod.
struct Table(BTreeMap<&'static str, Modifier>);

impl ModSource for Table {
    fn parse(
        &self,
        line: &str,
        _: &mut RequestBudget,
    ) -> Result<Option<ParseResult>, tc_core::Error> {
        Ok(self.0.get(line).map(|m| ParseResult {
            mods: Some(vec![m.clone()]),
            extra: None,
        }))
    }
}

fn modifier(name: &str, kind: ModKind, value: f64, flags: ModFlags) -> Modifier {
    Modifier {
        name: ModName::from_pob(name),
        kind,
        value: ModValue::Number(value),
        flags,
        keyword_flags: KeywordFlags::empty(),
        source: None,
        tags: Box::default(),
    }
}

fn inc(name: &str, value: f64) -> Modifier {
    modifier(name, ModKind::Inc, value, ModFlags::empty())
}

fn parse(base: &str, lines: &str, answers: Vec<(&'static str, Modifier)>) -> Item {
    let bases: Vec<ItemBase> = serde_json::from_str(BASES).unwrap();
    let rules = ModScalability::default();
    let data = ItemData {
        bases: BaseCatalog::new(&bases),
        scalability: &rules,
        precision: HighPrecision::default(),
        stat_order: StatOrder::default(),
    };
    let source = Table(answers.into_iter().collect());
    let text = format!("Rarity: Rare\nName\n{base}\nQuality: 20\nImplicits: 0\n{lines}");
    let budget = &mut RequestBudget::default();
    tc_item::parse(&text, &data, &source, &Limits::default(), budget).unwrap()
}

#[test]
fn a_weapon_scales_its_base_damage_by_local_mods_and_quality() {
    let speed = modifier("Speed", ModKind::Inc, 10.0, ModFlags::ATTACK);
    let item = parse(
        "Wooden Club",
        "50% increased Physical Damage\n10% increased Attack Speed\nAdds 2 to 4 Fire Damage",
        vec![
            ("50% increased Physical Damage", inc("PhysicalDamage", 50.0)),
            ("10% increased Attack Speed", speed),
            (
                "Adds 2 to 4 Fire Damage",
                modifier("FireMin", ModKind::Base, 2.0, ModFlags::empty()),
            ),
        ],
    );
    let weapon = item.weapon.unwrap();
    assert_eq!((weapon.attack_speed_inc, weapon.attack_rate), (10.0, 1.6));
    let physical = weapon.damage[0].unwrap();
    assert_eq!((physical.min, physical.max), (11.0, 18.0));
    assert!((physical.dps - 14.5 * 1.6).abs() < 1e-9);
    assert_eq!(weapon.damage[3], None);
    assert_eq!((weapon.crit_chance, weapon.range), (5.0, 11.0));
    assert!((weapon.total_dps - physical.dps).abs() < 1e-9);
    assert_eq!(item.armour, None);
}

#[test]
fn a_tagged_mod_is_not_local() {
    let mut global = inc("PhysicalDamage", 50.0);
    global.tags = Box::new([Tag {
        kind: TagKind::Global,
        global_limit: None,
        unscalable: false,
    }]);
    let item = parse(
        "Wooden Club",
        "50% increased Physical Damage",
        vec![("50% increased Physical Damage", global)],
    );
    let physical = item.weapon.unwrap().damage[0].unwrap();
    assert_eq!((physical.min, physical.max), (7.0, 12.0));
}

#[test]
fn armour_scales_its_defences_and_floors_its_block_chance() {
    let item = parse(
        "Iron Hat",
        "50% increased Armour",
        vec![("50% increased Armour", inc("Armour", 50.0))],
    );
    let armour = item.armour.unwrap();
    assert_eq!((armour.armour_base, armour.armour), (100.0, 180.0));
    assert_eq!((armour.evasion, armour.block_chance), (0.0, None));
    let shield = parse(
        "Tower Shield",
        "11% increased Block chance",
        vec![("11% increased Block chance", inc("BlockChance", 11.0))],
    );
    assert_eq!(shield.armour.unwrap().block_chance, Some(27.0));
}

#[test]
fn a_weapon_data_mod_without_a_value_takes_a_damage_type_away() {
    let mut table = LuaTable::new();
    table
        .insert(
            TableKey::Str("key".into()),
            ModValue::Str("PhysicalMin".into()),
        )
        .unwrap();
    let mut no_physical = modifier("WeaponData", ModKind::List, 0.0, ModFlags::empty());
    no_physical.value = ModValue::Table(table);
    let item = parse(
        "Wooden Club",
        "Adds 2 to 4 Fire Damage\nHas no Physical Damage",
        vec![
            (
                "Adds 2 to 4 Fire Damage",
                modifier("FireMin", ModKind::Base, 2.0, ModFlags::empty()),
            ),
            ("Has no Physical Damage", no_physical),
        ],
    );
    let weapon = item.weapon.unwrap();
    assert_eq!(weapon.damage[0], None);
    assert!(weapon.extra.is_empty());
    assert!((weapon.total_dps - 0.0).abs() < 1e-12);
}

#[test]
fn a_defence_rounds_as_pob_multiplies_it() {
    let item = parse(
        "Silk Hood",
        "125% increased Energy Shield",
        vec![("125% increased Energy Shield", inc("EnergyShield", 125.0))],
    );
    assert_eq!(item.armour.unwrap().energy_shield, 41.0);
}
