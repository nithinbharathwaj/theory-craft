//! `tc_item::parse` computing an item's local stats: weapon and armour data from its base,
//! quality and local mods.

// Tests may unwrap (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used)]

use std::collections::BTreeMap;

use tc_core::model::{
    Fallback, KeywordFlags, LuaTable, ModFlags, ModKind, ModName, ModValue, Modifier, RawTag,
    TableKey, Tag, TagKind,
};
use tc_core::{ModSource, ParseResult, RequestBudget};
use tc_data::{ItemBase, ModScalability, Rune};
use tc_item::{
    AffixCatalog, ArmourData, BaseCatalog, Defence, HighPrecision, Item, ItemData, Limits,
    StatOrder, WeaponDamage, WeaponData,
};

const BASES: &str = r#"[
{"id":"Club1","name":"Wooden Club","req":{},"type":"One Hand Mace","quality":20,"weapon":{"AttackRateBase":1.45,"CritChanceBase":5,"PhysicalMax":10,"PhysicalMin":6,"Range":11}},
{"id":"Hood1","name":"Silk Hood","req":{},"type":"Helmet","quality":20,"armour":{"EnergyShield":15}},
{"id":"Hat1","name":"Iron Hat","req":{},"type":"Helmet","quality":20,"armour":{"Armour":100}},
{"id":"Bow1","name":"Light Crossbow","req":{},"type":"Crossbow","quality":20,"weapon":{"AttackRateBase":1.6,"CritChanceBase":5,"PhysicalMax":10,"PhysicalMin":6,"Range":120,"ReloadTimeBase":0.8}},
{"id":"Shield1","name":"Tower Shield","req":{},"type":"Shield","quality":20,"armour":{"Armour":50,"BlockChance":25}},
{"id":"FourGlovesDexIntAscendancy","name":"Fists of Stone","req":{},"type":"Gloves","quality":20,"armour":{}},
{"id":"FourGlovesDexIntAscendancyVerisium","name":"Runeforged Fists of Stone","req":{},"type":"Gloves","quality":20,"armour":{}}
]"#;

const RUNES: &str = r##"[
{"name":"Plate Rune","slots":{"helmet":{"#1":"20% increased Armour","bonded":{"#1":"40% increased Armour"},"type":"Rune"}}},
{"name":"Armour Core","slots":{"helmet":{"#1":"30% increased Armour","type":"SoulCore"}}},
{"name":"Bastion Core","slots":{"helmet":{"#1":"10% increased Armour","type":"SoulCore"}}},
{"name":"Twin Core","slots":{"helmet":{"#1":"twin line","bonded":{"#1":"20% increased Armour"},"type":"SoulCore"}}},
{"name":"Ward Rune","slots":{"helmet":{"#1":"ward line","bonded":{"#1":"40% increased Armour"},"type":"Rune"}}}
]"##;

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
        hidden_tags: Default::default(),
        source_slot: None,
    }
}

fn inc(name: &str, value: f64) -> Modifier {
    modifier(name, ModKind::Inc, value, ModFlags::empty())
}

