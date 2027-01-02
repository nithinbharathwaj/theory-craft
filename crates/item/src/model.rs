//! The parsed item: what an item's text says, and its lines' mods.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use tc_core::model::Modifier;

use crate::local::{ArmourData, WeaponData};

/// An item's rarity.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Rarity {
    /// A normal item.
    Normal,
    /// A magic item.
    Magic,
    /// A rare item.
    Rare,
    /// A unique item, and the rarity of text that names none.
    Unique,
    /// A relic: a unique whose text mentions a foil.
    Relic,
}

impl Rarity {
    /// The rarity `word` names, as the text's `Rarity:` line spells it in any case.
    #[must_use]
    pub fn from_word(word: &str) -> Option<Self> {
        [
            Self::Normal,
            Self::Magic,
            Self::Rare,
            Self::Unique,
            Self::Relic,
        ]
        .into_iter()
        .find(|rarity| rarity.name().eq_ignore_ascii_case(word))
    }

    /// PoB's name of the rarity, such as `UNIQUE`.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Normal => "NORMAL",
            Self::Magic => "MAGIC",
            Self::Rare => "RARE",
            Self::Unique => "UNIQUE",
            Self::Relic => "RELIC",
        }
    }
}

impl fmt::Display for Rarity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// Which list of an item a mod line belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Section {
    /// An enchantment.
    Enchant,
    /// A rune's or soul core's mod.
    Rune,
    /// A `Requires Class` line.
    ClassRequirement,
    /// An implicit mod.
    Implicit,
    /// An explicit mod.
    Explicit,
}

/// A marker a mod line carries, as `{crafted}` or a trailing ` (crafted)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum LineFlag {
    /// `bonded`: a rune's bonded mod.
    Bonded,
    /// `crafted`.
    Crafted,
    /// `custom`.
    Custom,
    /// `desecrated`.
    Desecrated,
    /// `disabled`: the line adds no mods.
    Disabled,
    /// `enchant`.
    Enchant,
    /// `fractured`.
    Fractured,
    /// `implicit`.
    Implicit,
    /// `mutated`.
    Mutated,
    /// `prefix`.
    Prefix,
    /// `rune`.
    Rune,
    /// `suffix`.
    Suffix,
    /// `unscalable`: quality and magnitude do not scale the line.
    Unscalable,
}

impl LineFlag {
    /// Every flag, in name order.
    pub const ALL: [Self; 13] = [
        Self::Bonded,
        Self::Crafted,
        Self::Custom,
        Self::Desecrated,
        Self::Disabled,
        Self::Enchant,
        Self::Fractured,
        Self::Implicit,
        Self::Mutated,
        Self::Prefix,
        Self::Rune,
        Self::Suffix,
        Self::Unscalable,
    ];

    /// The flag's name in item text, such as `crafted`.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Bonded => "bonded",
            Self::Crafted => "crafted",
            Self::Custom => "custom",
            Self::Desecrated => "desecrated",
            Self::Disabled => "disabled",
            Self::Enchant => "enchant",
            Self::Fractured => "fractured",
            Self::Implicit => "implicit",
            Self::Mutated => "mutated",
            Self::Prefix => "prefix",
            Self::Rune => "rune",
            Self::Suffix => "suffix",
            Self::Unscalable => "unscalable",
        }
    }

    pub(crate) const AFFIX: [Self; 3] = [Self::Fractured, Self::Desecrated, Self::Crafted];

    /// The flag item text writes as `name`; `bonded` is never written, so it is not one.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|flag| *flag != Self::Bonded && flag.name() == name)
    }
}

/// A set of 1-based ids, such as the variants a mod line belongs to.
pub type IdSet = BTreeSet<u32>;

/// The selections a mod line is limited to: it applies only when each one it names is chosen.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LineSelection {
    /// `{variant:…}`: the variants.
    pub variants: Option<IdSet>,
    /// `{version:…}`: the versions.
    pub versions: Option<IdSet>,
    /// `{group:…}`: the variant groups.
    pub groups: Option<IdSet>,
    /// `{base:…}`: the base variants.
    pub bases: Option<IdSet>,
}

