//! What the skill-matching tags read beyond a ModDB: the skill a query is for, its gem, and the
//! gem data a transfigured skill name is matched by.

// Behaviour reference: Classes/ModStore.lua ModStoreClass:EvalMod (SkillName, SkillId,
// SkillPart, SkillType, GemTag, BaseFlag, SlotName, DistanceRamp); Modules/CalcTools.lua
// calcLib.getGameIdFromGemName @ 868135ae

use std::collections::BTreeSet;

use tc_core::model::SkillTypeId;

/// Whether a query's cfg is PoB's `nil` or a table.
///
/// Queries read both alike. The `SkillPart`, `SlotName` and `SocketedIn` tags drop the mod on a
/// `nil` cfg, where a table without the field they read may still match.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum CfgForm {
    /// `nil`.
    #[default]
    Nil,
    /// A table.
    Table,
}

/// The skill a query is for: the part of PoB's `cfg` that names it, its gem, and the slot and
/// socket the gem is in.
#[derive(Clone, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct SkillCfg {
    /// `cfg.skillName`.
    pub name: Option<Box<str>>,
    /// `cfg.summonSkillName`: the skill that summoned the minion the query is for.
    pub summon_name: Option<Box<str>>,
    /// The types `cfg.skillTypes` holds true.
    pub types: BTreeSet<SkillTypeId>,
    /// `cfg.skillGrantedEffect.id`.
    pub id: Option<Box<str>>,
    /// `cfg.skillPart`.
    pub part: Option<f64>,
    /// `cfg.skillGem`.
    pub gem: Option<Gem>,
    /// The flags `cfg.baseFlags` holds true.
    pub base_flags: BTreeSet<Box<str>>,
    /// `cfg.skillDist`: the distance to the target.
    pub distance: Option<f64>,
    /// `cfg.slotName`: the item slot the gem is socketed in.
    pub slot_name: Option<Box<str>>,
}

/// A skill's gem, as `cfg.skillGem` holds it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct Gem {
    /// The gem's name.
    pub name: Box<str>,
    /// The tags its `tags` table holds true, as PoB keys them (lower case).
    pub tags: BTreeSet<Box<str>>,
    /// Whether the gem is corrupted.
    pub corrupted: bool,
    /// The flags `grantedEffect.statSets[1].baseFlags` holds true; `None` when the gem has no
    /// granted effect with a stat set.
    pub base_flags: Option<BTreeSet<Box<str>>>,
}
