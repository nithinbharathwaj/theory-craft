//! `tc_item::parse` on whole items: the forms a saved build and a game paste hold.

#![allow(clippy::unwrap_used)]
// Tests may unwrap (docs/standards/rust.md); clippy does not see helpers as tests.

use tc_core::RequestBudget;
use tc_core::budget::{BudgetLimits, Counter};
use tc_data::ItemBase;
use tc_item::{AffixRange, BaseCatalog, Item, ItemError, Limits, LineFlag, Rarity, Section};

const BASES: &str = r#"[
{"id":"Amulet1","name":"Crimson Amulet","req":{},"type":"Amulet","implicitLines":["(2-4) Life Regeneration per second"]},
{"id":"Hat1","name":"Iron Hat","req":{"level":5},"type":"Helmet","armour":{},"quality":20},
{"id":"Hat2","name":"Iron Hat","req":{"level":40,"str":15},"type":"Helmet","armour":{},"quality":20,"implicitLines":["+(10-15) to Strength"]},
{"id":"Club1","name":"Wooden Club","req":{},"type":"One Hand Mace","weapon":{},"quality":20},
{"id":"Belt1","name":"Fine Belt","req":{},"type":"Belt"},
{"id":"Coat1","name":"Pathfinder Coat","req":{},"type":"Body Armour","armour":{},"quality":20},
{"id":"Coat2","name":"Runeforged Pathfinder Coat","req":{},"type":"Body Armour","armour":{},"quality":20},
{"id":"Wand1","name":"Fire Wand","req":{},"type":"Wand","implicitLines":["Grants Skill: Level (1-20) Fireball","Grants Skill: Level 1 Spark"]}
]"#;

fn bases() -> Vec<ItemBase> {
    serde_json::from_str(BASES).unwrap()
}

fn parse(text: &str) -> Result<Item, ItemError> {
    let bases = bases();
    let catalog = BaseCatalog::new(&bases);
    tc_item::parse(
        text,
        &catalog,
        &Limits::default(),
        &mut RequestBudget::default(),
    )
}

fn active_lines(item: &Item) -> Vec<(&str, Section)> {
    let active = item.lines.iter().filter(|line| line.active);
    active.map(|line| (&*line.text, line.section)).collect()
}

#[test]
fn a_saved_unique_reads_its_header_variants_and_lines() {
    let item = parse(
        "Rarity: UNIQUE\nThe Anvil\nCrimson Amulet\nLeague: Standard\nVariant: Old\nVariant: Current\n\
         Selected Variant: 1\nQuality: 20\nImplicits: 1\n{tags:life}{range:0.5}(2-4) Life Regeneration per second\n\
         {variant:1}{range:0.25}+(10-20) to Strength\n{variant:2}+(30-40) to Strength\nCannot be Stunned\nCorrupted",
    )
    .unwrap();
    assert_eq!(item.rarity, Rarity::Unique);
    assert_eq!(
        (&*item.name, item.title.as_deref()),
        ("The Anvil, Crimson Amulet", Some("The Anvil"))
    );
    assert_eq!(
        (&*item.base, &*item.base_name),
        ("Amulet1", "Crimson Amulet")
    );
    assert_eq!(
        (item.quality, item.league.as_deref()),
        (Some(20.0), Some("Standard"))
    );
    assert_eq!(
        item.variants.names,
        [Box::from("Old"), Box::from("Current")]
    );
    assert_eq!(item.variants.selected, Some(1));
    assert!(item.state.corrupted && !item.state.double_corrupted);
    assert_eq!(
        active_lines(&item),
        [
            ("(2-4) Life Regeneration per second", Section::Implicit),
            ("+(10-20) to Strength", Section::Explicit),
            ("Cannot be Stunned", Section::Explicit),
        ]
    );
    let ranges: Vec<Option<f64>> = item.lines.iter().map(|line| line.range).collect();
    assert_eq!(ranges, [Some(0.5), Some(0.25), Some(0.5), Some(0.5)]);
    assert_eq!(item.lines[0].tags, [Box::from("life")]);
}