/// One mod line of an item and its mods.
#[derive(Clone, Debug, PartialEq)]
pub struct ModLine {
    /// The list the line belongs to.
    pub section: Section,
    /// The line, its markers removed.
    pub text: Box<str>,
    /// Where the line's rolls sit between their minimum (0) and maximum (1), if known.
    pub range: Option<f64>,
    /// The line's markers.
    pub flags: BTreeSet<LineFlag>,
    /// The mod tags of `{tags:…}`, in order.
    pub tags: Vec<Box<str>>,
    /// The selections the line is limited to.
    pub selection: LineSelection,
    /// `{corruptedRange:…}`: where the line's corruption moved its rolls, if it says.
    pub corrupted_range: Option<f64>,
    /// Whether the item's selections include the line.
    pub active: bool,
    /// How many times `BuildModList` adds the line's mods: 1 for an included line, or once per
    /// selected variant of the line's on an item that allows duplicate variants; 0 otherwise.
    pub copies: u32,
    /// The mods PoB parsed the line into at its highest rolls; none when it did not parse.
    pub mods: Vec<Modifier>,
    /// The part of the line the parse could not read, or the whole line when it did not parse.
    pub extra: Option<Box<str>>,
    /// What scales the line's values, such as a catalyst's quality: 1 when nothing does.
    pub value_scalar: f64,
    /// The stat order an advanced copy's explicit lines sort by: the first stat order of the
    /// affix an affix header resolved the line to, if any.
    pub order: Option<f64>,
    /// PoB's `augmentType` of a rune line: the kind of augment that grants it, such as `Rune`
    /// or `SoulCore`, when known.
    pub augment: Option<Box<str>>,
    /// PoB's effect modifier of a rune line: how much the item raises the effect of the line's
    /// augments, such as 0.5 for 50% increased, when it does. Its mods count once more at this
    /// scale, and it shows at 1 plus this.
    pub rune_effect: Option<f64>,
}

/// How far an affix's rolls sit between their minimum (0) and maximum (1).
#[derive(Clone, Debug, PartialEq)]
pub enum AffixRange {
    /// One position for every roll.
    All(f64),
    /// One position per roll, in order.
    PerRoll(Vec<f64>),
}

/// A choice PoB makes in a way this crate cannot reproduce, and so may make differently.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum ItemDiagnostic {
    /// Several of the mods an affix header or a crafted affix names fit equally well. PoB takes
    /// the first in its table's hash order; this crate takes the first by id.
    AffixTie {
        /// The affix name.
        affix: Box<str>,
        /// The ids of the tied mods, the one taken first.
        ids: Vec<Box<str>>,
    },
    /// Several runes grant a rune line's values alike, and the line takes one of them. PoB
    /// takes them in its table's hash order; this crate takes them by name.
    RuneTie {
        /// The rune line.
        line: Box<str>,
        /// The names of the tied runes, in the order taken.
        runes: Vec<Box<str>>,
    },
    /// A socketed soul core has lines for several of the types the item's soul cores also count
    /// as, and the order its lines are gathered in changes the rune lines. PoB gathers the types
    /// in hash order; this crate in name order.
    SoulCoreOrder {
        /// The types, in the order taken.
        types: Vec<Box<str>>,
    },
}

/// A crafted affix: a `Prefix:` or `Suffix:` line naming an item mod.
#[derive(Clone, Debug, PartialEq)]
pub struct Affix {
    /// The item mod's id, or `None` for an empty slot.
    pub mod_id: Box<str>,
    /// Where its rolls sit; an empty slot has none.
    pub range: Option<AffixRange>,
    /// The affix's flags: `fractured`, `desecrated` and `crafted`, as its line gives them.
    pub flags: BTreeSet<LineFlag>,
}

