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