#[test]
fn a_pasted_normal_item_is_named_by_its_base() {
    let item = parse("Item Class: One Hand Maces\nRarity: Normal\nWooden Club\n--------\nQuality: +12% (augmented)").unwrap();
    assert_eq!(
        (item.rarity, &*item.name, &*item.base),
        (Rarity::Normal, "Wooden Club", "Club1")
    );
    assert_eq!(item.quality, Some(12.0));
    assert!(item.lines.is_empty());
}

#[test]
fn a_magic_name_splits_around_the_longest_base_name() {
    let item =
        parse("Rarity: MAGIC\nSturdy Iron Hat of Life\n--------\n+5 to maximum Life").unwrap();
    assert_eq!(
        (&*item.name_prefix, &*item.base_name, &*item.name_suffix),
        ("Sturdy ", "Iron Hat", " of Life")
    );
    assert_eq!(&*item.base, "Hat1");
    assert_eq!(
        active_lines(&item),
        [("+5 to maximum Life", Section::Explicit)]
    );
}

#[test]
fn a_crafted_rare_pads_its_affixes_to_three_each() {
    let item = parse(
        "Rarity: RARE\nGrim Clasp\nFine Belt\nCrafted: true\nPrefix: {range:0.25}IncreasedLife7\n\
         Prefix: {fractured}{range:0.1,0.9}AddedFire1\nSuffix: Strength5\nSuffix: None\nImplicits: 0\n+20 to Strength",
    )
    .unwrap();
    assert!(item.state.crafted);
    let ids: Vec<&str> = item.prefixes.iter().map(|a| &*a.mod_id).collect();
    assert_eq!(ids, ["IncreasedLife7", "AddedFire1", "None"]);
    assert_eq!(item.prefixes[0].range, Some(AffixRange::All(0.25)));
    assert_eq!(
        item.prefixes[1].range,
        Some(AffixRange::PerRoll(vec![0.1, 0.9]))
    );
    assert!(item.prefixes[1].fractured);
    assert_eq!(item.suffixes[0].range, Some(AffixRange::All(0.5)));
    assert_eq!(
        (item.suffixes[1].range.as_ref(), item.suffixes.len()),
        (None, 3)
    );
}

#[test]
fn same_named_bases_resolve_by_saved_id_then_by_implicits() {
    let saved =
        parse("Rarity: RARE\nDoom Cap\nIron Hat\nBase Type Id: Hat2\nImplicits: 0\n+5 to Life")
            .unwrap();
    assert_eq!(&*saved.base, "Hat2");
    let scored =
        parse("Rarity: RARE\nDoom Cap\nIron Hat\nImplicits: 1\n+12 to Strength\n+5 to Life")
            .unwrap();
    assert_eq!(&*scored.base, "Hat2");
    let plain = parse("Rarity: RARE\nDoom Cap\nIron Hat\nImplicits: 0\n+5 to Life").unwrap();
    assert_eq!(&*plain.base, "Hat1");
    let required =
        parse("Rarity: RARE\nDoom Cap\nIron Hat\nRequires: Level 40, 15 (unmet) Str\nImplicits: 0")
            .unwrap();
    assert_eq!(&*required.base, "Hat2");
}

#[test]
fn base_variants_and_versions_select_their_lines() {
    let item = parse(
        "Rarity: UNIQUE\nAshrend\nPathfinder Coat\nBase Variant: Regular\nBase Variant: Runeforged\n\
         Selected Base Variant: 2\n{base:1}Pathfinder Coat\n{base:2}Runeforged Pathfinder Coat\n\
         Version: Old\nVersion: Current\nImplicits: 0\n{version:1}Old line\n{version:2}New line",
    )
    .unwrap();
    assert_eq!(
        (&*item.base, item.variants.selected_base),
        ("Coat2", Some(2))
    );
    assert_eq!(&*item.name, "Ashrend, Runeforged Pathfinder Coat");
    assert_eq!(item.variants.selected_version, Some(2));
    assert_eq!(active_lines(&item), [("New line", Section::Explicit)]);
}