fn parse(base: &str, lines: &str, answers: Vec<(&'static str, Modifier)>) -> Item {
    let bases: Vec<ItemBase> = serde_json::from_str(BASES).unwrap();
    let runes: Vec<Rune> = serde_json::from_str(RUNES).unwrap();
    let rules = ModScalability::default();
    let data = ItemData {
        bases: BaseCatalog::new(&bases),
        scalability: &rules,
        precision: HighPrecision::default(),
        stat_order: StatOrder::default(),
        affixes: AffixCatalog::default(),
        runes: tc_item::RuneCatalog::new(&runes),
        displays: &[],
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
    assert_eq!(
        (weapon.attack_speed_inc, weapon.attack_rate),
        (Some(10.0), Some(1.6))
    );
    let physical = weapon.damage[0];
    assert_eq!((physical.min, physical.max), (Some(11.0), Some(18.0)));
    let dps = physical.dps.unwrap();
    assert!((dps - 14.5 * 1.6).abs() < 1e-9);
    assert_eq!(weapon.damage[3], WeaponDamage::default());
    assert_eq!(weapon.elemental_dps, None);
    assert_eq!((weapon.crit_chance, weapon.range), (Some(5.0), Some(11.0)));
    assert!((weapon.total_dps - dps).abs() < 1e-9);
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
    let physical = item.weapon.unwrap().damage[0];
    assert_eq!((physical.min, physical.max), (Some(7.0), Some(12.0)));
}

#[test]
fn armour_scales_its_defences_and_floors_its_block_chance() {
    let item = parse(
        "Iron Hat",
        "50% increased Armour",
        vec![("50% increased Armour", inc("Armour", 50.0))],
    );
    let armour = item.armour.unwrap();
    assert_eq!(
        (armour.armour_base, armour.armour),
        (Some(100.0), Some(180.0))
    );
    assert_eq!((armour.evasion, armour.block_chance), (Some(0.0), None));
    assert_eq!(
        armour.ward_per_level.map(f64::to_bits),
        Some(0.0_f64.to_bits())
    );
    let shield = parse(
        "Tower Shield",
        "11% increased Block chance",
        vec![("11% increased Block chance", inc("BlockChance", 11.0))],
    );
    assert_eq!(shield.armour.unwrap().block_chance, Some(27.0));
}

/// A `{key, value}` mod named `name`; no value when `value` is `None`.
fn data_mod(name: &str, key: &str, value: Option<f64>) -> Modifier {
    let mut table = LuaTable::new();
    table
        .insert(TableKey::Str("key".into()), ModValue::Str(key.into()))
        .unwrap();
    if let Some(value) = value {
        table
            .insert(TableKey::Str("value".into()), ModValue::Number(value))
            .unwrap();
    }
    let mut data = modifier(name, ModKind::List, 0.0, ModFlags::empty());
    data.value = ModValue::Table(table);
    data
}

#[test]
fn a_weapon_data_mod_without_a_value_clears_only_its_key() {
    let item = parse(
        "Wooden Club",
        "No Physical Minimum",
        vec![(
            "No Physical Minimum",
            data_mod("WeaponData", "PhysicalMin", None),
        )],
    );
    let weapon = item.weapon.unwrap();
    let physical = weapon.damage[0];
    assert_eq!((physical.min, physical.max), (None, Some(12.0)));
    let dps = physical.dps.unwrap();
    assert!((weapon.total_dps - dps).abs() < 1e-12 && dps > 0.0);
    assert!(weapon.extra.is_empty());
}

#[test]
fn data_mods_override_typed_stats_and_keep_other_keys() {
    let item = parse(
        "Wooden Club",
        "Crits Always\nDual Wields",
        vec![
            (
                "Crits Always",
                data_mod("WeaponData", "CritChance", Some(100.0)),
            ),
            (
                "Dual Wields",
                data_mod("WeaponData", "countsAsDualWielding", Some(1.0)),
            ),
        ],
    );
    let weapon = item.weapon.unwrap();
    assert_eq!(weapon.crit_chance, Some(100.0));
    let kept: Vec<&str> = weapon.extra.keys().map(|k| &**k).collect();
    assert_eq!(kept, ["countsAsDualWielding"]);
    let shield = parse(
        "Tower Shield",
        "No Block",
        vec![("No Block", data_mod("ArmourData", "BlockChance", Some(0.0)))],
    );
    let armour = shield.armour.unwrap();
    assert_eq!(armour.block_chance, Some(0.0));
    assert!(armour.extra.is_empty());
}

#[test]
fn a_weapon_without_damage_sums_to_positive_zero() {
    let item = parse(
        "Wooden Club",
        "No Physical",
        vec![("No Physical", data_mod("WeaponData", "PhysicalDPS", None))],
    );
    let weapon = item.weapon.unwrap();
    assert_eq!(weapon.total_dps.to_bits(), 0.0_f64.to_bits());
}

#[test]
fn a_defence_rounds_as_pob_multiplies_it() {
    let item = parse(
        "Silk Hood",
        "125% increased Energy Shield",
        vec![("125% increased Energy Shield", inc("EnergyShield", 125.0))],
    );
    assert_eq!(item.armour.unwrap().energy_shield, Some(40.0));
    let answers = vec![
        ("a", base("Evasion", 5.0)),
        ("b", inc("Evasion", 125.0)),
        ("c", base("Ward", 5.0)),
        ("d", inc("Ward", 125.0)),
    ];
    let armour = parse("Fists of Stone", "a\nb\nc\nd", answers)
        .armour
        .unwrap();
    assert_eq!((armour.evasion, armour.ward), (Some(13.0), Some(13.0)));
    let answers = vec![("a", base("Armour", -85.0)), ("b", inc("Armour", 125.0))];
    let item = parse("Iron Hat", "a\nb", answers);
    assert_eq!(item.armour.unwrap().armour, Some(41.0));
}

fn armour_answers(effect: &'static str, name: &str) -> Vec<(&'static str, Modifier)> {
    vec![
        ("20% increased Armour", inc("Armour", 20.0)),
        ("40% increased Armour", inc("Armour", 40.0)),
        (effect, inc(name, 50.0)),
    ]
}

#[test]
fn rune_lines_count_again_at_the_rune_effect_but_bonded_ones_do_not() {
    let effect = "50% increased effect of Socketed Runes";
    let item = parse(
        "Iron Hat\nSockets: S\nRune: Plate Rune",
        effect,
        armour_answers(effect, "SocketedRuneEffect"),
    );
    let effects: Vec<(&str, Option<f64>)> = item
        .lines
        .iter()
        .map(|line| (&*line.text, line.rune_effect))
        .collect();
    assert_eq!(
        effects,
        [
            ("20% increased Armour", Some(0.5)),
            ("Bonded: 40% increased Armour", Some(0.5)),
            (effect, None),
        ]
    );
    assert_eq!(item.armour.unwrap().armour, Some(156.0));
}

#[test]
fn a_disabled_rune_line_counts_only_at_the_rune_effect() {
    let effect = "50% increased effect of Socketed Augment Items";
    let item = parse(
        "Iron Hat\nSockets: S",
        &format!("{{rune}}{{disabled}}20% increased Armour\n{effect}"),
        armour_answers(effect, "SocketedAugmentItemEffect"),
    );
    assert!(item.runes.is_empty());
    assert_eq!(item.armour.unwrap().armour, Some(132.0));
}

#[test]
fn a_disabled_bonded_rune_line_counts_at_the_rune_effect_as_the_item_s_own() {
    let effect = "50% increased effect of Socketed Runes";
    let item = parse(
        "Iron Hat\nSockets: S\nRune: Plate Rune",
        &format!("{{rune}}{{disabled}}Bonded: 40% increased Armour\n{effect}"),
        armour_answers(effect, "SocketedRuneEffect"),
    );
    assert_eq!(item.armour.unwrap().armour, Some(180.0));
}

#[test]
fn an_inferred_soul_core_line_counts_at_the_soul_core_effect() {
    let effect = "50% increased effect of Socketed Soul Cores";
    let item = parse(
        "Iron Hat\nSockets: S\nRune: Unknown Core",
        &format!("{{rune}}30% increased Armour\n{effect}"),
        vec![
            ("30% increased Armour", inc("Armour", 30.0)),
            (effect, inc("SocketedSoulCoreEffect", 50.0)),
        ],
    );
    assert_eq!(item.lines[0].augment.as_deref(), Some("SoulCore"));
    assert_eq!(item.armour.unwrap().armour, Some(174.0));
}

#[test]
fn a_named_item_s_rune_lines_are_matched_at_no_effect() {
    let effect = "100% increased effect of Socketed Soul Cores";
    let mut answers = armour_answers(effect, "SocketedSoulCoreEffect");
    answers[2].1 = inc("SocketedSoulCoreEffect", 100.0);
    let item = parse("Iron Hat\nSockets: S\nRune: Plate Rune", effect, answers);
    assert!(item.diagnostics.is_empty());
    assert_eq!(item.armour.unwrap().armour, Some(144.0));
}

#[test]
fn a_rebuilt_bonded_line_takes_the_kind_of_the_runes_found_for_it() {
    let effect = "50% increased effect of Socketed Runes";
    let item = parse(
        "Iron Hat\nSockets: S S S\nRune: Twin Core\nRune: Twin Core\nRune: Ward Rune",
        &format!("{{rune}}{{disabled}}Bonded: 40% increased Armour\n{effect}"),
        armour_answers(effect, "SocketedRuneEffect"),
    );
    let bonded: Vec<(Option<&str>, bool)> = item
        .lines
        .iter()
        .filter(|line| line.text.starts_with("Bonded: "))
        .map(|line| {
            let disabled = line.flags.contains(&tc_item::LineFlag::Disabled);
            (line.augment.as_deref(), disabled)
        })
        .collect();
    assert_eq!(bonded, [(Some("Rune"), true), (Some("Rune"), false)]);
    assert!(item.diagnostics.is_empty());
    assert_eq!(item.armour.unwrap().armour, Some(144.0));
}

fn table(fields: &[(&str, ModValue)]) -> LuaTable {
    let mut table = LuaTable::new();
    for (key, value) in fields {
        table
            .insert(TableKey::Str((*key).into()), value.clone())
            .unwrap();
    }
    table
}

fn list(name: &str, fields: &[(&str, ModValue)]) -> Modifier {
    let mut list = modifier(name, ModKind::List, 0.0, ModFlags::empty());
    list.value = ModValue::Table(table(fields));
    list
}

fn in_slot(mut m: Modifier, kind: &str, num: Option<f64>) -> Modifier {
    let mut fields = vec![("type", ModValue::Str(kind.into()))];
    fields.extend(num.map(|num| ("num", ModValue::Number(num))));
    let raw = RawTag {
        table: table(&fields),
        reason: Fallback::UnrecognisedType,
    };
    m.tags = Box::new([Tag {
        kind: TagKind::Unknown(raw),
        global_limit: None,
        unscalable: false,
    }]);
    m
}

#[test]
fn slot_tags_keep_a_mod_to_its_slot() {
    let item = parse(
        "Wooden Club",
        "a\nb\nc",
        vec![
            (
                "a",
                in_slot(inc("PhysicalDamage", 50.0), "InSlot", Some(1.0)),
            ),
            (
                "b",
                in_slot(inc("PhysicalDamage", 50.0), "SlotNumber", Some(2.0)),
            ),
            (
                "c",
                in_slot(inc("PhysicalDamage", 50.0), "SlotNumber", None),
            ),
        ],
    );
    assert!(item.keeps_to_a_slot());
    let physical = item.weapon.unwrap().damage[0];
    assert_eq!((physical.min, physical.max), (Some(11.0), Some(18.0)));
    let untagged = parse("Wooden Club", "a", vec![("a", inc("PhysicalDamage", 50.0))]);
    assert!(!untagged.keeps_to_a_slot());
    let hat = parse(
        "Iron Hat",
        "a\nb\nc",
        vec![
            ("a", in_slot(inc("Armour", 50.0), "SlotNumber", None)),
            ("b", in_slot(inc("Armour", 50.0), "InSlot", Some(1.0))),
            ("c", in_slot(inc("Armour", 50.0), "InSlot", None)),
        ],
    );
    assert_eq!(hat.armour.unwrap().armour, Some(180.0));
}

#[test]
fn data_mods_set_keys_and_a_reloading_weapon_reloads_faster() {
    let three = ModValue::Number(3.0);
    let weapon = parse(
        "Light Crossbow",
        "a\nb\nc",
        vec![
            (
                "a",
                list(
                    "WeaponData",
                    &[
                        ("key", ModValue::Str("Foo".into())),
                        ("value", three.clone()),
                    ],
                ),
            ),
            (
                "b",
                list("WeaponData", &[("key", ModValue::Str("Bar".into()))]),
            ),
            (
                "c",
                modifier("ReloadSpeed", ModKind::Inc, 25.0, ModFlags::ATTACK),
            ),
        ],
    )
    .weapon
    .unwrap();
    assert_eq!(
        weapon.extra,
        BTreeMap::from([("Foo".into(), three.clone())])
    );
    assert_eq!(
        (weapon.reload_speed_inc, weapon.reload_time),
        (Some(25.0), Some(0.64))
    );
    let set = |key: &str, value: ModValue| {
        list(
            "ArmourData",
            &[("key", ModValue::Str(key.into())), ("value", value)],
        )
    };
    let armour = parse(
        "Iron Hat",
        "a\nb\nc\nd",
        vec![
            ("a", set("Armour", ModValue::Number(77.0))),
            ("d", set("Evasion", ModValue::Number(5.0))),
            ("b", set("Spirit", three.clone())),
            ("c", set("Ward", ModValue::Str("x".into()))),
        ],
    )
    .armour
    .unwrap();
    let defences = (armour.armour, armour.evasion, armour.ward);
    assert_eq!(defences, (Some(77.0), Some(5.0), Some(0.0)));
    assert_eq!(armour.extra, BTreeMap::from([("Spirit".into(), three)]));
}

type Stat<T> = fn(&T) -> Option<f64>;

#[test]
fn a_data_mod_sets_the_stat_its_pob_key_names() {
    let set = |base: &str, name: &str, key: &str| {
        parse(base, "x", vec![("x", data_mod(name, key, Some(7.0)))])
    };
    let weapon = |key: &str| set("Wooden Club", "WeaponData", key).weapon.unwrap();
    #[rustfmt::skip]
    let stats: [(&str, Stat<WeaponData>); 10] = [
        ("AttackSpeedInc", |w| w.attack_speed_inc), ("AttackRate", |w| w.attack_rate),
        ("rangeBonus", |w| w.range_bonus), ("range", |w| w.range),
        ("ReloadSpeedInc", |w| w.reload_speed_inc), ("ReloadTime", |w| w.reload_time),
        ("ElementalDPS", |w| w.elemental_dps), ("PhysicalMin", |w| w.damage[0].min),
        ("PhysicalMax", |w| w.damage[0].max), ("PhysicalDPS", |w| w.damage[0].dps),
    ];
    for (key, stat) in stats {
        let data = weapon(key);
        assert_eq!((stat(&data), data.extra.len()), (Some(7.0), 0), "{key}");
    }
    let plain = parse("Wooden Club", "", Vec::new()).weapon.unwrap();
    assert_eq!(weapon("TotalDPS"), plain);
    let kept = weapon("PhysicalSpeed").extra;
    assert_eq!(
        kept,
        BTreeMap::from([("PhysicalSpeed".into(), ModValue::Number(7.0))])
    );
    #[rustfmt::skip]
    let defences: [(&str, Stat<ArmourData>); 17] = [
        ("ArmourBase", |a| a.armour_base), ("Armour", |a| a.armour),
        ("EvasionBase", |a| a.evasion_base), ("Evasion", |a| a.evasion),
        ("EnergyShieldBase", |a| a.energy_shield_base), ("EnergyShield", |a| a.energy_shield),
        ("WardBase", |a| a.ward_base), ("Ward", |a| a.ward),
        ("EvasionPerLevel", |a| a.evasion_per_level),
        ("EnergyShieldPerLevel", |a| a.energy_shield_per_level),
        ("WardPerLevel", |a| a.ward_per_level),
        ("EvasionFlat", |a| a.evasion_flat), ("EvasionScale", |a| a.evasion_scale),
        ("EnergyShieldFlat", |a| a.energy_shield_flat),
        ("EnergyShieldScale", |a| a.energy_shield_scale),
        ("WardFlat", |a| a.ward_flat), ("WardScale", |a| a.ward_scale),
    ];
    for (key, stat) in defences {
        let data = set("Iron Hat", "ArmourData", key).armour.unwrap();
        assert_eq!((stat(&data), data.extra.len()), (Some(7.0), 0), "{key}");
    }
}

#[test]
fn a_weapon_sums_its_untagged_flagless_accuracy_and_a_tagged_one_leaves_it_unknown() {
    let accuracy = |value| modifier("Accuracy", ModKind::Base, value, ModFlags::empty());
    let mut attack = accuracy(7.0);
    attack.flags = ModFlags::ATTACK;
    let lines = "+40 to Accuracy Rating\n+12 to Accuracy Rating\n+7 to Accuracy Rating";
    let item = parse(
        "Wooden Club",
        lines,
        vec![
            ("+40 to Accuracy Rating", accuracy(40.0)),
            ("+12 to Accuracy Rating", accuracy(12.0)),
            ("+7 to Accuracy Rating", attack),
        ],
    );
    assert_eq!(item.weapon.unwrap().base_accuracy, Some(52.0));
    let mut tagged = accuracy(40.0);
    tagged.tags = Box::new([Tag {
        kind: TagKind::Global,
        global_limit: None,
        unscalable: false,
    }]);
    let item = parse(
        "Wooden Club",
        "+40 to Accuracy Rating",
        vec![("+40 to Accuracy Rating", tagged)],
    );
    assert_eq!(item.weapon.unwrap().base_accuracy, None);
}

const EVASION_PER_2: &str = "Has +3 to Evasion Rating per 2 player levels";
const ENERGY_SHIELD_PER_2: &str = "Has +1 to maximum Energy Shield per 2 player levels";

fn base(name: &str, value: f64) -> Modifier {
    modifier(name, ModKind::Base, value, ModFlags::empty())
}

/// The defences `kinds` of `armour` at character `level`.
fn defences<const N: usize>(
    armour: &ArmourData,
    kinds: [Defence; N],
    level: f64,
) -> [Option<f64>; N] {
    kinds.map(|kind| armour.defence(kind, level))
}

fn fists_of_stone(extra: &str, answers: Vec<(&'static str, Modifier)>) -> ArmourData {
    let mut answers = answers;
    answers.extend([
        (EVASION_PER_2, base("EvasionPerLevel", 1.5)),
        (ENERGY_SHIELD_PER_2, base("EnergyShieldPerLevel", 0.5)),
    ]);
    let lines = format!("{EVASION_PER_2}\n{ENERGY_SHIELD_PER_2}{extra}");
    parse("Fists of Stone", &lines, answers).armour.unwrap()
}

#[test]
fn a_per_level_defence_floors_its_level_part_before_quality_scales_it() {
    const EVASION: &str = "Has +2 to Evasion Rating per 2 player levels";
    const WARD: &str = "Has +1 to maximum Runic Ward per 2 player levels";
    const ENERGY_SHIELD: &str = "+10 to maximum Energy Shield";
    let lines = format!("{EVASION}\n{ENERGY_SHIELD_PER_2}\n{WARD}\n{ENERGY_SHIELD}");
    let answers = vec![
        (EVASION, base("EvasionPerLevel", 1.0)),
        (ENERGY_SHIELD_PER_2, base("EnergyShieldPerLevel", 0.5)),
        (WARD, base("WardPerLevel", 0.5)),
        (ENERGY_SHIELD, base("EnergyShield", 10.0)),
    ];
    let armour = parse("Runeforged Fists of Stone", &lines, answers)
        .armour
        .unwrap();
    let kinds = [Defence::Evasion, Defence::EnergyShield, Defence::Ward];
    assert_eq!(
        defences(&armour, kinds, 91.0),
        [Some(109.0), Some(66.0), Some(54.0)]
    );
    let per_level = [
        armour.evasion_per_level,
        armour.energy_shield_per_level,
        armour.ward_per_level,
    ];
    assert_eq!(per_level, [Some(1.0), Some(0.5), Some(0.5)]);
}

#[test]
fn a_per_level_defence_adds_its_level_part_to_the_flat_value_before_increases() {
    let armour = fists_of_stone(
        "\n+20 to Evasion Rating\n40% increased Evasion and Energy Shield",
        vec![
            ("+20 to Evasion Rating", base("Evasion", 20.0)),
            (
                "40% increased Evasion and Energy Shield",
                inc("EvasionAndEnergyShield", 40.0),
            ),
        ],
    );
    let kinds = [Defence::Evasion, Defence::EnergyShield];
    assert_eq!(defences(&armour, kinds, 91.0), [Some(262.0), Some(76.0)]);
    assert_eq!(defences(&armour, kinds, 1.0), [Some(35.0), Some(0.0)]);
}

#[test]
fn a_per_level_defence_on_alternate_quality_is_not_scaled_by_quality() {
    let armour = fists_of_stone(
        "\nalternate quality",
        vec![("alternate quality", base("AlternateQualityArmour", 1.0))],
    );
    let kinds = [Defence::Evasion, Defence::EnergyShield];
    assert_eq!(defences(&armour, kinds, 91.0), [Some(136.0), Some(45.0)]);
}

#[test]
fn an_armour_data_mod_replaces_the_per_level_part_of_its_defence() {
    let armour = fists_of_stone(
        "\nHas no Energy Shield",
        vec![(
            "Has no Energy Shield",
            data_mod("ArmourData", "EnergyShield", Some(0.0)),
        )],
    );
    let kinds = [Defence::Evasion, Defence::EnergyShield];
    assert_eq!(defences(&armour, kinds, 91.0), [Some(163.0), Some(0.0)]);
    assert_eq!(armour.energy_shield_per_level, None);
}

#[test]
fn a_per_level_defence_without_a_flat_value_is_none() {
    let armour = fists_of_stone(
        "\nx",
        vec![("x", data_mod("ArmourData", "EvasionFlat", None))],
    );
    let kinds = [Defence::Evasion, Defence::EnergyShield];
    assert_eq!(defences(&armour, kinds, 91.0), [None, Some(54.0)]);
}

#[test]
fn a_defence_without_a_per_level_part_is_its_scaled_value_at_any_level() {
    let hat = parse("Iron Hat", "", Vec::new()).armour.unwrap();
    assert_eq!(hat.defence(Defence::Armour, 91.0), Some(120.0));
    let hood = parse(
        "Silk Hood",
        "x",
        vec![("x", data_mod("ArmourData", "EnergyShieldFlat", None))],
    )
    .armour
    .unwrap();
    assert_eq!(hood.defence(Defence::EnergyShield, 91.0), Some(18.0));
}

#[test]
fn armour_data_mods_apply_in_line_order() {
    let armour = parse(
        "Silk Hood",
        "a\nb",
        vec![
            (
                "a",
                data_mod("ArmourData", "EnergyShieldPerLevel", Some(7.0)),
            ),
            ("b", data_mod("ArmourData", "EnergyShield", Some(5.0))),
        ],
    )
    .armour
    .unwrap();
    assert_eq!(
        (
            armour.energy_shield_per_level,
            armour.defence(Defence::EnergyShield, 91.0)
        ),
        (None, Some(5.0))
    );
}
