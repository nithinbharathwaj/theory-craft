use std::collections::{BTreeMap, BTreeSet};

use super::Reader;
use super::grammar::{
    attribute_requirements, group_selection, in_list, is_reminder, level_requirement, rarity_word,
    selection_number, skill_line_matches, variant_name, without_braces,
};
use super::select::allows;
use crate::catalog::BaseCatalog;
use crate::model::{IdSet, LineSelection};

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
    let mut reader = Reader::new(&catalog, &[]);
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
    let mut reader = Reader::new(&catalog, &[]);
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
    let mut reader = Reader::new(&catalog, &[]);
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
    let mut reader = Reader::new(&catalog, &[]);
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
    let mut reader = Reader::new(&catalog, &[]);
    reader.normalise_selections();
    assert_eq!(reader.variants.selected_version, None);
    reader.variants.versions = names(3);
    reader.variants.names = names(2);
    reader.normalise_selections();
    assert_eq!(reader.variants.selected_version, Some(3));
    assert_eq!(reader.variants.selected, Some(2));
    reader.variants.selected_version = Some(0);
    reader.variants.selected = Some(9);
    reader.normalise_selections();
    assert_eq!(reader.variants.selected_version, Some(1));
    assert_eq!(reader.variants.selected, Some(2));
}

#[test]
fn normalise_selections_gives_each_group_an_eligible_unused_variant() {
    let catalog = BaseCatalog::default();
    let mut reader = Reader::new(&catalog, &[]);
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
    reader.normalise_selections();
    assert_eq!(
        reader.variants.groups,
        BTreeMap::from([(1, 1), (3, 4), (4, 2)])
    );
    assert_eq!(reader.variants.selected, None);
}
