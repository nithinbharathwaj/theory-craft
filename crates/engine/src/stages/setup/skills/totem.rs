//! A totem skill's totem base: the level of its totem and its totem type (design note 0034 §2).

// Behaviour reference: src/Modules/CalcActiveSkill.lua getTotemBaseStats (lines 363-399),
// calcs.buildActiveSkillModList § totem base stats (lines 677-697), § Spell Totem's limit
// (lines 760-764) @ 868135ae

use tc_core::model::SkillTypeId;
use tc_data::{Colour, GameData, Skill};

use super::Unsupported;
use super::build::Effect;
use crate::calc_env::whole_u32;
use crate::stages::setup::tables::Tables;
use crate::{CalcError, SkillFlags};

/// A totem the skill uses: `skillData.totemLevel` and `activeSkill.skillTotemId`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct TotemBase {
    pub(super) level: f64,
    pub(super) skill_totem_id: u32,
}

/// The totem base of `effect` at `level` when its flags have `totem`, with the skill types its
/// supports add to; `None` for a base PoB finds through a support, such as Spell Totem's,
/// reported.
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
    // The skill whose totem type the skill falls back to, besides its own, and the level its
    // totems take.
    let (base, level) = if has(types, "SummonsTotem")? {
        (None, Some(level))
    } else if !has(types, "UsedByTotem")? {
        (None, None)
    } else if has(&effect.skill.skill_types, "UsedByTotem")? {
        let base = match effect.gem {
            Some(gem) => data
                .skill(&gem.granted_effect)
                .map_err(CalcError::SkillData)?,
            None => None,
        };
        (base, Some(level))
    } else {
        unsupported.add("skills.totem_base");
        return Ok(None);
    };
    let totem_level = match level.and_then(whole_u32) {
        Some(index) => tables.optional_entry("minionLevelTable", index)?,
        None => None,
    };
    Ok(Some(TotemBase {
        level: totem_level.unwrap_or(1.0),
        skill_totem_id: skill_totem_id(effect.skill, base.as_ref()),
    }))
}

/// `activeSkill.skillTotemId` of a totem skill whose granted effect is `skill`, with the granted
/// effect of its totem base when PoB keeps one.
#[must_use]
pub fn skill_totem_id(skill: &Skill, base: Option<&Skill>) -> u32 {
    skill
        .skill_totem_id
        .or(base.and_then(|base| base.skill_totem_id))
        .unwrap_or(match skill.colour {
            Some(Colour::Green) => 2,
            Some(Colour::Blue) => 3,
            Some(Colour::Red | Colour::White) | None => 1,
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_data::DATA;

    fn skill(id: &str) -> Skill {
        DATA.skill(id).unwrap().unwrap()
    }

    #[test]
    fn skill_totem_id_takes_its_own_then_its_base_then_its_colour() {
        let quake = skill("ShockwaveTotemQuakePlayer");
        let shockwave = skill("ShockwaveTotemPlayer");
        assert_eq!(skill_totem_id(&shockwave, None), 5);
        assert_eq!(skill_totem_id(&quake, Some(&shockwave)), 5);
        assert_eq!(skill_totem_id(&quake, None), 1);
        assert_eq!(skill_totem_id(&skill("FlameEffigyPlayer"), None), 3);
        assert_eq!(skill_totem_id(&skill("SummonBeastPlayer"), None), 2);
        assert_eq!(skill_totem_id(&skill("MetaMortarCannonPlayer"), None), 1);
    }
}
