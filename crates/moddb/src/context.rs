//! What the skill, gear and minion tags read beyond a ModDB: the skill a query is for, its gem
//! and socket, the gem data a transfigured skill name is matched by, and the items an actor has
//! equipped.

// Behaviour reference: Classes/ModStore.lua ModStoreClass:EvalMod (SkillName, SkillId,
// SkillPart, SkillType, GemTag, BaseFlag, SlotName, DistanceRamp, SocketedIn, ItemCondition);
// Classes/Item.lua ItemClass:FindModifierSubstring; Modules/CalcTools.lua
// calcLib.getGameIdFromGemName @ 868135ae

use std::collections::BTreeSet;
use std::fmt;
use std::sync::Arc;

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
    /// `cfg.socketColor`: the colour of the gem's socket, such as `R`.
    pub socket_color: Option<Box<str>>,
    /// `cfg.socketNum`: the gem's socket.
    pub socket: Option<f64>,
    /// `cfg.strengthGems`: how many red gems the item holds; PoB reads `nil` as 0.
    pub strength_gems: f64,
    /// `cfg.dexterityGems`: how many green gems the item holds.
    pub dexterity_gems: f64,
    /// `cfg.intelligenceGems`: how many blue gems the item holds.
    pub intelligence_gems: f64,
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

/// The game id of each gem by base name, as `calcLib.getGameIdFromGemName(name, true)` finds it.
///
/// Whoever builds it from game data must reproduce that function exactly, for every key of
/// `data.gemForBaseName`:
///
/// - The keys are `data.gemForBaseName`'s: each gem's name in lower case, with ` support` added
///   for a support other than `SupportBarrage`, and its `baseTypeName` in lower case where that
///   differs; gems that are `uniqueTriggered` add none.
/// - Where several gems give one key, `data.gemForBaseName` keeps whichever `Data.lua` wrote
///   last, in its `pairs` order over `data.gems`: the builder must pick the gem PoB picks.
/// - A Vaal gem's name gives its base gem's id: `data.gemVaalGemIdForBaseGemId[gemId]`, the gem
///   whose `grantedEffectId` is the Vaal gem's `secondaryGrantedEffectId`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GemIds(Vec<(Box<str>, Box<str>)>);

impl GemIds {
    /// Gives the gem `base_name` the game id `game_id`, replacing any it had. `base_name` is keyed
    /// as PoB's `data.gemForBaseName` keys it, in lower case.
    pub fn insert(&mut self, base_name: Box<str>, game_id: Box<str>) {
        match self.0.binary_search_by(|(key, _)| key.cmp(&base_name)) {
            Ok(at) => {
                if let Some(entry) = self.0.get_mut(at) {
                    entry.1 = game_id;
                }
            }
            Err(at) => self.0.insert(at, (base_name, game_id)),
        }
    }

    /// The game id of the gem named `name` in ASCII lower case, found without allocating.
    pub(crate) fn game_id(&self, name: &str) -> Option<&str> {
        let lower = || name.bytes().map(|b| b.to_ascii_lowercase());
        let at = (self.0)
            .binary_search_by(|(key, _)| key.bytes().cmp(lower()))
            .ok()?;
        self.0.get(at).map(|(_, id)| &**id)
    }
}

/// An item an actor has equipped, as the `ItemCondition` tag reads it: the port through which
/// whoever owns items answers for them.
pub trait EquippedItem: fmt::Debug + Send + Sync {
    /// The item's name.
    fn name(&self) -> &str;
    /// The item's rarity, such as `RARE`.
    fn rarity(&self) -> Option<&str>;
    /// Whether the item is corrupted.
    fn is_corrupted(&self) -> bool;
    /// Whether the item is a jewel.
    fn is_jewel(&self) -> bool;
    /// PoB's `item:FindModifierSubstring(text, slot)`: whether a mod line of the item names
    /// `text` for the item read under `slot`. Both arrive normalised as PoB passes them: in ASCII
    /// lower case, `slot` being the slot's name as the item list keys it (a tag's own slot
    /// title-cased and trimmed first), so an implementer compares them as given.
    fn has_mod_text(&self, text: &str, slot: &str) -> bool;
}

/// An actor's equipped items by slot name (PoB's `actor.itemList`).
#[derive(Clone, Debug, Default)]
pub struct ItemList(Vec<Equipped>);

/// An item of an [`ItemList`], under its slot name and that name in ASCII lower case.
#[derive(Clone, Debug)]
struct Equipped {
    slot: Box<str>,
    lower: Box<str>,
    item: Arc<dyn EquippedItem>,
}

/// An equipped item as a tag reads it: its slot's name, that name in ASCII lower case, and the
/// item.
pub(crate) type Slotted<'l> = (&'l str, &'l str, &'l Arc<dyn EquippedItem>);

impl ItemList {
    /// Equips `item` in `slot`, replacing any item there.
    pub fn insert(&mut self, slot: Box<str>, item: Arc<dyn EquippedItem>) {
        match self.0.iter_mut().find(|equipped| equipped.slot == slot) {
            Some(equipped) => equipped.item = item,
            None => {
                let lower = slot.to_ascii_lowercase().into();
                self.0.push(Equipped { slot, lower, item });
            }
        }
    }

    /// The first slot whose name `is_slot` accepts.
    pub(crate) fn find(&self, is_slot: impl Fn(&str) -> bool) -> Option<Slotted<'_>> {
        self.iter().find(|(slot, _, _)| is_slot(slot))
    }

    /// Every slot, in no particular order.
    pub(crate) fn iter(&self) -> impl Iterator<Item = Slotted<'_>> {
        (self.0.iter()).map(|equipped| (&*equipped.slot, &*equipped.lower, &equipped.item))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gem_ids_find_a_name_in_any_case_and_keep_the_last_id_given() {
        let mut ids = GemIds::default();
        for (name, id) in [
            ("spark", "S"),
            ("arc", "A"),
            ("fireball", "F1"),
            ("fireball", "F"),
        ] {
            ids.insert(name.into(), id.into());
        }
        let found =
            ["ARC", "FireBall", "spark", "sparks", "", "Arc "].map(|name| ids.game_id(name));
        assert_eq!(found, [Some("A"), Some("F"), Some("S"), None, None, None]);
    }
}
