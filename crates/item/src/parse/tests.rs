use std::collections::{BTreeMap, BTreeSet};

use tc_core::budget::{BudgetLimits, Counter};
use tc_core::{ModSource, ParseResult, RequestBudget};
use tc_data::ItemBase;

use super::grammar::{
    attribute_requirements, group_selection, in_list, is_reminder, level_requirement, rarity_word,
    selection_number, skill_line_matches, variant_name, without_braces,
};
use super::select::allows;
use super::{Input, Mode, Reader, SpecOutcome, Stage};
use crate::catalog::BaseCatalog;
use crate::model::{
    Affix, AffixRange, Catalyst, IdSet, Item, LineFlag, LineSelection, ModLine, Rarity, Section,
};
use crate::range::Rolls;
use crate::{AffixCatalog, HighPrecision, ItemData, ItemError, Limits, StatOrder};

#[test]
fn rarity_word_reads_the_leading_word_after_the_label() {
    assert_eq!(rarity_word("Rarity: Rare"), Some("Rare"));
    assert_eq!(rarity_word("Rarity: Unique Relic"), Some("Unique"));
    assert_eq!(rarity_word("Rarity: 3"), None);
    assert_eq!(rarity_word("Rarity:Rare"), None);
}

#[test]
fn is_reminder_needs_a_letter_after_the_parenthesis() {
    assert!(is_reminder("(Ignited enemies burn)"));
    assert!(!is_reminder("(10-20) to Life"));
    assert!(!is_reminder("Ignite (x)"));
}

#[test]
fn variant_name_takes_the_text_after_a_word_marker() {
    assert_eq!(variant_name("{Pre_0 2}x{Current}Now"), "Now");
    assert_eq!(variant_name("{Old}"), "{Old}");
    assert_eq!(variant_name("Plain {"), "Plain {");
}

#[test]
fn selection_number_accepts_whole_numbers_within_u32() {
    assert_eq!(selection_number("3"), Some(3));
    assert_eq!(selection_number("0"), Some(0));
    assert_eq!(selection_number("4294967295"), Some(u32::MAX));
    assert_eq!(selection_number("4294967296"), None);
    assert_eq!(selection_number("2.5"), None);
    assert_eq!(selection_number("-1"), None);
    assert_eq!(selection_number("x"), None);
}

#[test]
fn group_selection_reads_digits_around_an_equals_sign() {
    assert_eq!(group_selection("1 = 2"), Some((1, 2)));
    assert_eq!(group_selection("10=3"), Some((10, 3)));
    assert_eq!(group_selection(" 1=2"), None);
    assert_eq!(group_selection("1=2 "), None);
    assert_eq!(group_selection("1="), None);
    assert_eq!(group_selection("a=1"), None);
    assert_eq!(group_selection("12"), None);
}

#[test]
fn in_list_is_one_based_and_inclusive() {
    assert!(!in_list(0, 3));
    assert!(in_list(1, 3));
    assert!(in_list(3, 3));
    assert!(!in_list(4, 3));
}

#[test]
fn without_braces_removes_balanced_groups_only() {
    assert_eq!(without_braces("a{b}c"), "ac");
    assert_eq!(without_braces("a{b{c}d}e"), "ae");
    assert_eq!(without_braces("a}b"), "a}b");
    assert_eq!(without_braces("a{b"), "a{b");
}

#[test]
fn skill_line_matches_rolls_each_range_to_digits() {
    let implicit = "Grants Skill: Level (1-20) Fireball";
    assert!(skill_line_matches(
        implicit,
        "Grants Skill: Level 15 Fireball"
    ));
    assert!(!skill_line_matches(
        implicit,
        "Grants Skill: Level x Fireball"
    ));
    assert!(!skill_line_matches(
        implicit,
        "Grants Skill: Level 15 Firebolt"
    ));
    assert!(!skill_line_matches(
        implicit,
        "Grants Skill: Level 15 Fireballs"
    ));
    assert!(skill_line_matches("Level (a-b)", "Level (a-b)"));
    assert!(!skill_line_matches("Level (1-20)Fire", "Level Fire"));
}

#[test]
fn level_requirement_reads_the_level_with_or_without_a_colon() {
    assert_eq!(level_requirement("Requires Level 65, 100 Str"), Some(65.0));
    assert_eq!(level_requirement("Requires: Level 3"), Some(3.0));
    assert_eq!(level_requirement("Requires Level x"), None);
    assert_eq!(level_requirement("Requires Class Monk"), None);
    assert_eq!(level_requirement("Level 5"), None);
}

