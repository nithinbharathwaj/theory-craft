//! Resolving a saved gem to its gem data and skill, and validating its level.

// Behaviour reference: src/Classes/SkillsTab.lua LoadSkill (lines 326-360), ProcessSocketGroup
// (lines 1318-1395), src/Modules/CalcTools.lua validateGemLevel (lines 60-77) @ 868135ae

use std::sync::Arc;
use tc_build::SavedGem;
use tc_core::RequestBudget;

use tc_data::{GameData, Gem, Skill, SkillLevel};

use super::{SkillRecords, Unsupported};
use crate::CalcError;

/// A gem of a socket group, as the env holds it.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct GemInstance<'d> {
    /// The gem's data, if the gem resolves to one.
    pub gem: Option<&'d Gem>,
    /// The skill the gem grants first; a skill granted by a node or item may have no gem.
    pub skill: Option<Arc<Skill>>,
    /// The id of that skill, as the instance holds it even when nothing resolves.
    pub skill_id: Option<Box<str>>,
    /// The name the gem was saved with.
    pub name_spec: Box<str>,
    /// The gem level, validated against the skill's levels.
    pub level: f64,
    /// The gem quality.
    pub quality: f64,
    /// Whether the gem is enabled.
    pub enabled: bool,
    /// Whether the gem's first and second skills apply their global effects.
    pub enable_global: [bool; 2],
    /// The number of copies, PoB2's `count`. If the group has no count,
    /// Full DPS takes it from the first gem that grants the skill.
    pub count: f64,
    /// Whether the gem is corrupted.
    pub corrupted: bool,
    /// The level corruption adds.
    pub corrupt_level: f64,
    /// The stage count chosen for a skill with stages.
    pub skill_stage_count: Option<f64>,
    /// The stat set chosen for each of the gem's skills, by skill id.
    pub stat_sets: Vec<(Box<str>, f64)>,
    /// Whether a passive tree node grants the gem.
    pub from_tree: bool,
    /// Whether an item grants the gem, as a weapon grants its default attack.
    pub from_item: bool,
    /// Whether the gem takes no supports, as a granted skill may.
    pub no_supports: bool,
}

impl<'d> GemInstance<'d> {
    /// Loads `saved` as `LoadSkill` and `ProcessSocketGroup` do.
    pub(super) fn load(
        saved: &SavedGem,
        records: &mut SkillRecords<'d>,
        unsupported: &mut Unsupported,
        budget: &mut RequestBudget,
    ) -> Result<Self, CalcError> {
        let data = records.data();
        let (gem, skill_id) = match (&saved.gem_id, &saved.skill_id) {
            (Some(game_id), _) => match variant(data, game_id, saved.variant_id.as_deref()) {
                Variant::One(gem) => (Some(gem), Some(gem.granted_effect.clone())),
                Variant::None => (None, None),
                Variant::Ambiguous => {
                    unsupported.add("skills.gem_variant");
                    (None, None)
                }
            },
            (None, Some(id)) if data.skill_ids().any(|known| known == &**id) => {
                (gem_for_skill(data, id), Some(id.as_str().into()))
            }
            (None, _) => (None, None),
        };
        let mut instance = Self {
            gem,
            skill: None,
            skill_id,
            name_spec: saved.name_spec.as_str().into(),
            level: f64::NAN,
            quality: saved.quality.unwrap_or(f64::NAN),
            enabled: saved.enabled,
            enable_global: saved.enable_global,
            count: saved.count,
            corrupted: saved.corrupted,
            corrupt_level: saved.corrupt_level,
            skill_stage_count: saved.skill_stage_count,
            stat_sets: saved
                .stat_sets
                .iter()
                .map(|(skill, index)| (skill.as_str().into(), *index))
                .collect(),
            from_tree: false,
            from_item: false,
            no_supports: false,
        };
        if instance.gem.is_none() && instance.skill_id.is_none() && saved.name_spec.trim() != "" {
            unsupported.add("skills.gem_name");
        }
        instance.process(records, saved.level, unsupported, budget)?;
        Ok(instance)
    }

    /// A gem a granted skill puts first in its group.
    pub(super) fn granted(skill_id: &str, level: f64, no_supports: bool) -> Self {
        Self {
            gem: None,
            skill: None,
            skill_id: Some(skill_id.into()),
            name_spec: Box::default(),
            level,
            quality: 0.0,
            enabled: true,
            enable_global: [true, true],
            count: 1.0,
            corrupted: false,
            corrupt_level: 0.0,
            skill_stage_count: None,
            stat_sets: Vec::new(),
            from_tree: true,
            from_item: false,
            no_supports,
        }
    }

