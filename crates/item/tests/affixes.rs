//! `tc_item::parse` looking an advanced copy's affix headers up among the base's affixes: the
//! line after a header joins the prefixes or suffixes at its rolls, an affix the base cannot
//! roll keeps its lines as custom, and a crafted affix's id resolves on the base.

// Tests may unwrap (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used)]

use std::collections::BTreeSet;

use tc_core::model::{KeywordFlags, ModFlags, ModKind, ModName, ModValue, Modifier};
use tc_core::{ModSource, ParseResult, RequestBudget};
use tc_data::{ItemBase, ItemMod, ModScalability};
use tc_item::{
    Affix, AffixCatalog, AffixRange, BaseCatalog, HighPrecision, Item, ItemData, ItemDiagnostic,
    Limits, LineFlag, StatOrder,
};

const BASES: &str = r#"[
{"id":"Gloves1","name":"Suede Bracers","req":{},"type":"Gloves","subType":"Evasion","tags":{"gloves":true,"default":true}}
]"#;

const MODS: &str = r##"[
{"id":"Dexterity2","mod":{"#1":"+(13-16) to Dexterity","affix":"of the Lynx","type":"Suffix","statOrder":[30],"weightKey":["default"],"weightVal":[1]},"set":"Item"},
{"id":"AddedCold","mod":{"#1":"Adds (7-8) to (12-14) Cold damage to Attacks","affix":"Frigid","type":"Prefix","statOrder":[20],"weightKey":["gloves","default"],"weightVal":[1,0]},"set":"Item"},
{"id":"LocalAddedCold","mod":{"#1":"Adds (11-15) to (17-24) Cold Damage","affix":"Frigid","type":"Prefix","statOrder":[21],"weightKey":["bow","default"],"weightVal":[1,0]},"set":"Item"},
{"id":"Life1","mod":{"#1":"+(10-19) to maximum Life","affix":"Hale","type":"Prefix","statOrder":[10],"weightKey":["default"],"weightVal":[1]},"set":"Item"},
{"id":"Life2","mod":{"#1":"+(20-29) to maximum Life","affix":"Hale","type":"Prefix","statOrder":[10],"weightKey":["default"],"weightVal":[1]},"set":"Item"},
{"id":"GlovesStout","mod":{"#1":"+(10-19) to maximum Life","affix":"Stout","type":"Prefix","statOrder":[10],"weightKey":["default"],"weightVal":[1]},"set":"Item"},
{"id":"HandWrapsStout","mod":{"#1":"+(40-49) to maximum Mana","affix":"Stout","type":"Prefix","statOrder":[11],"weightKey":["default"],"weightVal":[1]},"set":"Item"},
{"id":"EvasionGlovesLife","mod":{"#1":"+(10-19) to maximum Life","affix":"Hale","type":"Prefix","statOrder":[10],"weightKey":["default"],"weightVal":[1]},"set":"GlovesEvasion"},
{"id":"Conquest","mod":{"#1":"+(8-10) to Strength","affix":"of the Conquest","type":"Suffix","statOrder":[5],"weightKey":["default"],"weightVal":[0]},"set":"Item"}
]"##;

/// Answers every line with one mod.
struct Any;

impl ModSource for Any {
    fn parse(&self, _: &str, _: &mut RequestBudget) -> Result<Option<ParseResult>, tc_core::Error> {
        let life = Modifier {
            name: ModName::from_pob("Life"),
            kind: ModKind::Base,
            value: ModValue::Number(1.0),
            flags: ModFlags::empty(),
            keyword_flags: KeywordFlags::empty(),
            source: None,
            tags: Box::default(),
            hidden_tags: Default::default(),
            source_slot: None,
        };
        Ok(Some(ParseResult {
            mods: Some(vec![life]),
            extra: None,
        }))
    }
}

fn parse(head: &str, lines: &str) -> Item {
    parse_named("Name", head, lines)
}

