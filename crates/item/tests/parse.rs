//! `tc_item::parse` on whole items: the forms a saved build and a game paste hold.

#![allow(clippy::unwrap_used)]
// Tests may unwrap (docs/standards/rust.md); clippy does not see helpers as tests.

use tc_core::RequestBudget;
use tc_core::budget::{BudgetLimits, Counter};
use tc_core::model::{KeywordFlags, ModFlags, ModKind, ModName, ModValue, Modifier};
use tc_data::{ItemBase, ModScalability};
use tc_item::{
    AffixCatalog, AffixRange, BaseCatalog, Catalyst, HighPrecision, Item, ItemData, ItemError,
    Limits, LineFlag, Rarity, Section, StatOrder,
};

const BASES: &str = r#"[
{"id":"Amulet1","name":"Crimson Amulet","req":{},"type":"Amulet","implicitLines":["(2-4) Life Regeneration per second"]},
{"id":"Hat1","name":"Iron Hat","req":{"level":5},"type":"Helmet","armour":{},"quality":20},
{"id":"Hat2","name":"Iron Hat","req":{"level":40,"str":15},"type":"Helmet","armour":{},"quality":20,"implicitLines":["+(10-15) to Strength"]},
{"id":"Club1","name":"Wooden Club","req":{},"type":"One Hand Mace","weapon":{"AttackRateBase":1.45,"CritChanceBase":5,"PhysicalMax":10,"PhysicalMin":6,"Range":13},"quality":20},
{"id":"Spiked1","name":"Spiked Club","req":{},"type":"One Hand Mace","weapon":{"AttackRateBase":1.45,"CritChanceBase":5,"PhysicalMax":10,"PhysicalMin":6,"Range":13}},
{"id":"Spiked2","name":"Spiked Club","req":{},"type":"One Hand Mace","weapon":{"AttackRateBase":1.45,"CritChanceBase":5,"PhysicalMax":14,"PhysicalMin":8,"Range":13}},
{"id":"Belt1","name":"Fine Belt","req":{},"type":"Belt"},
{"id":"Coat1","name":"Pathfinder Coat","req":{},"type":"Body Armour","armour":{},"quality":20},
{"id":"Coat2","name":"Runeforged Pathfinder Coat","req":{},"type":"Body Armour","armour":{},"quality":20},
{"id":"Plate1","name":"Overclad Armour","req":{},"type":"Body Armour","armour":{},"renamedFrom":["Slayer Armour"]},
{"id":"Robe1","name":"Arcane Raiment","req":{},"type":"Body Armour","armour":{},"quality":20},
{"id":"Amulet9","name":"Stellar Amulet","req":{},"type":"Amulet","implicitLines":["+(5-7) to all Attributes"]},
{"id":"Flask1","name":"Ultimate Life Flask","req":{},"type":"Flask","quality":20,"flask":{"life":920}},
{"id":"Charm1","name":"Topaz Charm","req":{},"type":"Charm","quality":20,"charm":{"buff":["+25% to Lightning Resistance"]}},
{"id":"JewelInt","name":"Sapphire","req":{},"type":"Jewel"},
{"id":"FourBodyDexInt1Cruel","name":"Ascetic Garb","req":{"dex":41,"int":41,"level":45},"type":"Body Armour","armour":{}},
{"id":"FourBodyDexInt8","name":"Ascetic Garb","req":{"dex":45,"int":45,"level":51},"type":"Body Armour","armour":{}},
{"id":"Wand1","name":"Fire Wand","req":{},"type":"Wand","implicitLines":["Grants Skill: Level (1-20) Fireball","Grants Skill: Level 1 Spark"]}
]"#;

/// Parses every line into no mods.
struct Parsed;

impl tc_core::ModSource for Parsed {
    fn parse(
        &self,
        _: &str,
        _: &mut RequestBudget,
    ) -> Result<Option<tc_core::ParseResult>, tc_core::Error> {
        Ok(Some(tc_core::ParseResult {
            mods: Some(Vec::new()),
            extra: None,
        }))
    }
}