/// The variant choices an item offers and the ones selected.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Variants {
    /// The `Variant:` names, in order.
    pub names: Vec<Box<str>>,
    /// The selected variant, 1-based, when the item has variants.
    pub selected: Option<u32>,
    /// The selected alternate variants, for the slots the item enables.
    pub alternates: [Option<u32>; 5],
    /// The `Version:` names, in order.
    pub versions: Vec<Box<str>>,
    /// The selected version, 1-based, when the item has versions.
    pub selected_version: Option<u32>,
    /// The `Base Variant:` names, in order.
    pub bases: Vec<Box<str>>,
    /// The selected base variant, 1-based, when the item has base variants.
    pub selected_base: Option<u32>,
    /// The selected variant of each variant group, by group id.
    pub groups: BTreeMap<u32, u32>,
}

/// A catalyst, which raises the quality of the item's mods of one kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[non_exhaustive]
pub enum Catalyst {
    /// Flesh: life mods.
    Flesh,
    /// Neural: mana mods.
    Neural,
    /// Carapace: defence mods.
    Carapace,
    /// Uul-Netol's: physical mods.
    UulNetol,
    /// Xoph's: fire mods.
    Xoph,
    /// Tul's: cold mods.
    Tul,
    /// Esh's: lightning mods.
    Esh,
    /// Chayula's: chaos mods.
    Chayula,
    /// Reaver: attack mods.
    Reaver,
    /// Sibilant: caster mods.
    Sibilant,
    /// Skittering: speed mods.
    Skittering,
    /// Adaptive: attribute mods.
    Adaptive,
    /// Necrotic: minion mods.
    Necrotic,
}

impl Catalyst {
    /// The mod tags of the lines the catalyst raises.
    #[must_use]
    pub const fn tags(self) -> &'static [&'static str] {
        match self {
            Self::Flesh => &["life"],
            Self::Neural => &["mana"],
            Self::Carapace => &["defences", "armour", "evasion", "energy_shield"],
            Self::UulNetol => &["physical"],
            Self::Xoph => &["fire"],
            Self::Tul => &["cold"],
            Self::Esh => &["lightning"],
            Self::Chayula => &["chaos"],
            Self::Reaver => &["attack"],
            Self::Sibilant => &["caster"],
            Self::Skittering => &["speed"],
            Self::Adaptive => &["attribute"],
            Self::Necrotic => &["minion"],
        }
    }

    /// Every catalyst, in PoB's order.
    pub const ALL: [Self; 13] = [
        Self::Flesh,
        Self::Neural,
        Self::Carapace,
        Self::UulNetol,
        Self::Xoph,
        Self::Tul,
        Self::Esh,
        Self::Chayula,
        Self::Reaver,
        Self::Sibilant,
        Self::Skittering,
        Self::Adaptive,
        Self::Necrotic,
    ];

    /// The catalyst's name, as a `Catalyst:` line gives it, such as `Uul-Netol's`.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Flesh => "Flesh",
            Self::Neural => "Neural",
            Self::Carapace => "Carapace",
            Self::UulNetol => "Uul-Netol's",
            Self::Xoph => "Xoph's",
            Self::Tul => "Tul's",
            Self::Esh => "Esh's",
            Self::Chayula => "Chayula's",
            Self::Reaver => "Reaver",
            Self::Sibilant => "Sibilant",
            Self::Skittering => "Skittering",
            Self::Adaptive => "Adaptive",
            Self::Necrotic => "Necrotic",
        }
    }

    /// The kind of mod it raises, as a `Quality (<kind> Modifiers):` line gives it, such as
    /// `Life`.
    #[must_use]
    pub const fn kind(self) -> &'static str {
        match self {
            Self::Flesh => "Life",
            Self::Neural => "Mana",
            Self::Carapace => "Defence",
            Self::UulNetol => "Physical",
            Self::Xoph => "Fire",
            Self::Tul => "Cold",
            Self::Esh => "Lightning",
            Self::Chayula => "Chaos",
            Self::Reaver => "Attack",
            Self::Sibilant => "Caster",
            Self::Skittering => "Speed",
            Self::Adaptive => "Attribute",
            Self::Necrotic => "Minion",
        }
    }
}