#[test]
fn advanced_rolls_become_ranges_and_flags_are_read() {
    let item = parse("Rarity: RARE\nX\nIron Hat\nImplicits: 0\n+15(10-20) to Strength (crafted)\n{fractured}+1(1-9) to 40(20-40) Dex").unwrap();
    let line = &item.lines[0];
    assert_eq!(
        (&*line.text, line.range),
        ("+(10-20) to Strength", Some(0.5))
    );
    assert!(line.flags.contains(&LineFlag::Crafted));
    assert_eq!(
        (&*item.lines[1].text, item.lines[1].range),
        ("+1 to 40 Dex", Some(0.5))
    );
    assert!(item.state.fractured);
}

#[test]
fn sockets_stay_on_armour_and_leave_other_bases() {
    let hat = parse("Rarity: NORMAL\nIron Hat\nSockets: S S\nRune: Iron Rune\nRune: None").unwrap();
    assert_eq!((hat.sockets, hat.runes.len()), (2, 2));
    let belt = parse("Rarity: NORMAL\nFine Belt\nSockets: J J\nRune: Iron Rune").unwrap();
    assert_eq!(
        (belt.sockets, belt.jewel_sockets, belt.runes.len()),
        (0, 2, 0)
    );
    assert_eq!(belt.quality, None);
}

#[test]
fn foil_uniques_are_relics_and_unknown_bases_are_rejected() {
    let relic = parse("Rarity: Unique\nThe Anvil\nCrimson Amulet\n--------\nFoil Unique").unwrap();
    assert_eq!(relic.rarity, Rarity::Relic);
    assert!(matches!(
        parse("Rarity: RARE\nX\nNo Such Base"),
        Err(ItemError::NoBase)
    ));
    assert!(matches!(parse(""), Err(ItemError::NoBase)));
}

#[test]
fn limits_and_the_budget_stop_oversized_text() {
    let bases = bases();
    let catalog = BaseCatalog::new(&bases);
    let budget = &mut RequestBudget::default();
    let small = Limits {
        max_text_bytes: 8,
        ..Limits::default()
    };
    let err = tc_item::parse("Rarity: NORMAL\nIron Hat", &catalog, &small, budget).unwrap_err();
    assert!(matches!(err, ItemError::TooLarge { max: 8 }));
    let few = Limits {
        max_lines: 1,
        ..Limits::default()
    };
    let err = tc_item::parse("Rarity: NORMAL\nIron Hat", &catalog, &few, budget).unwrap_err();
    assert!(matches!(err, ItemError::TooManyLines { max: 1 }));
    let none = &mut RequestBudget::new(BudgetLimits::default().with(Counter::Iterations, 1));
    let err = tc_item::parse(
        "Rarity: NORMAL\nIron Hat",
        &catalog,
        &Limits::default(),
        none,
    );
    assert!(matches!(err, Err(ItemError::Budget(_))));
}

#[test]
fn a_pasted_rare_reads_requirements_implicits_explicits_and_markers() {
    let item = parse(
        "Item Class: Helmets\nRarity: Rare\nDoom Cap\nIron Hat\n--------\nQuality: +20% (augmented)\n\
         Armour: 50\n--------\nRequirements:\nRequires: Level 40, 15 (unmet) Str\n--------\nItem Level: 80\n--------\n\
         +12 to Strength (implicit)\n--------\n(Strength is\na reminder)\n+5 to maximum Life\n\
         Has Variants: 2\nSkipped line\nAdds: 5 Fire\n--------\nSanctified\nTwice Corrupted\nMirrored\n\
         Desecrated Prefix",
    )
    .unwrap();
    assert_eq!((&*item.base, item.item_level), ("Hat2", Some(80.0)));
    let s = item.state;
    assert!(s.sanctified && s.corrupted && s.double_corrupted && s.mirrored && s.desecrated);
    assert_eq!(
        active_lines(&item),
        [
            ("+12 to Strength", Section::Implicit),
            ("+5 to maximum Life", Section::Explicit),
            ("Has Variants: 2", Section::Explicit),
            ("Adds: 5 Fire", Section::Explicit),
        ]
    );
}