#[test]
fn attribute_requirements_read_marked_values_and_lowercase_the_word() {
    assert_eq!(
        attribute_requirements("Requires Level 65, 115 (unmet) Dex, 9 (x) Int, 3 (y)Str"),
        [("dex".to_owned(), 115.0), ("int".to_owned(), 9.0)]
    );
    assert_eq!(attribute_requirements("12 St"), []);
    assert_eq!(attribute_requirements("12 (a) 4th"), []);
}

/// Parses every line into no mods.
struct NoMods;

impl ModSource for NoMods {
    fn parse(&self, _: &str, _: &mut RequestBudget) -> Result<Option<ParseResult>, tc_core::Error> {
        Ok(Some(ParseResult {
            mods: Some(Vec::new()),
            extra: None,
        }))
    }
}

fn rolls() -> Rolls<'static> {
    Rolls {
        scalability: Box::leak(Box::default()),
        precision: Box::leak(Box::default()),
        source: &NoMods,
    }
}

fn data<'k, 'c>(catalog: &BaseCatalog<'c>) -> &'k ItemData<'c> {
    Box::leak(Box::new(ItemData {
        bases: catalog.clone(),
        scalability: Box::leak(Box::default()),
        precision: HighPrecision::default(),
        stat_order: StatOrder::default(),
        affixes: AffixCatalog::default(),
        runes: crate::RuneCatalog::default(),
        displays: &[],
    }))
}

fn reader<'k, 'c>(catalog: &'k BaseCatalog<'c>) -> Reader<'k, 'c> {
    Reader::new(data(catalog), rolls(), &[])
}

fn finished(reader: Reader<'_, '_>) -> Result<Item, ItemError> {
    let input = Input {
        text: "",
        data: data(&BaseCatalog::default()),
        mods: &NoMods,
        limits: &Limits::default(),
    };
    reader.finish(&input, &mut RequestBudget::default())
}

fn ids<const N: usize>(ids: [u32; N]) -> Option<IdSet> {
    Some(IdSet::from(ids))
}

fn names(count: usize) -> Vec<Box<str>> {
    (1..=count).map(|n| n.to_string().into()).collect()
}

#[test]
fn allows_needs_both_a_list_and_a_selection_to_refuse() {
    assert!(allows(ids([1]).as_ref(), Some(1)));
    assert!(!allows(ids([1]).as_ref(), Some(2)));
    assert!(allows(ids([1]).as_ref(), None));
    assert!(allows(None, Some(2)));
}

#[test]
fn includes_without_versions_follows_the_variant_and_enabled_alternates() {
    let catalog = BaseCatalog::default();
    let mut reader = reader(&catalog);
    reader.variants.names = names(3);
    reader.variants.selected = Some(1);
    reader.variants.alternates = [Some(2), Some(3), None, None, None];
    reader.alternates_enabled = [true, false, false, false, false];
    let only = |variants| LineSelection {
        variants,
        ..LineSelection::default()
    };
    assert!(reader.includes(&only(None)));
    assert!(reader.includes(&only(ids([1]))));
    assert!(reader.includes(&only(ids([2]))));
    assert!(!reader.includes(&only(ids([3]))));
    reader.variants.selected = None;
    assert!(!reader.includes(&only(ids([1]))));
}

#[test]
fn includes_without_versions_needs_the_selected_base_variant() {
    let catalog = BaseCatalog::default();
    let mut reader = reader(&catalog);
    let bases = |bases| LineSelection {
        bases,
        ..LineSelection::default()
    };
    assert!(reader.includes(&bases(ids([2]))));
    reader.variants.bases = names(2);
    reader.variants.selected_base = Some(1);
    assert!(reader.includes(&bases(None)));
    assert!(reader.includes(&bases(ids([1]))));
    assert!(!reader.includes(&bases(ids([2]))));
}

#[test]
fn includes_with_versions_needs_the_selected_version_and_independent_variants() {
    let catalog = BaseCatalog::default();
    let mut reader = reader(&catalog);
    reader.variants.versions = names(2);
    reader.variants.selected_version = Some(2);
    reader.variants.bases = names(1);
    reader.variants.selected_base = Some(1);
    let line = |variants, versions, bases| LineSelection {
        variants,
        versions,
        bases,
        groups: None,
    };
    assert!(reader.includes(&line(None, None, None)));
    assert!(reader.includes(&line(None, ids([2]), ids([1]))));
    assert!(!reader.includes(&line(None, ids([1]), None)));
    assert!(!reader.includes(&line(None, None, ids([2]))));
    assert!(!reader.includes(&line(ids([1]), None, None)));
    reader.variants.names = names(2);
    reader.variants.selected = Some(1);
    assert!(reader.includes(&line(ids([1]), None, None)));
    assert!(!reader.includes(&line(ids([2]), None, None)));
}