fn parse_named(name: &str, head: &str, lines: &str) -> Item {
    let bases: Vec<ItemBase> = serde_json::from_str(BASES).unwrap();
    let mods: Vec<ItemMod> = serde_json::from_str(MODS).unwrap();
    let rules = ModScalability::default();
    let data = ItemData {
        bases: BaseCatalog::new(&bases),
        scalability: &rules,
        precision: HighPrecision::default(),
        stat_order: StatOrder::default(),
        affixes: AffixCatalog::new(&mods),
        runes: tc_item::RuneCatalog::default(),
        displays: &[],
    };
    let text = format!("Rarity: Rare\n{name}\nSuede Bracers\n{head}Implicits: 0\n{lines}");
    let budget = &mut RequestBudget::default();
    tc_item::parse(&text, &data, &Any, &Limits::default(), budget).unwrap()
}

fn affix(id: &str, range: AffixRange, flags: &[LineFlag]) -> Affix {
    Affix {
        mod_id: id.into(),
        range: Some(range),
        flags: flags.iter().copied().collect(),
    }
}

fn empty() -> Affix {
    Affix {
        mod_id: "None".into(),
        range: None,
        flags: BTreeSet::new(),
    }
}

#[test]
fn a_header_s_affix_takes_the_next_line_at_its_rolls() {
    let item = parse(
        "",
        "{ Prefix Modifier \"Hale\" (Tier: 2) - Life }\n+12(10-19) to maximum Life\n\
         { Fractured Suffix Modifier \"of the Lynx\" (Tier: 3) - Attribute }\n\
         +16(13-16) to Dexterity",
    );
    assert_eq!(
        item.prefixes,
        [
            affix("Life1", AffixRange::All(0.222), &[]),
            empty(),
            empty()
        ]
    );
    assert_eq!(
        item.suffixes,
        [
            affix("Dexterity2", AffixRange::All(1.0), &[LineFlag::Fractured]),
            empty(),
            empty()
        ]
    );
    let texts: Vec<&str> = item.lines.iter().map(|l| &*l.text).collect();
    assert_eq!(texts, ["+16 to Dexterity", "+12 to maximum Life"]);
    assert_eq!(item.lines[1].range, Some(0.5));
    assert!(item.lines[1].flags.contains(&LineFlag::Prefix));
}

#[test]
fn a_header_naming_several_affixes_takes_the_one_whose_line_matches() {
    let item = parse(
        "",
        "{ Prefix Modifier \"Hale\" }\n+25(20-29) to maximum Life\n\
         { Prefix Modifier \"Frigid\" }\nAdds 8(7-8) to 13(12-14) Cold damage to Attacks",
    );
    let ids: Vec<&str> = item.prefixes.iter().map(|a| &*a.mod_id).collect();
    assert_eq!(ids, ["Life2", "AddedCold", "None"]);
    assert_eq!(item.diagnostics, []);
    assert_eq!(
        item.prefixes[1].range,
        Some(AffixRange::PerRoll(vec![1.0, 0.5]))
    );
}

#[test]
fn only_the_first_line_after_a_header_resolves_its_affix() {
    let item = parse(
        "",
        "{ Prefix Modifier \"Hale\" }\n+12(10-19) to maximum Life\n+46(42-47) to maximum Mana",
    );
    let texts: Vec<&str> = item.lines.iter().map(|l| &*l.text).collect();
    assert_eq!(texts, ["+12 to maximum Life", "+(42-47) to maximum Mana"]);
    assert_eq!(item.lines[1].range, Some(0.8));
}

#[test]
fn an_affix_s_later_lines_add_their_rolls_to_its_range() {
    let item = parse(
        "",
        "{ Prefix Modifier \"Hale\" }\n+12(10-19) to maximum Life\n+46(42-47) to maximum Mana",
    );
    assert_eq!(
        item.prefixes[0].range,
        Some(AffixRange::PerRoll(vec![0.222_222, 0.8]))
    );
    let unrolled = parse(
        "",
        "{ Prefix Modifier \"Hale\" }\n+12 to maximum Life\n+46(42-47) to maximum Mana",
    );
    assert_eq!(unrolled.prefixes[0].range, Some(AffixRange::All(0.8)));
}

