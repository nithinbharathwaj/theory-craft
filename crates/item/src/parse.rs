//! Reading item text into an [`Item`].
//!
//! Behaviour reference: Classes/Item.lua ItemClass:ParseRaw, ResolveBaseCandidate,
//! NormaliseQuality, CheckModLineVariant, NormaliseVariantSelections @ 868135ae

use std::collections::{BTreeMap, BTreeSet};
use std::mem::size_of;

use tc_core::budget::Counter;
use tc_core::{ModSource, RequestBudget};
use tc_data::ItemBase;

mod advanced;
mod finish;
mod grammar;
mod infer;
mod lines;
mod magnitude;
mod mods;
mod rebuild;
mod select;
mod spec;

use grammar::{
    AffixKind, affix_limit_change, attribute_requirements, group_selection, in_list,
    is_flask_property, is_reminder, level_requirement, rarity_word, selection_number,
    skill_line_matches, variant_name, without_braces,
};

use crate::affixes::{AffixCatalog, Candidate};
use crate::catalog::BaseCatalog;
use crate::model::{
    Affix, Catalyst, Item, ItemDiagnostic, ItemState, LineSelection, ModLine, Rarity, Variants,
};
use crate::modline;
use crate::order::StatOrder;
use crate::range::Rolls;
use crate::runes::{AugmentOverrides, RuneCatalog};
use crate::text;
use crate::{ItemData, ItemError, Limits};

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

/// A bound on how many times reading scans each byte of the text: cleaning's passes, unescaping,
/// and the linear scans each line gets (markers, rolls, ranges, requirements, specs).
const SCANS_PER_BYTE: usize = 64;

/// The bytes one variant group entry holds: its node in the group's map and its version set.
const BYTES_PER_GROUP_ENTRY: usize = 96;

/// The bytes one version adds to a variant group entry's set.
const BYTES_PER_GROUP_VERSION: usize = 32;

pub(crate) fn parse(
    text: &str,
    data: &ItemData<'_>,
    mods: &dyn ModSource,
    limits: &Limits,
    budget: &mut RequestBudget,
) -> Result<Item, ItemError> {
    parse_on(
        &Input {
            text,
            data,
            mods,
            limits,
        },
        None,
        budget,
    )
}

/// What an item is read from.
struct Input<'k, 'c> {
    text: &'k str,
    data: &'k ItemData<'c>,
    mods: &'k dyn ModSource,
    limits: &'k Limits,
}

/// Reads `input`'s item, on the base of id `forced_base` when it names one of the same-named
/// bases the item's base line finds (PoB's `forcedBaseId`).
fn parse_on(
    input: &Input<'_, '_>,
    forced_base: Option<&str>,
    budget: &mut RequestBudget,
) -> Result<Item, ItemError> {
    let Input {
        text,
        data,
        mods,
        limits,
    } = *input;
    if text.len() > limits.max_text_bytes {
        return Err(ItemError::TooLarge {
            max: limits.max_text_bytes,
        });
    }
    budget.reserve_bytes(text.len().saturating_mul(2))?;
    budget.charge_iter(
        Counter::Iterations,
        text.len().saturating_mul(SCANS_PER_BYTE),
    )?;
    let clean = text::sanitise(text.as_bytes());
    let clean = String::from_utf8_lossy(&clean);
    let count = text::lines(&clean).count();
    if count > limits.max_lines {
        return Err(ItemError::TooManyLines {
            max: limits.max_lines,
        });
    }
    budget.charge_iter(Counter::Iterations, count.saturating_mul(PASSES))?;
    let per_line = count.saturating_mul(BYTES_PER_LINE);
    budget
        .reserve_bytes(per_line.saturating_add(clean.len().saturating_mul(BYTES_PER_TEXT_BYTE)))?;
    let lines: Vec<String> = text::lines(&clean).map(text::unescape).collect();
    let rolls = Rolls {
        scalability: data.scalability,
        precision: &data.precision,
        source: mods,
    };
    let mut reader = Reader::new(data, rolls, &lines);
    reader.saved_base_id = forced_base.map(str::to_owned);
    reader.header();
    reader.read_selections(budget)?;
    reader.read_body(budget)?;
    reader.finish(input, budget)
}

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

