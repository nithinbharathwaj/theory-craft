//! `tc_item::parse` rebuilding the lines of an item's named runes from the rune data: each
//! rune's lines for the item's augment types, one stat's lines combined, in stat order.

// Tests may unwrap (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used)]

use std::collections::BTreeSet;

use tc_core::model::{KeywordFlags, ModFlags, ModKind, ModName, ModValue, Modifier};
use tc_core::{ModSource, ParseResult, RequestBudget};
use tc_data::{ItemBase, ModScalability, Rune};
use tc_item::{
    AffixCatalog, BaseCatalog, HighPrecision, Item, ItemData, ItemDiagnostic, ItemError, Limits,
    LineFlag, RuneCatalog, StatOrder,
};

const BASES: &str = r#"[
{"id":"Hat1","name":"Iron Hat","req":{},"type":"Helmet","armour":{}},
{"id":"Amulet1","name":"Crimson Amulet","req":{},"type":"Amulet"},
{"id":"Vest1","name":"Plate Vest","req":{},"type":"Body Armour","armour":{}},
{"id":"Tower1","name":"Tower Plank","req":{},"type":"Shield","subType":"Armour","armour":{}},
{"id":"Buckler1","name":"Leather Buckler","req":{},"type":"Shield","subType":"Evasion","armour":{}},
{"id":"Targe1","name":"Studded Targe","req":{},"type":"Shield","subType":"Armour/Evasion","armour":{}},
{"id":"Crest1","name":"Omen Crest","req":{},"type":"Shield","subType":"Armour/Energy Shield","armour":{}},
{"id":"Staff1","name":"Long Quarterstaff","req":{},"type":"Staff","subType":"Warstaff","weapon":{"AttackRateBase":1.4,"CritChanceBase":10,"PhysicalMax":10,"PhysicalMin":6,"Range":13}},
{"id":"Wand1","name":"Bone Wand","req":{},"type":"Wand","tags":{"wand":true}},
{"id":"Tower2","name":"Oak Tower Shield","req":{},"type":"Tower Shield","subType":"Armour","armour":{}},
{"id":"Buckler2","name":"Oak Buckler","req":{},"type":"Buckler","subType":"Evasion","tags":{"shield":true},"armour":{}},
{"id":"Targe2","name":"Oak Targe","req":{},"type":"Targe","subType":"Armour/Evasion","armour":{}},
{"id":"Crest2","name":"Oak Crest Shield","req":{},"type":"Crest Shield","subType":"Armour/Energy Shield","armour":{}},
{"id":"Staff2","name":"Oak Quarterstaff","req":{},"type":"Quarterstaff","weapon":{"AttackRateBase":1.4,"CritChanceBase":10,"PhysicalMax":10,"PhysicalMin":6,"Range":13}}
]"#;