#[test]
fn an_affix_s_range_stops_growing_at_a_separator_or_the_next_header() {
    for between in ["--------", "{ Suffix Modifier \"of Nowhere\" }"] {
        let item = parse(
            "",
            &format!(
                "{{ Prefix Modifier \"Hale\" }}\n+12(10-19) to maximum Life\n{between}\n\
                 +46(42-47) to maximum Mana"
            ),
        );
        assert_eq!(
            item.prefixes[0].range,
            Some(AffixRange::All(0.222)),
            "{between}"
        );
    }
}

#[test]
fn a_base_s_affix_pool_is_its_type_s_set_whatever_its_sub_type() {
    let item = parse(
        "",
        "{ Prefix Modifier \"Hale\" }\n+12(10-19) to maximum Life",
    );
    assert_eq!(&*item.prefixes[0].mod_id, "Life1");
}

#[test]
fn an_affix_the_base_does_not_spawn_is_used_when_none_does() {
    let item = parse(
        "",
        "{ Suffix Modifier \"of the Conquest\" }\n+9(8-10) to Strength",
    );
    assert_eq!(
        item.suffixes[0],
        affix("Conquest", AffixRange::All(0.5), &[])
    );
}

#[test]
fn an_unknown_affix_keeps_its_lines_as_custom_until_the_next_header() {
    let item = parse(
        "",
        "{ Suffix Modifier \"of Nowhere\" }\n10(8-10)% chance\nWarlord Item\n{ Prefix Modifier }\n+5 to Life",
    );
    let custom: Vec<bool> = item
        .lines
        .iter()
        .map(|l| l.flags.contains(&LineFlag::Custom))
        .collect();
    assert_eq!(custom, [false, true, true]);
    assert_eq!(&*item.lines[1].text, "(8-10)% chance");
    assert!(item.suffixes.iter().all(|a| &*a.mod_id == "None"));
}

#[test]
fn a_crafted_affix_id_resolves_by_affix_name_or_becomes_none() {
    let item = parse(
        "Crafted: true\nPrefix: {range:0.3}Hale\nPrefix: Missing\nSuffix: Dexterity2\n",
        "",
    );
    let ids: Vec<&str> = item.prefixes.iter().map(|a| &*a.mod_id).collect();
    assert_eq!(ids, ["Life1", "None", "None"]);
    assert_eq!(item.diagnostics, [hale_tie()]);
    assert_eq!(item.prefixes[0].range, Some(AffixRange::All(0.3)));
    assert_eq!(&*item.suffixes[0].mod_id, "Dexterity2");
}

fn hale_tie() -> ItemDiagnostic {
    ItemDiagnostic::AffixTie {
        affix: "Hale".into(),
        ids: vec!["Life1".into(), "Life2".into()],
    }
}

#[test]
fn affixes_that_fit_a_line_equally_well_take_the_first_and_report_the_tie() {
    let item = parse(
        "",
        "{ Prefix Modifier \"Hale\" }\n+30(30-31) to maximum Life\n\
         { Suffix Modifier \"of the Lynx\" }\n+5(4-6) to Dexterity",
    );
    assert_eq!(&*item.prefixes[0].mod_id, "Life1");
    assert_eq!(item.diagnostics, [hale_tie()]);
}

#[test]
fn hand_wraps_affixes_are_skipped_but_on_fists_of_stone() {
    let lines = "{ Prefix Modifier \"Stout\" }\n+45(40-49) to maximum Mana";
    let ids = |item: &Item| {
        item.prefixes
            .iter()
            .map(|a| a.mod_id.to_string())
            .collect::<Vec<_>>()
    };
    assert_eq!(ids(&parse("", lines)), ["GlovesStout", "None", "None"]);
    assert_eq!(
        ids(&parse_named("Fists of Stone", "", lines)),
        ["HandWrapsStout", "None", "None"]
    );
}