/// Item-wide markers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ItemState {
    /// `Corrupted` or `Twice Corrupted`.
    pub corrupted: bool,
    /// `Twice Corrupted`.
    pub double_corrupted: bool,
    /// `Mirrored`.
    pub mirrored: bool,
    /// `Sanctified`.
    pub sanctified: bool,
    /// A fractured mod line.
    pub fractured: bool,
    /// A desecrated affix or mod line.
    pub desecrated: bool,
    /// A mutated mod line.
    pub mutated: bool,
    /// `Crafted: true`: the affixes are listed as `Prefix:` and `Suffix:` lines.
    pub crafted: bool,
}

/// An item, as its text describes it.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct Item {
    /// The rarity.
    pub rarity: Rarity,
    /// The display name: the title and base name of a rare or unique, else the name line.
    pub name: Box<str>,
    /// A rare's or unique's own name.
    pub title: Option<Box<str>>,
    /// The base's id.
    pub base: Box<str>,
    /// The base's name.
    pub base_name: Box<str>,
    /// What a magic item's name holds before its base name.
    pub name_prefix: Box<str>,
    /// What a magic item's name holds after its base name.
    pub name_suffix: Box<str>,
    /// The quality, when the text or the base gives one.
    pub quality: Option<f64>,
    /// `Item Level:`.
    pub item_level: Option<f64>,
    /// Item-wide markers.
    pub state: ItemState,
    /// The number of rune sockets.
    pub sockets: u32,
    /// The number of jewel sockets.
    pub jewel_sockets: u32,
    /// The `Rune:` names, one per filled or empty socket.
    pub runes: Vec<Box<str>>,
    /// The variant choices and selections.
    pub variants: Variants,
    /// The crafted prefixes, in order.
    pub prefixes: Vec<Affix>,
    /// The crafted suffixes, in order.
    pub suffixes: Vec<Affix>,
    /// `League:`.
    pub league: Option<Box<str>>,
    /// A jewel's `Limited to:`.
    pub limit: Option<f64>,
    /// A jewel's `Radius:` label.
    pub jewel_radius_label: Option<Box<str>>,
    /// `Requires Class`.
    pub class_restriction: Option<Box<str>>,
    /// The catalyst applied, from `Catalyst:` or `Quality (<kind> Modifiers):`.
    pub catalyst: Option<Catalyst>,
    /// The catalyst's quality, from `CatalystQuality:` or `Quality (<kind> Modifiers):`.
    pub catalyst_quality: Option<f64>,
    /// The mod lines, by section in the order enchant, rune, class requirement, implicit,
    /// explicit, each in text order.
    pub lines: Vec<ModLine>,
    /// The lines, at their rolls, that the mod source had no answer for.
    pub unanswered: Vec<Box<str>>,
    /// The weapon's stats in its first slot, for a weapon base.
    pub weapon: Option<WeaponData>,
    /// The armour's defences, for an armour base that is no weapon.
    pub armour: Option<ArmourData>,
    /// The choices PoB may have made differently, in text order.
    pub diagnostics: Vec<ItemDiagnostic>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rarity_from_word_reads_each_name_in_any_case() {
        for rarity in [
            Rarity::Normal,
            Rarity::Magic,
            Rarity::Rare,
            Rarity::Unique,
            Rarity::Relic,
        ] {
            let word = rarity.to_string();
            assert_eq!(word, rarity.name());
            assert_eq!(Rarity::from_word(&word.to_lowercase()), Some(rarity));
        }
        assert_eq!(Rarity::from_word("Rare"), Some(Rarity::Rare));
        assert_eq!(Rarity::from_word("Legendary"), None);
    }

    #[test]
    fn line_flag_from_name_reads_every_written_flag_but_not_bonded() {
        let read: Vec<LineFlag> = LineFlag::ALL
            .into_iter()
            .filter_map(|flag| LineFlag::from_name(flag.name()))
            .collect();
        let written: Vec<LineFlag> = LineFlag::ALL
            .into_iter()
            .filter(|&flag| flag != LineFlag::Bonded)
            .collect();
        assert_eq!(read, written);
        assert_eq!(LineFlag::from_name("Crafted"), None);
    }
}