#[test]
fn a_paste_with_an_item_level_and_no_implicit_starts_with_explicits() {
    let item = parse("Rarity: Rare\nX\nFine Belt\n--------\nItem Level: 1\n--------\n+5 to Life\n--------\nNote: y").unwrap();
    assert_eq!(
        active_lines(&item),
        [
            ("+5 to Life", Section::Explicit),
            ("Note: y", Section::Explicit)
        ]
    );
    let item =
        parse("Rarity: Rare\nX\nFine Belt\n--------\n+5 to Life\n--------\n+6 to Mana\nNote: y")
            .unwrap();
    assert_eq!(
        active_lines(&item),
        [
            ("+5 to Life", Section::Explicit),
            ("+6 to Mana", Section::Explicit),
            ("Note: y", Section::Explicit)
        ]
    );
}

#[test]
fn a_granted_skill_section_holds_the_bases_skill_implicits() {
    let item = parse(
        "Rarity: Normal\nFire Wand\n--------\nGrants Skill: Level 15 Fireball\nGrants Skill: Level 1 Spark\n\
         --------\nGrants Skill: Level 3 Frostbolt\n+5 to maximum Life",
    )
    .unwrap();
    assert_eq!(&*item.base, "Wand1");
    assert_eq!(
        active_lines(&item),
        [
            ("Grants Skill: Level 15 Fireball", Section::Implicit),
            ("Grants Skill: Level 1 Spark", Section::Implicit),
            ("Grants Skill: Level 3 Frostbolt", Section::Explicit),
            ("+5 to maximum Life", Section::Explicit),
        ]
    );
}

#[test]
fn a_unique_named_only_by_its_base_is_unidentified() {
    let item = parse("Rarity: Unique\n--------\nIron Hat\nUnidentified").unwrap();
    assert_eq!(
        (&*item.name, &*item.base_name),
        ("Unidentified item, Iron Hat", "Iron Hat")
    );
}

#[test]
fn variant_groups_select_their_lines_for_the_selected_version() {
    let item = parse(
        "Rarity: Unique\nGrim Hat\nIron Hat\nVariant: A\nVariant: B\nVersion: Old\nVersion: New\n\
         Selected Version: 1\nSelected Variant Group: 1=2\nSelected Variant Group: x\nImplicits: 0\n{group:1}{variant:1}Line A\n\
         {group:1}{variant:2,3}{version:1,2,3}Line B\n{group:1}{variant:2}{version:2}Line C",
    )
    .unwrap();
    assert_eq!(item.variants.selected_version, Some(1));
    assert_eq!(item.variants.groups, [(1, 2)].into());
    assert_eq!(active_lines(&item), [("Line B", Section::Explicit)]);
    let item = parse(
        "Rarity: Unique\nGrim Hat\nIron Hat\nVariant: A\nVariant: B\nVersion: Old\n\
         {group:1}{variant:1}Line A\n{group:1}{variant:2}{version:1}Line B",
    )
    .unwrap();
    assert_eq!(active_lines(&item), [("Line A", Section::Explicit)]);
}

#[test]
fn a_colon_line_repeating_the_name_is_no_mod_until_prefixes_start() {
    let item = parse(
        "Rarity: Rare\nEcho: Of Doom\nFine Belt\n--------\nEcho: Of Doom\nPrefixes:\nEcho: Of Doom",
    )
    .unwrap();
    assert_eq!(
        active_lines(&item),
        [
            ("Prefixes:", Section::Explicit),
            ("Echo: Of Doom", Section::Explicit)
        ]
    );
}
