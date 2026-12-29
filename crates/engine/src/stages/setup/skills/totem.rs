//! A totem skill's totem base: the level of its totem and its totem type (design note 0034 §2).

// Behaviour reference: src/Modules/CalcActiveSkill.lua getTotemBaseStats (lines 363-399),
// calcs.buildActiveSkillModList § totem base stats (lines 677-697), § Spell Totem's limit
// (lines 760-764) @ 868135ae

use tc_core::model::SkillTypeId;
use tc_data::{Colour, GameData};

use super::Unsupported;
use super::build::Effect;
use super::mod_list::Taken;
use crate::calc_env::whole_u32;
use crate::stages::setup::tables::Tables;
use crate::{CalcError, SkillFlags};

/// A totem the skill uses: `skillData.totemLevel` and `activeSkill.skillTotemId`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct TotemBase {
    pub(super) level: f64,
    pub(super) skill_totem_id: u32,
}

const SPELL_TOTEM: &str = "SupportMetaTotemSpellTotemPlayer";

/// The totem base of `effect` at `level` when its flags have `totem`, with the skill types its
/// supports add to; `None` for a base PoB finds through a support, reported.
pub(super) fn totem_base(
    data: &GameData,
    effect: &Effect<'_>,
    (types, flags): (&[SkillTypeId], &SkillFlags),
    level: f64,
    unsupported: &mut Unsupported,
) -> Result<Option<TotemBase>, CalcError> {
    if !flags.contains("totem") {
        return Ok(None);
    }
    let tables = Tables::new(data);
    let has = |types: &[SkillTypeId], name: &'static str| -> Result<bool, CalcError> {
        let value = tables.constant("SkillType", name)?;
        Ok(SkillTypeId::from_pob(value).is_some_and(|id| types.contains(&id)))
    };
    // The totem type of the skill that summons the totems, when PoB keeps it as the base, and
    // the level its totems take.
    let (base_totem_id, level) = if has(types, "SummonsTotem")? {
        (effect.gem.and(effect.skill.skill_totem_id), Some(level))
    } else if !has(types, "UsedByTotem")? {
        (None, None)
    } else if has(&effect.skill.skill_types, "UsedByTotem")? {
        let base = match effect.gem {
            Some(gem) => data
                .skill(&gem.granted_effect)
                .map_err(CalcError::SkillData)?,
            None => None,
        };
        (base.and_then(|base| base.skill_totem_id), Some(level))
    } else {
        unsupported.add("skills.totem_base");
        return Ok(None);
    };
    let totem_level = match level.and_then(whole_u32) {
        Some(index) => tables.optional_entry("minionLevelTable", index)?,
        None => None,
    };
    let skill_totem_id =
        effect
            .skill
            .skill_totem_id
            .or(base_totem_id)
            .unwrap_or(match effect.skill.colour {
                Some(Colour::Green) => 2,
                Some(Colour::Blue) => 3,
                Some(Colour::Red | Colour::White) | None => 1,
            });
    Ok(Some(TotemBase {
        level: totem_level.unwrap_or(1.0),
        skill_totem_id,
    }))
}

/// Notes Spell Totem's totem limit, which PoB reads from the stats of its gem's granted effect,
/// when the skill takes it.
pub(super) fn note_spell_totem(supports: &[Taken<'_>], unsupported: &mut Unsupported) {
    if supports
        .iter()
        .any(|support| &*support.skill.id == SPELL_TOTEM)
    {
        unsupported.add("skills.totem_base");
    }
}