#[test]
fn includes_with_groups_follows_each_groups_selection() {
    let catalog = BaseCatalog::default();
    let mut reader = reader(&catalog);
    reader.groups = BTreeMap::from([(1, BTreeMap::from([(2, BTreeSet::from([0]))]))]);
    reader.variants.names = names(3);
    reader.variants.selected = Some(3);
    reader.variants.groups = BTreeMap::from([(1, 2)]);
    let line = |variants, groups| LineSelection {
        variants,
        groups,
        ..LineSelection::default()
    };
    assert!(reader.includes(&line(ids([2]), ids([1]))));
    assert!(reader.includes(&line(ids([2]), ids([5, 1]))));
    assert!(!reader.includes(&line(ids([3]), ids([1]))));
    assert!(!reader.includes(&line(None, ids([1]))));
    assert!(!reader.includes(&line(ids([3]), None)));
    assert!(reader.includes(&line(None, None)));
}

#[test]
fn normalise_selections_clamps_the_version_and_independent_variant() {
    let catalog = BaseCatalog::default();
    let mut reader = reader(&catalog);
    reader
        .normalise_selections(&mut RequestBudget::default())
        .unwrap();
    assert_eq!(reader.variants.selected_version, None);
    reader.variants.versions = names(3);
    reader.variants.names = names(2);
    reader
        .normalise_selections(&mut RequestBudget::default())
        .unwrap();
    assert_eq!(reader.variants.selected_version, Some(3));
    assert_eq!(reader.variants.selected, Some(2));
    reader.variants.selected_version = Some(0);
    reader.variants.selected = Some(9);
    reader
        .normalise_selections(&mut RequestBudget::default())
        .unwrap();
    assert_eq!(reader.variants.selected_version, Some(1));
    assert_eq!(reader.variants.selected, Some(2));
}

#[test]
fn normalise_selections_gives_each_group_an_eligible_unused_variant() {
    let catalog = BaseCatalog::default();
    let mut reader = reader(&catalog);
    reader.variants.names = names(4);
    reader.variants.versions = names(2);
    reader.variants.selected_version = Some(2);
    let every = BTreeSet::from([0]);
    reader.groups = BTreeMap::from([
        (1, BTreeMap::from([(1, every.clone()), (2, every.clone())])),
        (
            2,
            BTreeMap::from([(1, every.clone()), (3, BTreeSet::from([1]))]),
        ),
        (
            3,
            BTreeMap::from([(1, every.clone()), (4, BTreeSet::from([2]))]),
        ),
        (4, BTreeMap::from([(1, every), (2, BTreeSet::from([2]))])),
        (5, BTreeMap::from([(9, BTreeSet::from([0]))])),
    ]);
    reader.variants.groups = BTreeMap::from([(1, 1), (2, 1), (3, 4), (7, 1)]);
    reader
        .normalise_selections(&mut RequestBudget::default())
        .unwrap();
    assert_eq!(
        reader.variants.groups,
        BTreeMap::from([(1, 1), (3, 4), (4, 2)])
    );
    assert_eq!(reader.variants.selected, None);
}

fn base(id: &str, name: &str, extra: &str) -> ItemBase {
    serde_json::from_str(&format!(
        r#"{{"id":"{id}","name":"{name}","type":"Helmet"{extra}}}"#
    ))
    .unwrap()
}

fn read(reader: &mut Reader<'_, '_>, line: &str) {
    let mut budget = RequestBudget::default();
    reader.read_mod_line(line, false, &mut budget).unwrap();
}

fn line(section: Section, text: &str, selection: LineSelection) -> ModLine {
    ModLine {
        section,
        text: text.into(),
        range: Some(0.5),
        flags: [].into(),
        tags: Vec::new(),
        selection,
        corrupted_range: None,
        order: None,
        augment: None,
        rune_effect: None,
        mods: Vec::new(),
        extra: None,
        value_scalar: 1.0,
        active: false,
        copies: 0,
    }
}

fn outcome(reader: &mut Reader<'_, '_>, name: &str, value: &str) -> &'static str {
    match reader.read_spec(name, value) {
        SpecOutcome::Consumed => "consumed",
        SpecOutcome::Read => "read",
        SpecOutcome::SkipNext => "skip next",
        SpecOutcome::Unknown => "unknown",
    }
}

