//! `tc_item::parse` turning mod lines into mods through a mod source: at their rolls, joined
//! with the next line, kept unparsed, scaled by modifier magnitudes, and parsed again at their
//! ranges.

// Tests may unwrap (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used)]

use std::collections::BTreeMap;

use tc_core::model::{KeywordFlags, ModFlags, ModKind, ModName, ModValue, Modifier};
use tc_core::{ModSource, ParseResult, RequestBudget};
use tc_data::{ItemBase, ModScalability};
use tc_item::{AffixCatalog, BaseCatalog, HighPrecision, Item, ItemData, Limits, StatOrder};

const BASES: &str = r#"[
{"id":"Amulet1","name":"Gold Amulet","req":{},"type":"Amulet"}
]"#;

/// Answers the lines of a table with one mod each, named for the line, of the value given.
struct Table(BTreeMap<&'static str, f64>);

impl ModSource for Table {
    fn parse(
        &self,
        line: &str,
        _: &mut RequestBudget,
    ) -> Result<Option<ParseResult>, tc_core::Error> {
        Ok(self.0.get(line).map(|&value| ParseResult {
            mods: Some(vec![life(value)]),
            extra: None,
        }))
    }
}

fn life(value: f64) -> Modifier {
    Modifier {
        name: ModName::from_pob("Life"),
        kind: ModKind::Base,
        value: ModValue::Number(value),
        flags: ModFlags::empty(),
        keyword_flags: KeywordFlags::empty(),
        source: None,
        tags: Box::default(),
        hidden_tags: Default::default(),
        source_slot: None,
    }
}

fn parse(lines: &str, answers: &[(&'static str, f64)]) -> Item {
    parse_with(0, lines, answers)
}

fn parse_with(implicits: usize, lines: &str, answers: &[(&'static str, f64)]) -> Item {
    let bases: Vec<ItemBase> = serde_json::from_str(BASES).unwrap();
    let rules = ModScalability::default();
    let data = ItemData {
        bases: BaseCatalog::new(&bases),
        scalability: &rules,
        precision: HighPrecision::default(),
        stat_order: StatOrder::default(),
        affixes: AffixCatalog::default(),
        runes: tc_item::RuneCatalog::default(),
        displays: &[],
    };
    let source = Table(answers.iter().copied().collect());
    let text = format!("Rarity: Rare\nName\nGold Amulet\nImplicits: {implicits}\n{lines}");
    let budget = &mut RequestBudget::default();
    tc_item::parse(&text, &data, &source, &Limits::default(), budget).unwrap()
}

#[test]
fn a_ranged_line_is_read_at_its_top_roll_and_takes_the_mods_of_its_range() {
    let answers = [("+20 to maximum Life", 20.0), ("+15 to maximum Life", 15.0)];
    let item = parse("{range:0.5}+(10-20) to maximum Life", &answers);
    let line = &item.lines[0];
    assert_eq!((line.range, &line.mods[..]), (Some(0.5), &[life(15.0)][..]));
    let untagged = parse("+(10-20) to maximum Life", &answers);
    assert_eq!(untagged.lines[0].range, Some(0.5));
    assert_eq!(untagged.lines[0].mods, [life(15.0)]);
    assert!(item.unanswered.is_empty());
}

#[test]
fn a_line_whose_roll_is_zero_has_no_mods() {
    let answers = [("+10 to maximum Life", 10.0), ("+0 to maximum Life", 0.0)];
    let item = parse("{range:0}+(0-10) to maximum Life", &answers);
    assert!(item.lines[0].mods.is_empty());
    assert_eq!(item.lines[0].extra, None);
}

#[test]
fn a_catalyst_scales_the_rolls_of_lines_with_its_tag() {
    let answers = [("+12 to maximum Life", 12.0), ("+10 to maximum Life", 10.0)];
    let item = parse(
        "Catalyst: Flesh\nCatalystQuality: 20\n{tags:life}{range:1}+(10-10) to maximum Life\n\
         {range:1}+(10-10) to maximum Life",
        &answers,
    );
    assert_eq!(item.lines[0].value_scalar, 1.2);
    assert_eq!(item.lines[0].mods, [life(12.0)]);
    assert_eq!(item.lines[1].mods, [life(10.0)]);
}

#[test]
fn lines_that_parse_only_together_are_one_line() {
    let item = parse(
        "Gain 5 Life\nper Kill (implicit)\nLast",
        &[("Gain 5 Life per Kill", 5.0), ("Last", 1.0)],
    );
    let texts: Vec<&str> = item.lines.iter().map(|line| &*line.text).collect();
    assert_eq!(texts, ["Gain 5 Life\nper Kill", "Last"]);
    assert_eq!(item.lines[0].mods, [life(5.0)]);
    assert_eq!(&*item.unanswered, ["Gain 5 Life".into()]);
}

#[test]
fn an_explicit_line_without_an_answer_is_kept_as_unparsed() {
    let item = parse("Odd text", &[]);
    let line = &item.lines[0];
    assert_eq!(
        (line.mods.is_empty(), line.extra.as_deref()),
        (true, Some("Odd text"))
    );
    assert_eq!(&*item.unanswered, ["Odd text".into()]);
}

#[test]
fn a_magnitude_line_scales_the_lines_of_its_section_on_an_advanced_copy() {
    let answers = [
        ("160% increased Chaos Damage", 160.0),
        ("221% increased Chaos Damage", 221.0),
        ("130% increased Chaos Damage", 130.0),
        ("70% increased implicit Modifier magnitudes", 70.0),
    ];
    let lines = "{range:0.5}(100-160)% increased Chaos Damage\n\
                 {range:0.5}70% increased implicit Modifier magnitudes";
    let item = parse_with(1, lines, &answers);
    assert_eq!(item.lines[0].mods, [life(221.0)]);
    assert_eq!(item.lines[1].mods, [life(70.0)]);
    let saved = parse_with(1, &lines.replace("{range:0.5}", ""), &answers);
    assert_eq!(saved.lines[0].mods, [life(130.0)]);
}

/// Answers one joined line with a mod and a part it could not read, and nothing else.
struct PartlyJoined;

impl ModSource for PartlyJoined {
    fn parse(
        &self,
        line: &str,
        _: &mut RequestBudget,
    ) -> Result<Option<ParseResult>, tc_core::Error> {
        Ok((line == "Gain 5 Life per Enemy Hit").then(|| ParseResult {
            mods: Some(vec![life(5.0)]),
            extra: Some("per Enemy Hit".into()),
        }))
    }
}

#[test]
fn a_line_that_fails_alone_and_joined_takes_the_joined_answer() {
    let bases: Vec<ItemBase> = serde_json::from_str(BASES).unwrap();
    let rules = ModScalability::default();
    let data = ItemData {
        bases: BaseCatalog::new(&bases),
        scalability: &rules,
        precision: HighPrecision::default(),
        stat_order: StatOrder::default(),
        affixes: AffixCatalog::default(),
        runes: tc_item::RuneCatalog::default(),
        displays: &[],
    };
    let text = "Rarity: Rare\nName\nGold Amulet\nImplicits: 0\nGain 5 Life\nper Enemy Hit";
    let budget = &mut RequestBudget::default();
    let item = tc_item::parse(text, &data, &PartlyJoined, &Limits::default(), budget).unwrap();
    let first = &item.lines[0];
    assert_eq!(&*first.text, "Gain 5 Life");
    assert_eq!(first.mods, [life(5.0)]);
    assert_eq!(first.extra.as_deref(), Some("per Enemy Hit"));
    let texts: Vec<&str> = item.lines.iter().map(|l| &*l.text).collect();
    assert_eq!(texts, ["Gain 5 Life", "per Enemy Hit"]);
}