/// The item data of `bases`, with no value rules.
fn item_data<'a>(bases: &'a [ItemBase], rules: &'a ModScalability) -> ItemData<'a> {
    ItemData {
        bases: BaseCatalog::new(bases),
        scalability: rules,
        precision: HighPrecision::default(),
        stat_order: StatOrder::default(),
        affixes: AffixCatalog::default(),
        runes: tc_item::RuneCatalog::default(),
        displays: &[],
    }
}

fn bases() -> Vec<ItemBase> {
    serde_json::from_str(BASES).unwrap()
}

fn parse(text: &str) -> Result<Item, ItemError> {
    let bases = bases();
    let rules = ModScalability::default();
    let catalog = item_data(&bases, &rules);
    tc_item::parse(
        text,
        &catalog,
        &Parsed,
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
fn a_base_s_old_name_reads_as_the_base_under_its_new_name() {
    let item = parse("Rarity: UNIQUE\nTest Unique\nSlayer Armour\nSockets: S").unwrap();
    assert_eq!(
        (&*item.base, &*item.base_name, &*item.name),
        ("Plate1", "Overclad Armour", "Test Unique, Overclad Armour")
    );
    let magic = parse("Rarity: MAGIC\nSturdy Slayer Armour of Life").unwrap();
    assert_eq!(
        (&*magic.name_prefix, &*magic.base_name, &*magic.name_suffix),
        ("Sturdy ", "Overclad Armour", " of Life")
    );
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
    assert_eq!(
        item.prefixes[1].flags.iter().copied().collect::<Vec<_>>(),
        [LineFlag::Fractured]
    );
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
fn tied_weapon_bases_resolve_by_the_weapon_stats_reported() {
    let base = |stats: &str| {
        let text = format!("Rarity: Normal\nSpiked Club\n--------\n{stats}");
        parse(&text).unwrap().base
    };
    assert_eq!(&*base("Physical Damage: 8-14 (augmented)"), "Spiked2");
    assert_eq!(&*base("Physical Damage: 6-10"), "Spiked1");
    assert_eq!(
        &*base("Attacks per Second: 9.99"),
        "Spiked1",
        "a tie takes the first"
    );
    assert_eq!(&*base("Critical Hit Chance: 5.00%"), "Spiked1");
}

/// Answers `100% increased Physical Damage` with its mod, every other line with no mods.
struct DoubledPhysical;

impl tc_core::ModSource for DoubledPhysical {
    fn parse(
        &self,
        line: &str,
        _: &mut RequestBudget,
    ) -> Result<Option<tc_core::ParseResult>, tc_core::Error> {
        let doubled = (line == "100% increased Physical Damage").then(|| Modifier {
            name: ModName::from_pob("PhysicalDamage"),
            kind: ModKind::Inc,
            value: ModValue::Number(100.0),
            flags: ModFlags::empty(),
            keyword_flags: KeywordFlags::empty(),
            source: None,
            tags: Box::default(),
            hidden_tags: Default::default(),
            source_slot: None,
        });
        Ok(Some(tc_core::ParseResult {
            mods: Some(doubled.into_iter().collect()),
            extra: None,
        }))
    }
}

#[test]
fn tied_weapon_bases_compare_the_stats_reported_with_the_local_mods_applied() {
    let bases = bases();
    let rules = ModScalability::default();
    let item = tc_item::parse(
        "Rarity: Magic\nSpiked Club\n--------\nPhysical Damage: 16-28 (augmented)\n--------\n\
         100% increased Physical Damage",
        &item_data(&bases, &rules),
        &DoubledPhysical,
        &Limits::default(),
        &mut RequestBudget::default(),
    )
    .unwrap();
    assert_eq!(&*item.base, "Spiked2");
    let physical = item.weapon.unwrap().damage[0];
    assert_eq!((physical.min, physical.max), (Some(16.0), Some(28.0)));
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
    let line = &item.lines[1];
    assert_eq!(
        (&*line.text, line.range),
        ("+(10-20) to Strength", Some(0.5))
    );
    assert!(line.flags.contains(&LineFlag::Crafted));
    assert_eq!(
        (&*item.lines[0].text, item.lines[0].range),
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
    let rules = ModScalability::default();
    let catalog = item_data(&bases, &rules);
    let budget = &mut RequestBudget::default();
    let small = Limits {
        max_text_bytes: 8,
        ..Limits::default()
    };
    let err = tc_item::parse(
        "Rarity: NORMAL\nIron Hat",
        &catalog,
        &Parsed,
        &small,
        budget,
    )
    .unwrap_err();
    assert!(matches!(err, ItemError::TooLarge { max: 8 }));
    let few = Limits {
        max_lines: 1,
        ..Limits::default()
    };
    let err =
        tc_item::parse("Rarity: NORMAL\nIron Hat", &catalog, &Parsed, &few, budget).unwrap_err();
    assert!(matches!(err, ItemError::TooManyLines { max: 1 }));
    let none = &mut RequestBudget::new(BudgetLimits::default().with(Counter::Iterations, 1));
    let err = tc_item::parse(
        "Rarity: NORMAL\nIron Hat",
        &catalog,
        &Parsed,
        &Limits::default(),
        none,
    );
    assert!(matches!(err, Err(ItemError::Budget(_))));
}

/// `raw` of TestItemParse_spec.lua @ 868135ae (Path of Building Community, MIT, see NOTICE),
/// whose item texts the tests below take.
fn raw(lines: &str, base: &str) -> String {
    format!("Rarity: Rare\nName\n{base}\n{lines}")
}

fn flags(item: &Item, at: usize) -> Vec<LineFlag> {
    item.lines[at].flags.iter().copied().collect()
}

/// The flags of the line reading `text`.
fn flags_of(item: &Item, text: &str) -> Vec<LineFlag> {
    let at = item.lines.iter().position(|line| &*line.text == text);
    flags(item, at.unwrap())
}

#[test]
fn an_advanced_copy_header_marks_the_lines_under_it_until_a_separator() {
    let item = parse(&raw(
        "{ Prefix Modifier \"Warlock's\" (Tier: 4) \u{2014} Mana, Damage, Caster }\n\
         32(30-37)% increased Spell Damage\n+46(42-47) to maximum Mana\n--------\n+15 to maximum life",
        "Arcane Raiment",
    ))
    .unwrap();
    assert!(item.state.crafted);
    let texts: Vec<&str> = item.lines.iter().map(|line| &*line.text).collect();
    let (spell, mana) = (
        "(30-37)% increased Spell Damage",
        "+(42-47) to maximum Mana",
    );
    assert_eq!(
        texts,
        ["+15 to maximum life", spell, mana],
        "custom lines sort last"
    );
    assert_eq!(flags_of(&item, spell), [LineFlag::Custom, LineFlag::Prefix]);
    assert_eq!(
        item.lines[2].tags,
        ["mana", "damage", "caster"].map(Box::from)
    );
    assert!(item.lines[0].flags.is_empty() && item.lines[0].tags.is_empty());
}

#[test]
fn an_enhancement_header_enchants_the_lines_under_it_until_a_separator() {
    let item = parse(&raw(
        "{ Corruption Enhancement \u{2014} Mana }\n24(20-30)% increased Mana Regeneration Rate\n\
         --------\n+15 to maximum life",
        "Arcane Raiment",
    ))
    .unwrap();
    let sections: Vec<Section> = item.lines.iter().map(|line| line.section).collect();
    assert_eq!(sections, [Section::Enchant, Section::Explicit]);
    assert_eq!(item.lines[0].tags, [Box::from("mana")]);
}

#[test]
fn a_header_with_flag_words_marks_its_lines_with_those_flags() {
    let item = parse(&raw(
        "{ Fractured Desecrated Suffix Modifier \"of the Lich\" }\n+10 to Intelligence\n\
         { Vaal Unique Modifier }\n+5 to Strength",
        "Arcane Raiment",
    ))
    .unwrap();
    let lich = [
        LineFlag::Custom,
        LineFlag::Desecrated,
        LineFlag::Fractured,
        LineFlag::Suffix,
    ];
    assert_eq!(flags_of(&item, "+10 to Intelligence"), lich);
    assert_eq!(flags_of(&item, "+5 to Strength"), [LineFlag::Mutated]);
    let state = item.state;
    assert!(state.fractured && state.desecrated && state.mutated);
}

#[test]
fn an_enhancement_header_s_tags_keep_their_words_joined_by_underscores() {
    // TestItemParse_spec.lua:1695 @ 60e8e7c4
    let item = parse(&raw(
        "{ Corrupted Enhancement - Energy Shield }\n+8(6-10)% to Fire Resistance",
        "Arcane Raiment",
    ))
    .unwrap();
    assert_eq!(item.lines[0].tags, [Box::from("energy_shield")]);
}

#[test]
fn a_rolled_value_without_a_header_sorts_the_explicit_lines_as_an_advanced_copy() {
    let lines = |text: &str| {
        let item = parse(&raw(text, "Arcane Raiment")).unwrap();
        item.lines
            .iter()
            .map(|line| line.text.to_string())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        lines("+10 to maximum Life\n+12(10-15) to Strength (fractured)"),
        ["+(10-15) to Strength", "+10 to maximum Life"]
    );
    assert_eq!(
        lines("+10 to maximum Life\n+12 to Strength (fractured)"),
        ["+10 to maximum Life", "+12 to Strength"]
    );
}

#[test]
fn an_elided_value_marker_is_removed_from_the_line() {
    let item = parse(&raw("+10(...) to maximum Life", "Arcane Raiment")).unwrap();
    assert_eq!(&*item.lines[0].text, "+10 to maximum Life");
}

#[test]
fn a_flask_skips_its_state_and_property_lines() {
    // TestItemParse_spec.lua:1717 @ 868135ae
    let item = parse(
        "Rarity: Unique\nOpportunity\nUltimate Life Flask\n\
         Recovers 2061 (augmented) Life over 4.20 Seconds\n\
         Consumes 4 (augmented) of 75 Charges on use\nCurrently has 0 Charges\n\
         { Unique Modifier }\nCannot be Used manually\nRecovers 5 Life",
    )
    .unwrap();
    assert_eq!(
        active_lines(&item),
        [
            ("Cannot be Used manually", Section::Explicit),
            ("Recovers 5 Life", Section::Explicit)
        ]
    );
}

#[test]
fn a_charm_skips_the_first_line_of_its_buff_only() {
    let item = parse(
        "Rarity: Magic\nTopaz Charm\n+25% to Lightning Resistance\n+25% to Lightning Resistance",
    )
    .unwrap();
    assert_eq!(
        active_lines(&item),
        [("+25% to Lightning Resistance", Section::Explicit)]
    );
}

#[test]
fn a_property_line_on_a_base_that_is_no_flask_is_a_mod() {
    let item = parse("Rarity: Normal\nTopaz Charm\nCurrently has 0 Charges").unwrap();
    assert_eq!(
        active_lines(&item),
        [("Currently has 0 Charges", Section::Explicit)]
    );
}

#[test]
fn catalyst_quality_names_the_catalyst_and_its_quality() {
    // TestItemParse_spec.lua:1498 @ 868135ae
    let item = parse(&raw(
        "Quality (Attribute Modifiers): +19% (augmented)\n\
         { Unique Modifier \u{2014} Attribute  \u{2014} 19% Increased }\n\
         +120(80-100) to all Attributes\n(Attributes are Strength, Dexterity, and Intelligence)",
        "Stellar Amulet",
    ))
    .unwrap();
    assert_eq!(
        (item.catalyst, item.catalyst_quality),
        (Some(Catalyst::Adaptive), Some(19.0))
    );
    let saved = parse(&raw(
        "Catalyst: Uul-Netol's\nCatalystQuality: 12",
        "Stellar Amulet",
    ))
    .unwrap();
    assert_eq!(
        (saved.catalyst, saved.catalyst_quality),
        (Some(Catalyst::UulNetol), Some(12.0))
    );
    let unknown = parse(&raw("Catalyst: Nothing", "Stellar Amulet")).unwrap();
    assert_eq!(unknown.catalyst, None);
    let minion = parse(&raw("Quality (Minion Modifiers): +7%", "Stellar Amulet")).unwrap();
    assert_eq!(
        (minion.catalyst, minion.catalyst_quality),
        (Some(Catalyst::Necrotic), Some(7.0))
    );
    let bogus = parse(&raw("Quality (Bogus Modifiers): +5%", "Stellar Amulet")).unwrap();
    assert_eq!(bogus.catalyst, None);
}

#[test]
fn a_corrupted_range_tag_is_kept_on_its_line() {
    let item = parse(&raw(
        "{corruptedRange:0.5}+(10-20) to Strength",
        "Stellar Amulet",
    ))
    .unwrap();
    assert_eq!(item.lines[0].corrupted_range, Some(0.5));
    assert_eq!(&*item.lines[0].text, "+(10-20) to Strength");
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
fn a_granted_skill_section_marks_its_lines_implicit() {
    let item = parse(
        "Rarity: Rare\nX\nFine Belt\n--------\nGrants Skill: Level 3 Frostbolt\n--------\n+5 to Life",
    )
    .unwrap();
    let frostbolt = item.lines.first().unwrap();
    assert_eq!(&*frostbolt.text, "Grants Skill: Level 3 Frostbolt");
    assert_eq!(frostbolt.section, Section::Implicit);
    assert!(frostbolt.flags.contains(&LineFlag::Implicit));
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
         {group:1}{variant:2,3}{version:1,2,3}Line B\n{group:1}{variant:2}{version:2}Line C\n{group:1}{variant:}Line D",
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

fn mod_ids(list: &[tc_item::Affix]) -> Vec<&str> {
    list.iter().map(|affix| &*affix.mod_id).collect()
}

/// TestItemParse_spec.lua:627 @ 868135ae: a line allowing another prefix raises the jewel's
/// prefix limit to 3; disabled, it allows none and the third prefix goes.
#[test]
fn a_line_allowing_another_prefix_raises_the_prefix_limit_unless_disabled() {
    let text = |flag: &str| {
        format!(
            "Rarity: Rare\nTest Subject\nSapphire\nCrafted: true\nPrefix: None\nPrefix: None\n\
             Prefix: {{range:1}}JewelChaosDamage\nSuffix: CraftedJewelAdditionalPrefixAllowed\n\
             Implicits: 0\n{flag}{{suffix}}+1 Prefix Modifier allowed\n{{prefix}}13% increased Chaos Damage"
        )
    };
    let item = parse(&text("")).unwrap();
    assert_eq!(
        mod_ids(&item.prefixes),
        ["None", "None", "JewelChaosDamage"]
    );
    assert_eq!(
        mod_ids(&item.suffixes),
        ["CraftedJewelAdditionalPrefixAllowed", "None"]
    );
    let disabled = parse(&text("{disabled}")).unwrap();
    assert_eq!(mod_ids(&disabled.prefixes), ["None", "None"]);
}

#[test]
fn a_magic_item_clamps_each_changed_limit_between_none_and_two() {
    let item = parse(
        "Rarity: Magic\nFine Belt\nCrafted: true\nPrefix: A\nSuffix: B\n\
         -1 Suffix Modifier allowed\n+5 Prefix Modifiers allowed",
    )
    .unwrap();
    assert_eq!(mod_ids(&item.prefixes), ["A", "None"]);
    assert!(item.suffixes.is_empty());
}

/// TestItemParse_spec.lua:776 @ 868135ae: a level raised by mods leaves the attributes to tell
/// same-named bases apart, however the requirement line marks them.
#[test]
fn same_named_bases_are_told_apart_by_the_attributes_required() {
    for (id, attribute) in [("FourBodyDexInt1Cruel", 41), ("FourBodyDexInt8", 45)] {
        for requires in [
            format!(
                "Requires: Level 60 (unmet), {attribute} (unmet) Dex, {attribute} (augmented) Int"
            ),
            format!("Requires: Level 78, {attribute} Dex, {attribute} Int"),
        ] {
            let item = parse(&format!(
                "Item Class: Body Armours\nRarity: Rare\nGrim Shell\nAscetic Garb\n--------\n\
                 {requires}\n--------\nItem Level: 60\n--------\n+80 to maximum Life"
            ))
            .unwrap();
            assert_eq!(&*item.base, id, "{requires}");
        }
    }
}