    /// Resolves the gem data and skill from the gem's id, else from its skill id, and
    /// validates `level`, as `ProcessSocketGroup` does. A gem whose level Lua reads as nil cannot
    /// be validated; PoB fails on it.
    pub(super) fn process(
        &mut self,
        records: &mut SkillRecords<'d>,
        level: Option<f64>,
        unsupported: &mut Unsupported,
        budget: &mut RequestBudget,
    ) -> Result<(), CalcError> {
        if self.gem.is_none()
            && let Some(id) = &self.skill_id
        {
            self.gem = gem_for_skill(records.data(), id);
        }
        let id = match (self.gem, &self.skill_id) {
            (Some(gem), _) => Some(&*gem.granted_effect),
            (None, Some(id)) => Some(&**id),
            (None, None) => None,
        };
        self.skill = match id {
            Some(id) => records.skill(id, budget)?,
            None => None,
        };
        if let Some(gem) = self.gem {
            self.skill_id = Some(gem.granted_effect.clone());
        }
        let Some(skill) = &self.skill else {
            return Ok(());
        };
        let Some(level) = level else {
            unsupported.add("skills.gem_level");
            self.skill = None;
            return Ok(());
        };
        match valid_level(skill, self.gem, level) {
            Some(level) => self.level = level,
            None => {
                unsupported.add("skills.gem_level");
                self.skill = None;
            }
        }
        Ok(())
    }
}

/// The variants of a game id.
enum Variant<'d> {
    None,
    One(&'d Gem),
    Ambiguous,
}

/// The gem `LoadSkill` takes for a saved game id: the saved variant, else the only one. PoB
/// takes the first of several in `pairs` order, which depends on the process.
fn variant<'d>(data: &'d GameData, game_id: &str, variant_id: Option<&str>) -> Variant<'d> {
    let mut variants = data.gems().iter().filter(|gem| &*gem.game_id == game_id);
    if let Some(saved) = variant_id
        && let Some(gem) = variants.clone().find(|gem| &*gem.variant_id == saved)
    {
        return Variant::One(gem);
    }
    match (variants.next(), variants.next()) {
        (None, _) => Variant::None,
        (Some(gem), None) => Variant::One(gem),
        (Some(_), Some(_)) => Variant::Ambiguous,
    }
}

/// PoB's `data.gemForSkill`: the gem whose first skill is `skill_id`.
pub(super) fn gem_for_skill<'d>(data: &'d GameData, skill_id: &str) -> Option<&'d Gem> {
    data.gems()
        .iter()
        .find(|gem| &*gem.granted_effect == skill_id)
}

/// `validateGemLevel`: `level` if the skill has it; else `level` clamped to `1..=#levels`;
/// else the gem's natural maximum; else the first level. `None` when the skill's levels have a
/// gap, whose Lua length is not modelled, or no level.
pub(super) fn valid_level(skill: &Skill, gem: Option<&Gem>, level: f64) -> Option<f64> {
    let has = |level: f64| level_of(skill, level).is_some();
    if has(level) {
        return Some(level);
    }
    let border = border(skill)?;
    let mut level = level.max(1.0);
    if border > 0 {
        level = level.min(f64::from(border));
    }
    if has(level) {
        return Some(level);
    }
    if let Some(gem) = gem {
        let natural = f64::from(gem.natural_max_level);
        if has(natural) {
            return Some(natural);
        }
    }
    skill
        .levels
        .iter()
        .next()
        .map(|(first, _)| f64::from(first))
}

/// The skill's level `level`, if it is an integer the skill has.
pub(super) fn level_of(skill: &Skill, level: f64) -> Option<&SkillLevel> {
    skill.levels.get(level_number(level)?)
}

/// `level` as a table index: a whole number from 1.
pub(super) fn level_number(level: f64) -> Option<u32> {
    if level.fract() != 0.0 || !(1.0..=f64::from(u32::MAX)).contains(&level) {
        return None;
    }
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "level is an integer in the u32 range, checked above"
    )]
    Some(level as u32)
}

/// Lua's `#levels`: the count of levels 1 to n without a gap, 0 without level 1, and `None` for
/// levels with a gap after level 1.
fn border(skill: &Skill) -> Option<u32> {
    let mut expected = 1;
    for (level, _) in skill.levels.iter() {
        if level != expected {
            return (expected == 1).then_some(0);
        }
        expected += 1;
    }
    Some(expected - 1)
}
