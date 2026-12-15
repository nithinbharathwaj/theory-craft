//! Reading item text into an [`Item`].
//!
//! Behaviour reference: Classes/Item.lua ItemClass:ParseRaw, ResolveBaseCandidate,
//! NormaliseQuality, CheckModLineVariant, NormaliseVariantSelections @ 868135ae

use std::collections::{BTreeMap, BTreeSet};
use std::mem::size_of;

use tc_data::ItemBase;

mod finish;
mod grammar;
mod lines;
mod select;
mod spec;

use crate::catalog::BaseCatalog;
use crate::model::{Affix, ItemState, LineSelection, ModLine, Rarity, Variants};

/// The line that separates the parts of a pasted item.
const SEPARATOR: &str = "--------";

/// The alternate variant slots: the spec that enables each and the one that selects it.
const ALTERNATES: [(&str, &str); 5] = [
    ("Has Alt Variant", "Selected Alt Variant"),
    ("Has Alt Variant Two", "Selected Alt Variant Two"),
    ("Has Alt Variant Three", "Selected Alt Variant Three"),
    ("Has Alt Variant Four", "Selected Alt Variant Four"),
    ("Has Alt Variant Five", "Selected Alt Variant Five"),
];

/// Specs that only describe the item, which reading leaves aside.
const IGNORED_SPECS: [&str; 33] = [
    "Charm Slots",
    "Spirit",
    "Version",
    "Variant",
    "Base Variant",
    "Selected Version",
    "Selected Variant Group",
    "Selected Variant",
    "Selected Base Variant",
    "Talisman Tier",
    "Armour",
    "Evasion Rating",
    "Evasion",
    "Energy Shield",
    "Ward",
    "Runic Ward",
    "Allow Duplicate Variants",
    "Implicit",
    "Unreleased",
    "Upgrade",
    "Source",
    "Cluster Jewel Skill",
    "Cluster Jewel Node Count",
    "Catalyst",
    "CatalystQuality",
    "Note",
    "Critical Hit Range",
    "Attacks per Second",
    "Weapon Range",
    "Critical Hit Chance",
    "Physical Damage",
    "Elemental Damage",
    "Chaos Damage",
];

/// More weapon and armour properties a pasted item lists.
const MORE_IGNORED_SPECS: [&str; 7] = [
    "Fire Damage",
    "Cold Damage",
    "Lightning Damage",
    "Reload Time",
    "Chance to Block",
    "Block chance",
    "Requires",
];

/// The bytes one line may allocate while it is read, beyond its length times
/// [`BYTES_PER_TEXT_BYTE`]: its mod line, its selection tags and the growth of the lists that
/// hold them.
const BYTES_PER_LINE: usize = 2 * (size_of::<ModLine>() + size_of::<Option<LineSelection>>()) + 256;

/// The bytes reading may allocate per byte of cleaned text: the cleaned copy, the unescaped
/// lines, the rewritten copies of a line alive at once and the ids and tags read from it.
const BYTES_PER_TEXT_BYTE: usize = 32;

/// How many times reading walks the lines.
const PASSES: usize = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    /// Text with a `Rarity:` line, as the game and PoB write it.
    Game,
    /// Text without one, as wiki-style databases hold it.
    Wiki,
}

/// Where reading is among a pasted item's parts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    FindImplicit,
    Implicit,
    FindExplicit,
    Explicit,
    Done,
}

/// What a spec line did.
enum SpecOutcome {
    /// It is fully read; the line is nothing else.
    Consumed,
    /// It is read, and may still be a mod line.
    Read,
    /// It is read, and the line after it is skipped.
    SkipNext,
    /// No spec has this name: the line is an explicit mod with a colon.
    Unknown,
}

/// The item while its lines are read.
struct Reader<'k, 'c> {
    bases: &'k BaseCatalog<'c>,
    lines: &'k [String],
    at: usize,
    mode: Mode,
    stage: Stage,
    found_explicit: bool,
    found_implicit: bool,
    in_granted_skills: bool,
    check_section: bool,
    item_class: Option<&'k str>,
    rarity: Rarity,
    name: String,
    name_prefix: String,
    name_suffix: String,
    title: Option<String>,
    base: Option<&'c ItemBase>,
    base_name: Option<String>,
    candidates: Option<&'k [&'c ItemBase]>,
    quality: Option<f64>,
    item_level: Option<f64>,
    state: ItemState,
    sockets: u32,
    jewel_sockets: u32,
    runes: Vec<Box<str>>,
    variants: Variants,
    alternates_enabled: [bool; 5],
    /// Variant group → variant → the versions it is offered in, 0 for every version.
    groups: BTreeMap<u32, BTreeMap<u32, BTreeSet<u32>>>,
    tagged: Vec<Option<LineSelection>>,
    prefixes: Vec<Affix>,
    suffixes: Vec<Affix>,
    league: Option<String>,
    limit: Option<f64>,
    radius_label: Option<String>,
    class_restriction: Option<String>,
    lines_read: Vec<ModLine>,
    implicit_count: f64,
    implicit_like: usize,
    saved_base_id: Option<String>,
    base_type_ids: BTreeMap<u32, String>,
    level_requirement: Option<f64>,
    imported_level: Option<f64>,
    attribute_requirements: BTreeMap<String, f64>,
}

impl<'k, 'c> Reader<'k, 'c> {
    fn new(bases: &'k BaseCatalog<'c>, lines: &'k [String]) -> Self {
        Self {
            bases,
            lines,
            at: 0,
            mode: Mode::Wiki,
            stage: Stage::FindImplicit,
            found_explicit: false,
            found_implicit: false,
            in_granted_skills: false,
            check_section: false,
            item_class: None,
            rarity: Rarity::Unique,
            name: "?".to_owned(),
            name_prefix: String::new(),
            name_suffix: String::new(),
            title: None,
            base: None,
            base_name: None,
            candidates: None,
            quality: None,
            item_level: None,
            state: ItemState::default(),
            sockets: 0,
            jewel_sockets: 0,
            runes: Vec::new(),
            variants: Variants::default(),
            alternates_enabled: [false; 5],
            groups: BTreeMap::new(),
            tagged: Vec::new(),
            prefixes: Vec::new(),
            suffixes: Vec::new(),
            league: None,
            limit: None,
            radius_label: None,
            class_restriction: None,
            lines_read: Vec::new(),
            implicit_count: 0.0,
            implicit_like: 0,
            saved_base_id: None,
            base_type_ids: BTreeMap::new(),
            level_requirement: None,
            imported_level: None,
            attribute_requirements: BTreeMap::new(),
        }
    }
}

#[cfg(test)]
mod tests;