#[test]
fn read_spec_stores_each_known_spec() {
    let jewel = serde_json::from_str(r#"{"id":"j","name":"Ruby","type":"Jewel"}"#).unwrap();
    let catalog = BaseCatalog::default();
    let mut r = reader(&catalog);
    r.base = Some(&jewel);
    #[rustfmt::skip]
    let specs = [
        ("Item Level", "82"), ("Requires Class", "Monk"), ("Quality", "+20%"),
        ("Quality (Life Modifiers)", "+5%"), ("Sockets", "S S-J"), ("Rune", "Iron Rune"),
        ("Radius", "Very Large 3"), ("Limited to", "1"), ("Level", "20"),
        ("Requires Level", "65"), ("League", "Dawn"), ("Crafted", "true"), ("Implicits", "2"),
        ("Has Alt Variant Two", "true"), ("Selected Alt Variant Three", "4"), ("Armour", "10"),
        ("Requires", "x"),
    ];
    for (name, value) in specs {
        assert_eq!(outcome(&mut r, name, value), "read", "{name}");
    }
    let numbers = (r.item_level, r.quality, r.limit, r.imported_level);
    assert_eq!(numbers, (Some(82.0), Some(20.0), Some(1.0), Some(20.0)));
    assert_eq!(r.level_requirement, Some(65.0));
    assert_eq!(r.class_restriction.as_deref(), Some("Monk"));
    assert_eq!((r.sockets, r.jewel_sockets), (2, 1));
    assert_eq!(r.runes, [Box::from("Iron Rune")]);
    assert_eq!(r.radius_label.as_deref(), Some("Very Large "));
    assert_eq!(r.league.as_deref(), Some("Dawn"));
    assert!(r.state.crafted);
    assert_eq!(
        (Some(r.implicit_count), r.stage),
        (Some(2.0), Stage::Explicit)
    );
    assert_eq!(r.alternates_enabled, [false, true, false, false, false]);
    assert_eq!(r.variants.alternates, [None, None, Some(4), None, None]);
    r.read_spec("LevelReq", "3");
    r.read_spec("Implicits", "x");
    assert_eq!(
        (r.level_requirement, Some(r.implicit_count)),
        (Some(3.0), Some(0.0))
    );
}

#[test]
fn read_spec_consumes_ids_and_skips_or_refuses_the_rest() {
    let catalog = BaseCatalog::default();
    let mut r = reader(&catalog);
    #[rustfmt::skip]
    let cases = [
        ("Unique ID", "1", "consumed"), ("Has Variants", "x", "skip next"),
        ("Selected Variants", "x", "skip next"), ("Bogus", "1", "unknown"),
        ("Radius", "1", "unknown"), ("Limited to", "1", "unknown"),
        ("Quality ( Modifiers)", "1", "unknown"),
    ];
    for (name, value, want) in cases {
        assert_eq!(outcome(&mut r, name, value), want, "{name}");
    }
    for value in ["2=Meta/A", "2 =Meta/B", "Meta/C", "3=", "4=Meta/D"] {
        assert_eq!(outcome(&mut r, "Base Type Id", value), "consumed");
    }
    let ids = [(2, "Meta/A".to_owned()), (4, "Meta/D".to_owned())];
    assert_eq!(r.base_type_ids, ids.into());
    assert_eq!(r.saved_base_id.as_deref(), Some("2 =Meta/B"));
}

#[test]
fn read_spec_reads_affix_flags_range_and_mod_id() {
    let catalog = BaseCatalog::default();
    let mut r = reader(&catalog);
    #[rustfmt::skip]
    let values = [
        "{fractured}{range:0.25}Life1", "{range:0.1,,0.9}Hybrid1", "Strength1", "None",
        "{range:x}Dex1", "{range:}Int1", "{crafted}{desecrated}{fractured}{crafted}{range:0.4}Multi1",
        "{desecrated}{bogus}{range:0.3}Other1",
    ];
    for value in values {
        r.read_spec("Prefix", value);
    }
    r.read_spec("Suffix", "Mana1");
    let affix = |mod_id: &str, range, flags: &[LineFlag]| Affix {
        mod_id: mod_id.into(),
        range,
        flags: flags.iter().copied().collect(),
    };
    let half = Some(AffixRange::All(0.5));
    let all = [LineFlag::Crafted, LineFlag::Desecrated, LineFlag::Fractured];
    assert_eq!(
        r.prefixes,
        [
            affix("Life1", Some(AffixRange::All(0.25)), &[LineFlag::Fractured]),
            affix("Hybrid1", Some(AffixRange::PerRoll(vec![0.1, 0.9])), &[]),
            affix("Strength1", half.clone(), &[]),
            affix("None", None, &[]),
            affix("Dex1", half.clone(), &[]),
            affix("{range:}Int1", half.clone(), &[]),
            affix("Multi1", Some(AffixRange::All(0.4)), &all),
            affix(
                "Other1",
                Some(AffixRange::All(0.3)),
                &[LineFlag::Desecrated]
            ),
        ]
    );
    assert_eq!(r.suffixes, [affix("Mana1", half, &[])]);
}

#[test]
fn read_mod_line_sorts_lines_into_sections_with_flags_and_ranges() {
    let catalog = BaseCatalog::default();
    let mut r = reader(&catalog);
    #[rustfmt::skip]
    let texts = [
        "{rune}+5 to Strength", "{rune}Bonded: +2 Strength",
        "{rune}{disabled}Bonded: +2 Strength", "{enchant}+1 Charm Slot", "Requires Class Monk",
        "Adds 3(1-9) Damage - Unscalable Value", "{range:0.2}+10 to Life (fractured)",
        "{desecrated}{mutated}x",
    ];
    for text in texts {
        read(&mut r, text);
    }
    let mut budget = RequestBudget::default();
    r.read_mod_line("z", true, &mut budget).unwrap();
    r.implicit_count = 6.0;
    read(&mut r, "w");
    read(&mut r, "v");
    let got: Vec<_> = r
        .lines_read
        .iter()
        .map(|l| (l.section, &*l.text, l.range))
        .collect();
    assert_eq!(
        got,
        [
            (Section::Rune, "+5 to Strength", Some(0.5)),
            (Section::Rune, "Bonded: +2 Strength", Some(0.5)),
            (Section::Enchant, "+1 Charm Slot", Some(0.5)),
            (Section::ClassRequirement, "Requires Class Monk", Some(0.5)),
            (Section::Explicit, "Adds (1-9) Damage", Some(0.25)),
            (Section::Explicit, "+10 to Life", Some(0.2)),
            (Section::Explicit, "x", Some(0.5)),
            (Section::Implicit, "z", Some(0.5)),
            (Section::Implicit, "w", Some(0.5)),
            (Section::Explicit, "v", Some(0.5)),
        ]
    );
    let flags = |at: usize| r.lines_read.get(at).unwrap().flags.clone();
    use LineFlag::{Disabled, Enchant, Implicit, Rune, Unscalable};
    assert_eq!(flags(0), [Rune, Enchant, Implicit].into());
    assert_eq!(flags(1), [Rune, Enchant, Implicit, Disabled].into());
    assert_eq!(flags(4), [Unscalable].into());
    let s = r.state;
    assert_eq!((s.desecrated, s.mutated, s.fractured), (true, true, true));
    assert_eq!(
        (r.implicit_like, r.found_implicit, r.found_explicit),
        (6, true, true)
    );
    assert_eq!(r.stage, Stage::Implicit);
}

#[test]
fn read_mod_line_in_game_mode_moves_through_the_parts() {
    let catalog = BaseCatalog::default();
    let mut r = reader(&catalog);
    r.mode = Mode::Game;
    for (from, to, found) in [
        (Stage::FindImplicit, Stage::Implicit, false),
        (Stage::Implicit, Stage::Implicit, false),
        (Stage::FindExplicit, Stage::Explicit, true),
        (Stage::Explicit, Stage::Explicit, true),
        (Stage::Done, Stage::Done, false),
    ] {
        (r.stage, r.found_explicit) = (from, false);
        read(&mut r, "+1 to Life");
        assert_eq!((r.stage, r.found_explicit), (to, found), "{from:?}");
    }
}

#[test]
fn read_mod_line_takes_a_base_line_the_selection_includes() {
    let bases = [
        base("a", "Iron Hat", ""),
        base("b", "Iron Hat", r#","hidden":true"#),
    ];
    let catalog = BaseCatalog::new(&bases);
    let mut r = reader(&catalog);
    r.name = "Kaom".to_owned();
    read(&mut r, "Superior Iron Hat");
    assert_eq!(r.base.map(|b| &*b.id), Some("a"));
    assert_eq!(
        (r.base_name.as_deref(), r.title.as_deref()),
        (Some("Iron Hat"), Some("Kaom"))
    );
    assert_eq!(r.candidates.map(<[_]>::len), Some(2));

    let mut r = reader(&catalog);
    (r.variants.selected, r.variants.selected_base) = (Some(1), Some(2));
    read(&mut r, "{variant:2}Iron Hat (Old)");
    read(&mut r, "{base:1}Iron Hat");
    assert!(r.base.is_none() && r.lines_read.is_empty());

    r.variants.versions = names(2);
    r.variants.selected_version = Some(2);
    read(&mut r, "{version:1}Iron Hat");
    assert!(r.base.is_none());
    read(&mut r, "{version:2}Iron Hat");
    assert!(r.base.is_some());
    read(&mut r, "Iron Cap");
    assert_eq!(r.lines_read.len(), 1);
}

#[test]
fn read_mod_line_finds_a_magic_items_base_inside_its_name() {
    let bases = [
        base("a", "Iron Hat", ""),
        base("e1", "Energy Blade One Handed", ""),
        base("e2", "Energy Blade Two Handed", ""),
    ];
    let catalog = BaseCatalog::new(&bases);
    let mut r = reader(&catalog);
    r.rarity = Rarity::Magic;
    r.name = "Sturdy Iron Hat of Life (x)".to_owned();
    read(&mut r, "Sturdy Iron Hat of Life (x)");
    assert_eq!(r.base.map(|b| &*b.id), Some("a"));
    assert_eq!(
        (&*r.name_prefix, &*r.name_suffix),
        ("Sturdy ", " of Life (x)")
    );
    assert_eq!(
        (&*r.name, r.title.as_deref()),
        ("Sturdy Iron Hat of Life", None)
    );
    for (class, id) in [("One Hand Sword", "e1"), ("Two Hand Sword", "e2")] {
        let mut r = reader(&catalog);
        (r.rarity, r.item_class) = (Rarity::Normal, Some(class));
        r.name = "Energy Blade".to_owned();
        read(&mut r, "Energy Blade");
        assert_eq!(r.base.map(|b| &*b.id), Some(id));
    }
    let mut r = reader(&catalog);
    (r.rarity, r.name) = (Rarity::Magic, "Sturdy Iron Hat".to_owned());
    let mut budget = RequestBudget::new(BudgetLimits::zero().with(Counter::Iterations, 2));
    let got = r.read_mod_line("Sturdy Iron Hat", false, &mut budget);
    assert!(matches!(got, Err(ItemError::Budget(_))));
}

#[test]
fn finish_without_a_base_is_no_base() {
    let catalog = BaseCatalog::default();
    assert!(matches!(finished(reader(&catalog)), Err(ItemError::NoBase)));
}

#[test]
fn finish_settles_name_selections_sockets_quality_and_lines() {
    let hat = base("a", "Iron Hat", r#","quality":20"#);
    let catalog = BaseCatalog::default();
    let mut r = reader(&catalog);
    (r.base, r.base_name) = (Some(&hat), Some("Iron Hat (Old)".to_owned()));
    r.title = Some("Kaom".to_owned());
    r.runes = vec!["Iron Rune".into()];
    r.variants.names = names(3);
    r.variants.alternates = [Some(5), None, Some(2), None, None];
    r.alternates_enabled = [true, true, false, false, false];
    (r.variants.selected_version, r.variants.selected_base) = (Some(1), Some(1));
    r.variants.groups = [(1, 1)].into();
    let first = LineSelection {
        variants: ids([1]),
        ..LineSelection::default()
    };
    r.lines_read = vec![
        line(Section::Explicit, "x", first.clone()),
        line(Section::Implicit, "y", LineSelection::default()),
    ];
    let item = finished(r).unwrap();
    assert_eq!(
        (&*item.name, &*item.base_name),
        ("Kaom, Iron Hat", "Iron Hat (Old)")
    );
    let v = &item.variants;
    assert_eq!(v.selected, Some(3));
    assert_eq!(v.alternates, [Some(3), Some(3), None, None, None]);
    assert_eq!((v.selected_version, v.selected_base), (None, None));
    assert!(v.groups.is_empty() && item.runes.is_empty());
    assert_eq!(item.quality, Some(0.0));
    let mut implicit = line(Section::Implicit, "y", LineSelection::default());
    implicit.active = true;
    implicit.copies = 1;
    assert_eq!(item.lines, [implicit, line(Section::Explicit, "x", first)]);
}

#[test]
fn finish_keeps_runes_on_socketable_bases_and_selections_with_versions() {
    let wand = base("w", "Wand", r#","tags":{"wand":true}"#);
    let catalog = BaseCatalog::default();
    let mut r = reader(&catalog);
    (r.base, r.base_name) = (Some(&wand), Some("Wand".to_owned()));
    r.name = "Wand".to_owned();
    r.runes = vec!["Iron Rune".into()];
    r.variants.versions = names(1);
    r.variants.selected = Some(2);
    r.variants.alternates = [Some(4), None, None, None, None];
    r.alternates_enabled = [true, false, false, false, false];
    let item = finished(r).unwrap();
    assert_eq!(
        (&*item.name, item.title, item.quality),
        ("Wand", None, None)
    );
    assert_eq!(item.runes, [Box::from("Iron Rune")]);
    assert_eq!(item.variants.selected, None);
    assert_eq!(item.variants.alternates, [Some(4), None, None, None, None]);
}

#[test]
fn finish_trims_and_pads_crafted_affixes_to_the_rarity() {
    let hat = base("a", "Iron Hat", "");
    let jewel: ItemBase =
        serde_json::from_str(r#"{"id":"j","name":"Ruby","type":"Jewel"}"#).unwrap();
    let abyss: ItemBase =
        serde_json::from_str(r#"{"id":"b","name":"Ghastly Eye","type":"Jewel","subType":"Abyss"}"#)
            .unwrap();
    let empty = Affix {
        mod_id: "None".into(),
        range: None,
        flags: BTreeSet::new(),
    };
    let cases = [
        (Rarity::Magic, &hat, false, true, 1, true),
        (Rarity::Rare, &hat, false, true, 3, true),
        (Rarity::Rare, &jewel, true, true, 2, true),
        (Rarity::Rare, &abyss, false, true, 2, true),
        (Rarity::Rare, &abyss, true, true, 3, true),
        (Rarity::Unique, &hat, false, true, 2, false),
        (Rarity::Rare, &hat, false, false, 2, false),
    ];
    for (rarity, item_base, corrupted, crafted, count, still_crafted) in cases {
        let catalog = BaseCatalog::default();
        let mut r = reader(&catalog);
        (r.base, r.base_name) = (Some(item_base), Some(item_base.name.to_string()));
        (r.rarity, r.state.corrupted, r.state.crafted) = (rarity, corrupted, crafted);
        r.prefixes = vec![empty.clone(), empty.clone()];
        let item = finished(r).unwrap();
        let got = (item.prefixes.len(), item.suffixes.len(), item.state.crafted);
        let want_suffixes = if still_crafted { count } else { 0 };
        assert_eq!(
            got,
            (count, want_suffixes, still_crafted),
            "{rarity:?} {}",
            item.base
        );
    }
}

#[test]
fn finish_picks_the_saved_base_else_the_best_fitting_candidate() {
    let bases = [
        base(
            "p",
            "Hat",
            r#","implicitLines":["+8 to Mana"],"req":{"level":5,"str":15,"dex":7}"#,
        ),
        base(
            "q",
            "Hat",
            r#","implicitLines":["+(10-20) to Life"],"req":{"level":10}"#,
        ),
    ];
    let catalog = BaseCatalog::new(&bases);
    let candidates = catalog.named("Hat").unwrap();
    let chosen = |implicit: &str, edit: fn(&mut Reader<'_, '_>)| {
        let mut r = reader(&catalog);
        (r.base, r.candidates) = (candidates.first().copied(), Some(candidates));
        r.base_name = Some("Hat".to_owned());
        r.lines_read = vec![line(Section::Implicit, implicit, LineSelection::default())];
        edit(&mut r);
        finished(r).unwrap().base
    };
    let life = "{tags:life}+15 to Life";
    assert_eq!(&*chosen(life, |_| {}), "q");
    assert_eq!(&*chosen("+1.5 to Mana", |_| {}), "p");
    assert_eq!(
        &*chosen("+1.5 to Mana", |r| r.saved_base_id = Some("q".into())),
        "q"
    );
    let by_type_id = |r: &mut Reader<'_, '_>| {
        (r.variants.bases, r.variants.selected_base) = (names(2), Some(2));
        r.base_type_ids = [(2, "q".to_owned())].into();
    };
    assert_eq!(&*chosen("+1.5 to Mana", by_type_id), "q");
    assert_eq!(&*chosen("x", |r| r.imported_level = Some(10.0)), "q");
    assert_eq!(&*chosen(life, |r| r.level_requirement = Some(5.0)), "p");
    let dex = |r: &mut Reader<'_, '_>| {
        r.attribute_requirements = [("dex".to_owned(), 7.0), ("foo".to_owned(), 1.0)].into();
    };
    assert_eq!(&*chosen(life, dex), "p");
    let strength =
        |r: &mut Reader<'_, '_>| r.attribute_requirements = [("str".to_owned(), 15.0)].into();
    assert_eq!(&*chosen(life, strength), "p");
}

#[test]
fn read_mod_line_searches_an_unchanged_name_for_a_base_once() {
    let bases = [base("a", "Iron Hat", "")];
    let catalog = BaseCatalog::new(&bases);
    let mut r = reader(&catalog);
    (r.rarity, r.name) = (Rarity::Magic, "Sturdy Cap".to_owned());
    let mut budget = RequestBudget::new(BudgetLimits::default().with(Counter::Iterations, 10));
    for text in ["+1 to Life", "+2 to Life"] {
        r.read_mod_line(text, false, &mut budget).unwrap();
    }
    assert_eq!((r.base, r.lines_read.len()), (None, 2));
    r.name = "Sturdy Hat".to_owned();
    let again = r.read_mod_line("+3 to Life", false, &mut budget);
    assert!(matches!(again, Err(ItemError::Budget(_))));
}

#[test]
fn keeps_unparsed_follows_the_mode_and_the_part_of_the_paste() {
    let bases = [base("a", "Iron Hat", r#","subType":"Armour""#)];
    let catalog = BaseCatalog::new(&bases);
    let mut r = reader(&catalog);
    assert!(!r.keeps_unparsed("x"));
    r.found_explicit = true;
    assert!(r.keeps_unparsed("x"));
    (r.mode, r.base, r.name) = (Mode::Game, bases.first(), "Kaom".to_owned());
    #[rustfmt::skip]
    let cases = [
        (Stage::Implicit, "x", true, Stage::Implicit), (Stage::Explicit, "x", true, Stage::Explicit),
        (Stage::FindImplicit, "x", true, Stage::FindImplicit),
        (Stage::FindImplicit, "Iron Hat", false, Stage::FindImplicit),
        (Stage::FindImplicit, "Kaom", false, Stage::FindImplicit),
        (Stage::FindImplicit, "Two-Toned Boots", false, Stage::FindImplicit),
        (Stage::FindImplicit, "Helmet", false, Stage::FindImplicit),
        (Stage::FindImplicit, "Armour Helmet", false, Stage::FindImplicit),
        (Stage::FindExplicit, "x", false, Stage::Done), (Stage::Done, "x", false, Stage::Done),
    ];
    for (stage, text, kept, after) in cases {
        r.stage = stage;
        assert_eq!(
            (r.keeps_unparsed(text), r.stage),
            (kept, after),
            "{stage:?} {text}"
        );
    }
}

#[test]
fn catalyst_scalar_carapace_raises_energy_shield_lines_by_their_underscored_tag() {
    let catalog = BaseCatalog::default();
    let mut r = reader(&catalog);
    (r.catalyst, r.catalyst_quality) = (Some(Catalyst::Carapace), Some(20.0));
    let tagged = |tag: &str| r.catalyst_scalar(&[].into(), &[Box::from(tag)]);
    assert_eq!(
        (Some(tagged("energy_shield")), Some(tagged("energyshield"))),
        (Some(1.2), Some(1.0))
    );
}

#[test]
fn catalyst_scalar_raises_lines_tagged_with_the_catalysts_kind() {
    let catalog = BaseCatalog::default();
    let mut r = reader(&catalog);
    let life = [Box::from("life")];
    assert_eq!(Some(r.catalyst_scalar(&[].into(), &life)), Some(1.0));
    for catalyst in Catalyst::ALL {
        let kind = catalyst.kind().to_ascii_lowercase();
        let tag = catalyst.tags().iter().find(|tag| tag.starts_with(&kind));
        assert!(tag.is_some(), "{catalyst:?}");
    }
    (r.catalyst, r.catalyst_quality) = (Some(Catalyst::Flesh), Some(10.0));
    assert_eq!(Some(r.catalyst_scalar(&[].into(), &life)), Some(1.1));
    let unscalable = [LineFlag::Unscalable].into();
    assert_eq!(Some(r.catalyst_scalar(&unscalable, &life)), Some(1.0));
    assert_eq!(Some(r.catalyst_scalar(&[].into(), &[])), Some(1.0));
    assert_eq!(
        Some(r.catalyst_scalar(&[].into(), &[Box::from("mana")])),
        Some(1.0)
    );
}