/// The weapon stats a pasted item's spec lines report, PoB's `reportedWeaponStats`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct ReportedWeapon {
    /// `Attacks per Second`.
    attack_rate: Option<f64>,
    /// `Critical Hit Chance`.
    crit_chance: Option<f64>,
    /// `Physical Damage`: the lowest and highest hits.
    physical: Option<(f64, f64)>,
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
    /// The stat order of the unique mods' lines.
    orders: &'k StatOrder,
    affixes: &'k AffixCatalog<'c>,
    /// The runes and soul cores.
    rune_catalog: &'k RuneCatalog<'c>,
    /// The affixes the last affix header named, until a mod line takes one.
    pending: Vec<Candidate<'c>>,
    open_affix: Option<lines::OpenAffix>,
    rolls: Rolls<'k>,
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
    /// What the lines read so far say of the item's augment types.
    augment_overrides: AugmentOverrides,
    variants: Variants,
    alternates_enabled: [bool; 5],
    allow_duplicate_variants: bool,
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
    /// The weapon stats a pasted item reports, which tell same-named weapon bases apart.
    reported_weapon: ReportedWeapon,
    /// The name the base search inside the name last ran on, and what it found.
    name_match: Option<(String, Option<lines::NameMatch>)>,
    /// The last advanced copy affix header's markers, put before each line after it.
    line_prefix: String,
    /// What the last advanced copy affix header puts after each line.
    line_postfix: &'static str,
    /// The base's flask buff lines not yet met, once a base line sets the base: the first
    /// line equal to each is the base's property, not a mod.
    flask_buffs: Option<BTreeSet<&'c str>>,
    /// The same for a charm's buff lines.
    charm_buffs: Option<BTreeSet<&'c str>>,
    catalyst: Option<Catalyst>,
    catalyst_quality: Option<f64>,
    /// The changes the lines make to the prefixes and suffixes allowed, if any does.
    prefix_limit: Option<i64>,
    suffix_limit: Option<i64>,
    /// The lines the mod source had no answer for.
    unanswered: Vec<Box<str>>,
    /// The choices PoB may have made differently.
    diagnostics: Vec<ItemDiagnostic>,
    /// The magnitude lines read, in text order.
    magnitudes: Vec<magnitude::Magnitude>,
    /// Whether the text is an advanced copy: it has an affix header or a `{range:…}` tag.
    advanced_copy: bool,
}

impl<'k, 'c> Reader<'k, 'c> {
    fn new(data: &'k ItemData<'c>, rolls: Rolls<'k>, lines: &'k [String]) -> Self {
        Self {
            bases: &data.bases,
            orders: &data.stat_order,
            affixes: &data.affixes,
            rune_catalog: &data.runes,
            pending: Vec::new(),
            open_affix: None,
            rolls,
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
            augment_overrides: AugmentOverrides::default(),
            variants: Variants::default(),
            alternates_enabled: [false; 5],
            allow_duplicate_variants: false,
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
            reported_weapon: ReportedWeapon::default(),
            name_match: None,
            line_prefix: String::new(),
            line_postfix: "",
            flask_buffs: None,
            charm_buffs: None,
            catalyst: None,
            catalyst_quality: None,
            prefix_limit: None,
            suffix_limit: None,
            unanswered: Vec::new(),
            diagnostics: Vec::new(),
            magnitudes: Vec::new(),
            advanced_copy: false,
        }
    }