const RUNES: &str = r##"[
{"name":"Iron Rune","slots":{"armour":{"#1":"+9 to Dexterity","bonded":{"#1":"+20 to maximum Life","statOrder":[5]},"statOrder":[30],"type":"Rune"},"helmet":{"#1":"+1.5% to Fire Resistance","statOrder":[10],"type":"Rune"}}},
{"name":"Core of Sight","slots":{"armour":{"#1":"+5 to Intelligence","statOrder":[40],"type":"SoulCore"},"helmet":{"#1":"+7% to Cold Resistance","statOrder":[12],"type":"SoulCore"}}},
{"name":"Probe Rune","slots":{"tower shield":{"#1":"tower shield line","type":"Rune"},"buckler":{"#1":"buckler line","type":"Rune"},"targe":{"#1":"targe line","type":"Rune"},"crest shield":{"#1":"crest shield line","type":"Rune"},"quarterstaff":{"#1":"quarterstaff line","type":"Rune"},"caster":{"#1":"caster line","type":"Rune"}}},
{"name":"Core of Walls","slots":{"tower shield":{"#1":"walls line","type":"SoulCore"}}},
{"name":"Core of Twins","slots":{"helmet":{"#1":"+7% to Cold Resistance","statOrder":[12],"type":"SoulCore"},"gloves":{"#1":"Cold Resistance +5%","statOrder":[12],"type":"SoulCore"}}},
{"name":"Core of Order","slots":{"helmet":{"#1":"+7% to Cold Resistance","statOrder":[12],"type":"SoulCore"},"gloves":{"#1":"+5 to Strength","statOrder":[20],"type":"SoulCore"}}},
{"name":"Left Rune","slots":{"helmet":{"#1":"+5 to Strength","statOrder":[20],"type":"Rune"}}},
{"name":"Right Rune","slots":{"helmet":{"#1":"+5 to Strength","statOrder":[20],"type":"Rune"}}},
{"name":"Odd Rune","slots":{"armour":{"#1":"+9 to Dexterity and 3 to x","statOrder":[30],"type":"Rune"}}},
{"name":"Idol of Silk","slots":{"buckler":{"#1":"silk line","bonded":{"#1":"+3% to maximum Block chance","statOrder":[50]},"statOrder":[60],"type":"Idol"}}},
{"name":"Idol of Moss","slots":{"buckler":{"#1":"moss line","bonded":{"#1":"+1% to maximum Block chance","statOrder":[50]},"statOrder":[61],"type":"Idol"}}},
{"name":"Ancient Rune of Retaliation","slots":{"buckler":{"#1":"retaliation line","bonded":{"#1":"+3% to maximum Block chance","statOrder":[50]},"statOrder":[62],"type":"Rune"}}},
{"name":"Fox Idol","slots":{"buckler":{"#1":"Other Idols socketed in this item gain the benefits of their Bonded modifiers","bonded":{"#1":"+5% to Quality of all Skills","statOrder":[52]},"statOrder":[65],"type":"Idol"}}},
{"name":"Ancient Rune of Thorns","slots":{"buckler":{"#1":"thorns line","bonded":{"#1":"+3% to maximum Block chance","statOrder":[50]},"statOrder":[63],"type":"Rune"}}}
]"##;

/// Answers `N% increased effect of Socketed Augment Items` with its mod, every other line with
/// no mods.
struct Effect;

impl ModSource for Effect {
    fn parse(
        &self,
        line: &str,
        _: &mut RequestBudget,
    ) -> Result<Option<ParseResult>, tc_core::Error> {
        let effect = line
            .strip_suffix("% increased effect of Socketed Augment Items")
            .and_then(|n| n.parse().ok())
            .map(|value| {
                modifier(
                    "SocketedAugmentItemEffect",
                    ModKind::Inc,
                    ModValue::Number(value),
                )
            });
        Ok(Some(ParseResult {
            mods: Some(effect.into_iter().collect()),
            extra: None,
        }))
    }
}

/// Answers the Fox Idol's unlock and `+N% to maximum Block chance` with their mods, every other
/// line as [`Effect`] does.
struct Unlock;

impl ModSource for Unlock {
    fn parse(
        &self,
        line: &str,
        budget: &mut RequestBudget,
    ) -> Result<Option<ParseResult>, tc_core::Error> {
        let block = line
            .strip_prefix('+')
            .and_then(|rest| rest.strip_suffix("% to maximum Block chance"))
            .and_then(|n| n.parse().ok());
        let found = match block {
            Some(value) => modifier("BlockChanceMax", ModKind::Base, ModValue::Number(value)),
            None if line
                == "Other Idols socketed in this item gain the benefits of their Bonded modifiers" =>
            {
                modifier(
                    "SocketedIdolsUseBondedModifiers",
                    ModKind::Flag,
                    ModValue::Bool(true),
                )
            }
            None => return Effect.parse(line, budget),
        };
        Ok(Some(ParseResult {
            mods: Some(vec![found]),
            extra: None,
        }))
    }
}

fn modifier(name: &str, kind: ModKind, value: ModValue) -> Modifier {
    Modifier {
        name: ModName::from_pob(name),
        kind,
        value,
        flags: ModFlags::empty(),
        keyword_flags: KeywordFlags::empty(),
        source: None,
        tags: Box::default(),
        hidden_tags: Default::default(),
        source_slot: None,
    }
}

