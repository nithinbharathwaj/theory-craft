//! `tc_item::parse` rebuilding the lines of an item's named runes from the rune data: each
//! rune's lines for the item's augment types, one stat's lines combined, in stat order.

// Tests may unwrap (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used)]

use std::collections::BTreeSet;

use tc_core::{ModSource, ParseResult, RequestBudget};
use tc_data::{ItemBase, ModScalability, Rune};
use tc_item::{
    AffixCatalog, BaseCatalog, HighPrecision, Item, ItemData, ItemError, Limits, LineFlag,
    RuneCatalog, StatOrder,
};

const BASES: &str = r#"[
{"id":"Hat1","name":"Iron Hat","req":{},"type":"Helmet","armour":{}},
{"id":"Amulet1","name":"Crimson Amulet","req":{},"type":"Amulet"}
]"#;

const RUNES: &str = r##"[
{"name":"Iron Rune","slots":{"armour":{"#1":"+9 to Dexterity","bonded":{"#1":"+20 to maximum Life","statOrder":[5]},"statOrder":[30],"type":"Rune"},"helmet":{"#1":"+1.5% to Fire Resistance","statOrder":[10],"type":"Rune"}}},
{"name":"Odd Rune","slots":{"armour":{"#1":"+9 to Dexterity and 3 to x","statOrder":[30],"type":"Rune"}}}
]"##;

/// Answers every line with no mods.
struct Empty;

impl ModSource for Empty {
    fn parse(&self, _: &str, _: &mut RequestBudget) -> Result<Option<ParseResult>, tc_core::Error> {
        Ok(Some(ParseResult {
            mods: Some(Vec::new()),
            extra: None,
        }))
    }
}

fn parse(text: &str) -> Result<Item, ItemError> {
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
    };
    let budget = &mut RequestBudget::default();
    tc_item::parse(text, &data, &Empty, &Limits::default(), budget)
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