    fn line(&self, at: usize) -> Option<&'k str> {
        self.lines.get(at).map(String::as_str)
    }

    /// The item class, rarity and name lines.
    fn header(&mut self) {
        if let Some(line) = self.line(self.at)
            && line.starts_with("Item Class:")
        {
            self.item_class = Some(line);
            self.at += 1;
        }
        if let Some(word) = self.line(self.at).and_then(rarity_word) {
            self.mode = Mode::Game;
            if let Some(rarity) = Rarity::from_word(word) {
                self.rarity = rarity;
            }
            if self.rarity == Rarity::Unique && self.lines.iter().any(|l| l.contains("Foil Unique"))
            {
                self.rarity = Rarity::Relic;
            }
            self.at += 1;
        }
        if self.line(self.at) == Some(SEPARATOR) {
            self.at += 1;
        }
        let Some(name) = self.line(self.at) else {
            return;
        };
        let mut unidentified = self.lines.iter().any(|l| l == "Unidentified");
        self.name = name.to_owned();
        if self.rarity == Rarity::Unique
            && let Some(base) = self.bases.lookup(name)
            && self
                .line(self.at + 1)
                .and_then(|next| self.bases.lookup(next))
                .is_none()
        {
            unidentified = true;
            "Unidentified item".clone_into(&mut self.name);
            self.base_name = Some(base.name.to_string());
            self.base = Some(base);
        }
        if !(matches!(self.rarity, Rarity::Normal | Rarity::Magic) || unidentified) {
            self.at += 1;
        }
    }

    /// The variant, version and base variant specs and every line's selection tags, which
    /// apply before any line is read.
    fn read_selections(&mut self, budget: &mut RequestBudget) -> Result<(), ItemError> {
        for line in self.lines {
            if let Some((name, value)) = text::spec(line) {
                self.selection_spec(name, value);
            }
            self.tagged.push(modline::selection_tags(line));
        }
        for tags in self.tagged.iter().flatten() {
            let (Some(groups), Some(variants)) = (&tags.groups, &tags.variants) else {
                continue;
            };
            if variants.is_empty() {
                continue;
            }
            let pairs = groups.len().saturating_mul(variants.len());
            let versions_each = tags
                .versions
                .as_ref()
                .map_or(1, |listed| listed.len().max(1));
            budget.charge_iter(Counter::Iterations, pairs.saturating_mul(versions_each))?;
            budget.reserve_bytes(pairs.saturating_mul(
                BYTES_PER_GROUP_ENTRY + versions_each.saturating_mul(BYTES_PER_GROUP_VERSION),
            ))?;
            for &group in groups {
                let group = self.groups.entry(group).or_default();
                for &variant in variants {
                    if !in_list(variant, self.variants.names.len()) {
                        continue;
                    }
                    let versions = group.entry(variant).or_default();
                    match &tags.versions {
                        Some(listed) => versions.extend(
                            listed
                                .iter()
                                .filter(|&&v| in_list(v, self.variants.versions.len())),
                        ),
                        None => {
                            versions.insert(0);
                        }
                    }
                }
            }
        }
        if self.uses_versions_or_groups() {
            self.normalise_selections(budget)?;
        }
        Ok(())
    }

    fn selection_spec(&mut self, name: &str, value: &str) {
        let variants = &mut self.variants;
        match name {
            "Version" => variants.versions.push(value.into()),
            "Base Variant" => {
                variants.selected_base.get_or_insert(1);
                variants.bases.push(value.into());
            }
            "Variant" => variants.names.push(variant_name(value).into()),
            "Selected Version" => variants.selected_version = selection_number(value),
            "Selected Variant" => variants.selected = selection_number(value),
            "Selected Base Variant" => variants.selected_base = selection_number(value),
            "Allow Duplicate Variants" => self.allow_duplicate_variants = value == "true",
            "Selected Variant Group" => {
                if let Some((group, variant)) = group_selection(value) {
                    variants.groups.insert(group, variant);
                }
            }
            _ => {}
        }
    }

    fn read_body(&mut self, budget: &mut RequestBudget) -> Result<(), ItemError> {
        while let Some(line) = self.line(self.at) {
            match line {
                _ if take(&mut self.flask_buffs, line) || take(&mut self.charm_buffs, line) => {}
                SEPARATOR => {
                    self.open_affix = None;
                    self.line_prefix.clear();
                    self.line_postfix = "";
                    self.check_section = true;
                    self.in_granted_skills = false;
                }
                "Sanctified" => self.state.sanctified = true,
                "Mirrored" => self.state.mirrored = true,
                "Corrupted" => self.state.corrupted = true,
                "Twice Corrupted" => {
                    self.state.corrupted = true;
                    self.state.double_corrupted = true;
                }
                "Desecrated Prefix" | "Desecrated Suffix" => self.state.desecrated = true,
                "Requirements:" => {}
                _ if is_reminder(line) => {
                    while self.line(self.at).is_some_and(|l| !l.ends_with(')')) {
                        self.at += 1;
                    }
                }
                _ if self.base.is_some_and(|base| base.flask.is_some())
                    && is_flask_property(line) => {}
                _ if line.starts_with("{ ") => {
                    self.advanced_copy = true;
                    self.state.crafted = true;
                    self.open_affix = None;
                    let header = advanced::header(line, self.base.is_some());
                    self.line_prefix.clear();
                    if let (Some(affix), Some(base)) = (header.affix, self.base) {
                        budget.charge_iter(Counter::Iterations, line.len())?;
                        self.pending = self.affixes.candidates(base, &self.name, affix);
                        if self.pending.is_empty() {
                            // A veiled or other custom mod: its lines are kept as they are.
                            self.line_prefix.push_str("{custom}");
                        }
                    }
                    self.line_prefix.push_str(&header.prefix);
                    self.line_postfix = header.postfix;
                }
                _ => {
                    let skip_next = if self.line_prefix.is_empty() && self.line_postfix.is_empty() {
                        self.read_line(line, budget)?
                    } else {
                        let added = self.line_prefix.len() + self.line_postfix.len();
                        budget.charge_iter(
                            Counter::Iterations,
                            added.saturating_mul(SCANS_PER_BYTE),
                        )?;
                        budget.reserve_bytes(added.saturating_mul(BYTES_PER_TEXT_BYTE))?;
                        let line = format!("{}{line}{}", self.line_prefix, self.line_postfix);
                        self.read_line(&line, budget)?
                    };
                    if skip_next {
                        self.at += 1;
                    }
                }
            }
            self.at += 1;
        }
        Ok(())
    }

    /// Reads a line that is a spec, a base or a mod; `true` when the next line is skipped.
    fn read_line(&mut self, line: &str, budget: &mut RequestBudget) -> Result<bool, ItemError> {
        let base_implicit =
            self.mode == Mode::Game && !self.state.crafted && self.is_base_implicit(line);
        if self.check_section {
            self.change_section(line, base_implicit);
        }
        if let Some(level) = level_requirement(line) {
            self.level_requirement = Some(level);
            self.attribute_requirements
                .extend(attribute_requirements(line));
            return Ok(false);
        }
        let spec = text::spec(line);
        let mut skip_next = false;
        if let Some((name, value)) = spec {
            match self.read_spec(name, value) {
                SpecOutcome::Consumed => return Ok(false),
                SpecOutcome::Read => {}
                SpecOutcome::SkipNext => skip_next = true,
                SpecOutcome::Unknown => {
                    let in_name = self.name.contains(&name.replace(['(', ')'], ""))
                        && self.name.contains(value);
                    if !base_implicit && !self.in_granted_skills && !in_name {
                        self.found_explicit = true;
                        self.stage = Stage::Explicit;
                    }
                }
            }
        }
        if line == "Prefixes:" {
            self.found_explicit = true;
            self.stage = Stage::Explicit;
        }
        if spec.is_none() || self.found_explicit || self.found_implicit || base_implicit {
            skip_next |= self.read_mod_line(line, base_implicit, budget)?;
        }
        Ok(skip_next)
    }

    /// Adds the change a mod line makes to the affixes allowed, as PoB's addAffixLimitChange.
    fn change_affix_limit(&mut self, text: &str) {
        if let Some((kind, change)) = affix_limit_change(&text.to_lowercase()) {
            let limit = match kind {
                AffixKind::Prefix => &mut self.prefix_limit,
                AffixKind::Suffix => &mut self.suffix_limit,
            };
            *limit = Some(limit.unwrap_or(0).saturating_add(change));
        }
    }

    /// The part-by-part state of a pasted item, after a separator.
    fn change_section(&mut self, line: &str, base_implicit: bool) {
        let open = !matches!(self.stage, Stage::Explicit | Stage::Done);
        if self.mode == Mode::Game && open && self.is_granted_skill_section() {
            self.stage = Stage::Implicit;
            self.found_implicit = true;
            self.in_granted_skills = true;
        } else if self.stage == Stage::Implicit {
            if self.found_implicit && !base_implicit {
                self.stage = Stage::Explicit;
                self.found_explicit = true;
            } else {
                self.stage = Stage::FindExplicit;
            }
        } else if self.stage == Stage::Explicit {
            self.stage = Stage::Done;
        } else if self.stage == Stage::FindImplicit
            && self.item_level.is_some()
            && !line.contains(" (implicit)")
            && !line.contains(" (enchant)")
            && !line.contains("Talisman Tier")
        {
            self.stage = Stage::Explicit;
            self.found_explicit = true;
        }
        self.check_section = false;
    }

    /// Whether the part from the current line to the next separator lists only granted
    /// skills, at least one.
    fn is_granted_skill_section(&self) -> bool {
        let mut found = false;
        for line in self
            .lines
            .iter()
            .skip(self.at)
            .take_while(|l| *l != SEPARATOR)
        {
            let line = without_braces(line);
            if !line.is_empty() {
                if !line.starts_with("Grants Skill:") {
                    return false;
                }
                found = true;
            }
        }
        found
    }

    /// Whether `line` is a `Grants Skill:` implicit of the base or of one of its candidates.
    fn is_base_implicit(&self, line: &str) -> bool {
        let listed = self.candidates.unwrap_or_default().iter().copied();
        let own = self.base.filter(|_| self.candidates.is_none());
        listed
            .chain(own)
            .flat_map(|base| base.implicit_lines.iter())
            .any(|implicit| {
                implicit.starts_with("Grants Skill:")
                    && (**implicit == *line || skill_line_matches(implicit, line))
            })
    }
}

/// Takes `line` out of `buffs` if it is there: PoB skips the first line equal to each buff line.
fn take(buffs: &mut Option<BTreeSet<&str>>, line: &str) -> bool {
    buffs.as_mut().is_some_and(|buffs| buffs.remove(line))
}

#[cfg(test)]
mod tests;
