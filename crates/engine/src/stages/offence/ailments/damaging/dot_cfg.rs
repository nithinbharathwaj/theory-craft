//! The cfg a damaging ailment's damage over time is queried with, PoB's `activeSkill.<ailment>Cfg`.

// Behaviour reference: Modules/CalcOffence.lua calcs.offence § checkWeapon1HFlags (lines
// 5343-5345), critMetatable and the ailment cfg (lines 5545, 5556-5569) @ 868135ae

use tc_core::calc::ailment::DamagingAilment;
use tc_core::calc::damage::DamageType;
use tc_core::model::{KeywordFlags, ModFlags, VarId};
use tc_moddb::{QueryCfg, SkillCfg};

use crate::stages::offence::ailments::CRITICAL_STRIKE;
use crate::{CalcError, OffenceAt, StageCtx};

/// The ailment's keyword flag.
const fn ailment_keyword(ailment: DamagingAilment) -> KeywordFlags {
    match ailment {
        DamagingAilment::Bleed => KeywordFlags::BLEED,
        DamagingAilment::Poison => KeywordFlags::POISON,
        DamagingAilment::Ignite => KeywordFlags::IGNITE,
    }
}

/// The keyword flag of damage over time of `kind`.
const fn dot_keyword(kind: DamageType) -> KeywordFlags {
    match kind {
        DamageType::Physical => KeywordFlags::PHYSICAL_DOT,
        DamageType::Lightning => KeywordFlags::LIGHTNING_DOT,
        DamageType::Cold => KeywordFlags::COLD_DOT,
        DamageType::Fire => KeywordFlags::FIRE_DOT,
        DamageType::Chaos => KeywordFlags::CHAOS_DOT,
    }
}

/// The cfg of `ailment` dealing damage of `kind` in the pass `at`: the skill cfg's names, part,
/// types, slot and distance; damage over time from an ailment with the pass's weapon flags, and a
/// melee hit for a melee pass; the pass's keywords except hit, with the ailment's, ailment and
/// the type's damage over time; and a crit, over every condition the skill or pass cfg holds.
pub(super) fn dot_cfg(
    ctx: &mut StageCtx<'_>,
    at: &OffenceAt,
    ailment: DamagingAilment,
    kind: DamageType,
) -> Result<QueryCfg, CalcError> {
    let (skill, pass) = cfgs(ctx, at)?;
    let mut dot = QueryCfg::table();
    let mut named = SkillCfg::default();
    named.name.clone_from(&skill.skill.name);
    named.part = skill.skill.part;
    named.types.clone_from(&skill.skill.types);
    named.summon_name.clone_from(&skill.skill.summon_name);
    named.slot_name.clone_from(&skill.skill.slot_name);
    named.distance = skill.skill.distance;
    dot.skill = named;
    dot.flags = ModFlags::DOT | ModFlags::AILMENT | (pass.flags & ModFlags::WEAPON_MASK);
    if pass.flags.contains(ModFlags::MELEE) {
        dot.flags |= ModFlags::MELEE_HIT;
    }
    let keywords = pass.keyword_flags.unwrap_or(KeywordFlags::empty());
    dot.keyword_flags = Some(
        keywords.difference(KeywordFlags::HIT)
            | ailment_keyword(ailment)
            | KeywordFlags::AILMENT
            | dot_keyword(kind),
    );
    let held: Vec<VarId> = skill
        .skill_conditions()
        .chain(pass.skill_conditions())
        .filter_map(|(&var, value)| value.then_some(var))
        .collect();
    ctx.reserve_bytes(held.len().saturating_add(1).saturating_mul(3 * 32))?;
    for var in held {
        dot.set_skill_condition(var, true);
    }
    dot.set_skill_condition(VarId::from_pob(CRITICAL_STRIKE), true);
    Ok(dot)
}

/// The skill cfg and the pass cfg of `at`.
fn cfgs<'c>(
    ctx: &'c StageCtx<'_>,
    at: &OffenceAt,
) -> Result<(&'c QueryCfg, &'c QueryCfg), CalcError> {
    let calc = ctx.skill_calc(&at.skill)?;
    let skill = calc.cfg();
    let pass = match at.hand {
        Some(hand) => calc
            .hand_cfg(hand)
            .ok_or(CalcError::NoPassSource { hand })?,
        None => skill,
    };
    Ok((skill, pass))
}