fn with_data<T>(run: impl FnOnce(&ItemData<'_>) -> T) -> T {
    let bases: Vec<ItemBase> = serde_json::from_str(BASES).unwrap();
    let runes: Vec<Rune> = serde_json::from_str(RUNES).unwrap();
    let rules = ModScalability::default();
    let data = ItemData {
        bases: BaseCatalog::new(&bases),
        scalability: &rules,
        precision: HighPrecision::default(),
        stat_order: StatOrder::default(),
        affixes: AffixCatalog::default(),
        runes: RuneCatalog::new(&runes),
        displays: &[],
    };
    run(&data)
}

fn parse(text: &str) -> Result<Item, ItemError> {
    with_data(|data| {
        let budget = &mut RequestBudget::default();
        tc_item::parse(text, data, &Effect, &Limits::default(), budget)
    })
}

fn lines(item: &Item) -> Vec<(&str, Vec<LineFlag>)> {
    item.lines
        .iter()
        .map(|line| (&*line.text, line.flags.iter().copied().collect()))
        .collect()
}

#[test]
fn named_runes_rebuild_their_lines_combined_and_in_stat_order() {
    let item = parse(
        "Rarity: Normal\nIron Hat\nSockets: S S S\nRune: Iron Rune\nRune: Iron Rune\nRune: None\n\
         Implicits: 2\n{rune}+4 to Dexterity\n{rune}Bonded: +20 to maximum Life",
    )
    .unwrap();
    let rune = vec![LineFlag::Enchant, LineFlag::Rune];
    let bonded = vec![LineFlag::Bonded, LineFlag::Enchant, LineFlag::Rune];
    assert_eq!(
        lines(&item),
        [
            ("Bonded: +40 to maximum Life", bonded),
            ("+3% to Fire Resistance", rune.clone()),
            ("+18 to Dexterity", rune),
        ]
    );
    assert!(item.lines.iter().all(|line| line.range.is_none()));
}

#[test]
fn a_disabled_rune_line_stays_disabled_whatever_its_values() {
    let item = parse(
        "Rarity: Normal\nIron Hat\nSockets: S\nRune: Iron Rune\nImplicits: 1\n\
         {rune}{disabled}+4 to Dexterity",
    )
    .unwrap();
    let disabled: BTreeSet<&str> = item
        .lines
        .iter()
        .filter(|line| line.flags.contains(&LineFlag::Disabled))
        .map(|line| &*line.text)
        .collect();
    assert_eq!(disabled, BTreeSet::from(["+9 to Dexterity"]));
}

#[test]
fn an_item_gaining_bonuses_as_another_type_takes_that_type_s_lines() {
    let item = parse(
        "Rarity: Normal\nCrimson Amulet\nSockets: S\nRune: Iron Rune\nImplicits: 0\n\
         This item gains bonuses from Socketed Items as though it was a Helmet",
    )
    .unwrap();
    let texts: Vec<&str> = item.lines.iter().map(|line| &*line.text).collect();
    assert_eq!(
        texts,
        [
            "Bonded: +20 to maximum Life",
            "+1.5% to Fire Resistance",
            "+9 to Dexterity",
            "This item gains bonuses from Socketed Items as though it was a Helmet"
        ]
    );
}

#[test]
fn an_unknown_rune_keeps_the_lines_as_read() {
    let item = parse(
        "Rarity: Normal\nIron Hat\nSockets: S S\nRune: Iron Rune\nRune: Lost Rune\nImplicits: 1\n\
         {rune}+4 to Dexterity",
    )
    .unwrap();
    assert_eq!(&*item.lines[0].text, "+4 to Dexterity");
}

#[test]
fn combining_lines_of_one_stat_with_different_value_counts_fails_as_pob_does() {
    let got = parse("Rarity: Normal\nIron Hat\nSockets: S S\nRune: Odd Rune\nRune: Iron Rune");
    assert!(matches!(got, Err(ItemError::UnevenRuneValues)));
}

fn texts(item: &Item) -> Vec<&str> {
    item.lines.iter().map(|line| &*line.text).collect()
}

#[test]
fn a_type_override_of_a_variant_not_yet_selected_is_not_taken() {
    let item = parse(
        "Rarity: Normal\nCrimson Amulet\nVariant: One\nVariant: Two\nSockets: S\n\
         Rune: Iron Rune\nImplicits: 0\n\
         {variant:2}This item gains bonuses from Socketed Items as though it was a Helmet",
    )
    .unwrap();
    assert_eq!(item.variants.selected, Some(2));
    assert_eq!(
        texts(&item),
        ["This item gains bonuses from Socketed Items as though it was a Helmet"]
    );
}

#[test]
fn a_disabled_type_override_is_not_taken() {
    let item = parse(
        "Rarity: Normal\nCrimson Amulet\nSockets: S\nRune: Iron Rune\nImplicits: 0\n\
         {disabled}This item gains bonuses from Socketed Items as though it was a Helmet",
    )
    .unwrap();
    assert_eq!(
        texts(&item),
        ["This item gains bonuses from Socketed Items as though it was a Helmet"]
    );
}

#[test]
fn soul_cores_also_count_as_the_named_type_but_runes_do_not() {
    let item = parse(
        "Rarity: Normal\nPlate Vest\nSockets: S S\nRune: Iron Rune\nRune: Core of Sight\n\
         Implicits: 0\n\
         This item gains bonuses from Socketed Soul Cores as though it was also a Helmet",
    )
    .unwrap();
    assert_eq!(
        texts(&item),
        [
            "Bonded: +20 to maximum Life",
            "+7% to Cold Resistance",
            "+9 to Dexterity",
            "+5 to Intelligence",
            "This item gains bonuses from Socketed Soul Cores as though it was also a Helmet",
        ]
    );
}

#[test]
fn an_item_gaining_bonuses_as_a_shield_counts_as_a_tower_shield_unless_it_is_a_shield() {
    let items = "This item gains bonuses from Socketed Items as though it was a Shield";
    let cores = "This item gains bonuses from Socketed Soul Cores as though it was also a Shield";
    for (base, rune, line, want) in [
        (
            "Crimson Amulet",
            "Probe Rune",
            items,
            Some("tower shield line"),
        ),
        ("Leather Buckler", "Probe Rune", items, Some("buckler line")),
        ("Crimson Amulet", "Core of Walls", cores, Some("walls line")),
        ("Oak Buckler", "Core of Walls", cores, None),
    ] {
        let item = parse(&format!(
            "Rarity: Normal\n{base}\nSockets: S\nRune: {rune}\nImplicits: 0\n{line}"
        ))
        .unwrap();
        let want: Vec<&str> = want.into_iter().chain([line]).collect();
        assert_eq!(texts(&item), want, "{base}: {line}");
    }
}

#[test]
fn a_base_takes_the_lines_of_its_specific_type() {
    for (base, line) in [
        ("Tower Plank", None),
        ("Leather Buckler", None),
        ("Studded Targe", None),
        ("Omen Crest", None),
        ("Long Quarterstaff", None),
        ("Bone Wand", Some("caster line")),
        ("Oak Tower Shield", Some("tower shield line")),
        ("Oak Buckler", Some("buckler line")),
        ("Oak Targe", Some("targe line")),
        ("Oak Crest Shield", Some("crest shield line")),
        ("Oak Quarterstaff", Some("quarterstaff line")),
    ] {
        let item = parse(&format!(
            "Rarity: Normal\n{base}\nSockets: S\nRune: Probe Rune\nImplicits: 0"
        ))
        .unwrap();
        assert_eq!(texts(&item), Vec::from_iter(line), "{base}");
    }
}

#[test]
fn a_soul_core_type_the_item_already_has_adds_its_lines_once() {
    let line = "This item gains bonuses from Socketed Soul Cores as though it was also Armour";
    let item = parse(&format!(
        "Rarity: Normal\nPlate Vest\nSockets: S\nRune: Core of Sight\nImplicits: 0\n{line}"
    ))
    .unwrap();
    assert_eq!(texts(&item), ["+5 to Intelligence", line]);
}

#[test]
fn unnamed_runes_are_inferred_from_their_lines_and_rebuilt() {
    let item =
        parse("Rarity: Normal\nIron Hat\nSockets: S S S\nImplicits: 1\n{rune}+18 to Dexterity")
            .unwrap();
    assert_eq!(item.runes, ["Iron Rune", "Iron Rune"].map(Box::from));
    assert_eq!(
        texts(&item),
        [
            "Bonded: +40 to maximum Life",
            "+3% to Fire Resistance",
            "+18 to Dexterity"
        ]
    );
    assert!(item.diagnostics.is_empty());
}

#[test]
fn inferred_runes_are_matched_at_the_effect_the_item_gives_them() {
    let item = parse(
        "Rarity: Normal\nIron Hat\nSockets: S S\nImplicits: 1\n{rune}+18 to Dexterity\n\
         100% increased effect of Socketed Augment Items",
    )
    .unwrap();
    assert_eq!(item.runes, ["Iron Rune"].map(Box::from));
    assert_eq!(texts(&item)[2], "+9 to Dexterity");
}

#[test]
fn a_line_needing_more_runes_than_the_sockets_left_infers_none() {
    let item = parse(
        "Rarity: Normal\nIron Hat\nSockets: S\nImplicits: 2\n{rune}+9 to Dexterity\n\
         {rune}+5 to Strength",
    )
    .unwrap();
    assert_eq!(item.runes, ["Iron Rune"].map(Box::from));
    assert!(item.diagnostics.is_empty());
}

#[test]
fn runes_of_equal_values_take_the_first_by_name_and_report_the_tie() {
    let item =
        parse("Rarity: Normal\nIron Hat\nSockets: S\nImplicits: 1\n{rune}+5 to Strength").unwrap();
    assert_eq!(item.runes, ["Left Rune"].map(Box::from));
    assert_eq!(
        item.diagnostics,
        [ItemDiagnostic::RuneTie {
            line: "+5 to Strength".into(),
            runes: vec!["Left Rune".into(), "Right Rune".into()],
        }]
    );
}

#[test]
fn a_soul_core_of_several_also_types_reports_when_their_order_shows() {
    let text = |core: &str| {
        format!(
            "Rarity: Normal\nPlate Vest\nSockets: S\nRune: {core}\nImplicits: 0\n\
             This item gains bonuses from Socketed Soul Cores as though it was also a Helmet\n\
             This item gains bonuses from Socketed Soul Cores as though it was also Gloves"
        )
    };
    let item = parse(&text("Core of Twins")).unwrap();
    assert_eq!(texts(&item)[0], "Cold Resistance +12%");
    assert_eq!(
        item.diagnostics,
        [ItemDiagnostic::SoulCoreOrder {
            types: vec!["gloves".into(), "helmet".into()],
        }]
    );
    assert!(
        parse(&text("Core of Order"))
            .unwrap()
            .diagnostics
            .is_empty()
    );
}

#[test]
fn a_named_rune_s_tie_with_runes_of_its_kind_is_not_reported() {
    let item =
        parse("Rarity: Normal\nIron Hat\nSockets: S\nRune: Right Rune\nImplicits: 0").unwrap();
    assert_eq!(texts(&item), ["+5 to Strength"]);
    assert!(item.diagnostics.is_empty());
}

#[test]
fn a_bonded_line_reports_a_tie_only_among_runes_found_that_differ_in_kind() {
    let buckler = |runes: &[&str]| {
        let sockets = vec!["S"; runes.len()].join(" ");
        let named: String = runes.iter().map(|rune| format!("Rune: {rune}\n")).collect();
        parse(&format!(
            "Rarity: Normal\nOak Buckler\nSockets: {sockets}\n{named}Implicits: 0"
        ))
        .unwrap()
        .diagnostics
    };
    assert!(buckler(&["Idol of Silk"]).is_empty(), "no other rune found");
    let one_kind = [
        "Ancient Rune of Retaliation",
        "Ancient Rune of Thorns",
        "Idol of Moss",
    ];
    assert!(
        buckler(&one_kind).is_empty(),
        "the tied runes are all runes"
    );
    assert_eq!(
        buckler(&["Idol of Silk", "Ancient Rune of Retaliation"]),
        [ItemDiagnostic::RuneTie {
            line: "Bonded: +3% to maximum Block chance".into(),
            runes: vec!["Ancient Rune of Retaliation".into(), "Idol of Silk".into()],
        }]
    );
}

#[test]
fn an_idol_unlocking_bonded_mods_flags_other_socketed_idols_with_bonded_mods() {
    let bonded_idols = |runes: &[&str]| {
        let sockets = vec!["S"; runes.len()].join(" ");
        let named: String = runes.iter().map(|rune| format!("Rune: {rune}\n")).collect();
        let text = format!("Rarity: Normal\nOak Buckler\nSockets: {sockets}\n{named}Implicits: 0");
        with_data(|data| {
            let budget = &mut RequestBudget::default();
            let item = tc_item::parse(&text, data, &Unlock, &Limits::default(), budget).unwrap();
            item.slot_mods(data, None, "x")
                .unwrap()
                .unwrap()
                .bonded_idols
        })
    };
    assert!(bonded_idols(&["Fox Idol", "Idol of Silk"]));
    assert!(!bonded_idols(&["Idol of Silk"]), "nothing unlocks");
    assert!(
        !bonded_idols(&["Fox Idol", "Ancient Rune of Retaliation"]),
        "a rune's bonded mods are not an idol's"
    );
}
