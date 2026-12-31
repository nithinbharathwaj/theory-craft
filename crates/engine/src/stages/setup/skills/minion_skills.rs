//! The skills of the main skill's minion, which each perform builds again (design note 0028
//! §3, §4).

// Behaviour reference: src/Modules/CalcActiveSkill.lua calcs.createMinionSkills
// (lines 1163-1222) @ 868135ae. No skill or support at the pin has `minionDamageEffectiveness`,
// so each minion skill's `damageEffectiveness` is 1; the engine records no skill data yet.

use tc_core::calc::pob_math::lua;
use tc_core::model::{ModValue, TableKey, VarId};
use tc_data::{GameData, Skill};
use tc_moddb::QueryCfg;

use super::Unsupported;
use super::build::{Builder, Effect, Summon};
use super::gem_property::Grade;
use super::mod_list::{Taken, store_list_values};
use super::supports::SummonerTypes;
use crate::{ActiveSkill, ActorRef, CalcError, DiagnosticKind, MinionSpec, StageCtx, SupportState};

/// The skill PoB gives a minion whose data and mods give it none.
const FALLBACK_SKILL: &str = "MeleeAtAnimationSpeed";

/// Builds the skills of `summoner`'s minion, the state's minion, with the summoner's applied
/// supports `supports`, and makes the saved one the minion's main skill. Reports
/// `minion.main_skill` for a saved main skill PoB cannot index.
///
/// # Errors
///
/// [`CalcError::MissingData`] when the minion or a skill it is given is not in the data;
/// [`CalcError::SkillData`]; [`CalcError::BudgetExceeded`].
pub(in crate::stages) fn create_minion_skills(
    ctx: &mut StageCtx<'_>,
    data: &GameData,
    summoner: &ActiveSkill,
    supports: &[SupportState],
) -> Result<(), CalcError> {
    let Some(spec) = summoner.minion.as_ref() else {
        return Ok(());
    };
    let skills = skill_list(ctx, data, summoner, spec)?;
    let weapon_type = spec.weapon.weapon_type.as_deref().unwrap_or("None");
    let builder = Builder::minion(ctx, ActorRef::Minion, data, weapon_type)?;
    ctx.charge_iter(supports.len())?;
    ctx.reserve_bytes(supports.len() * size_of::<Taken<'_>>())?;
    let taken: Vec<Taken<'_>> = (supports.iter())
        .map(|support| Taken {
            skill: &support.skill,
            grade: Grade {
                level: support.level,
                quality: support.quality,
            },
        })
        .collect();
    let summon = Summon {
        name: &spec.summoner.name,
        types: SummonerTypes {
            skill: &spec.summoner.skill_types,
            minion: &spec.summoner.minion_skill_types,
        },
        skill_mods: &spec.skill_mods,
        actor_level: f64::from(spec.level),
    };
    let mut unsupported = Unsupported::default();
    let mut lists = Vec::with_capacity(skills.len());
    for (index, skill) in skills.iter().enumerate() {
        let effect = Effect {
            skill,
            stat_set: spec.stat_set(index + 1),
            grade: Grade {
                level: skill_level(ctx, skill, spec.level)?,
                quality: 0.0,
            },
            gem: None,
            gem_globals: &[],
            source: None,
            minion: None,
            summon: Some(summon),
        };
        let mut built = builder.build(ctx, effect, &taken, &mut unsupported)?;
        for flag in ["minion", "minionSkill", "haveMinion"] {
            built.flags.set(flag);
        }
        lists.push(built.mod_list.clone());
        ctx.push_minion_skill(built)?;
    }
    match main_skill(spec.main_skill, lists.len()).and_then(|at| lists.get(at)) {
        Some(main) => ctx.set_main_skill(ActorRef::Minion, main.clone())?,
        None => unsupported.add("minion.main_skill"),
    }
    for mechanic in unsupported.0 {
        ctx.diagnose(DiagnosticKind::Unsupported { mechanic })?;
    }
    Ok(())
}

/// The minion's skills: those of its data that the skill data has, then the `ExtraMinionSkill`
/// skills of the summoner's mod list that name no minion list or one with the minion, else
/// PoB's fallback attack.
fn skill_list(
    ctx: &mut StageCtx<'_>,
    data: &GameData,
    summoner: &ActiveSkill,
    spec: &MinionSpec,
) -> Result<Vec<Skill>, CalcError> {
    let minion = data.minion(&spec.id).ok_or(CalcError::MissingData {
        table: "minions",
        key: "minionList",
    })?;
    let mut ids: Vec<Box<str>> = Vec::new();
    let mut skills = Vec::new();
    ctx.charge_iter(minion.skills.len())?;
    ctx.reserve_bytes(minion.skills.len() * size_of::<Skill>())?;
    for id in &minion.skills {
        if let Some(skill) = data.skill(id).map_err(CalcError::SkillData)? {
            skills.push(skill);
        }
    }
    let store = ctx.state().skill(&summoner.mod_list)?.mod_list();
    let cfg = summoner_cfg(summoner, spec);
    let extra = store_list_values(ctx, store, &cfg, "ExtraMinionSkill")?;
    ctx.charge_iter(extra.len())?;
    ctx.reserve_bytes((extra.len() + 1) * (size_of::<Skill>() + size_of::<Box<str>>()))?;
    for value in &extra {
        let ModValue::Table(table) = value else {
            continue;
        };
        let lists = |list: &ModValue| match list {
            ModValue::Table(list) => list
                .iter()
                .any(|(_, id)| matches!(id, ModValue::Str(id) if *id == spec.id)),
            _ => false,
        };
        let listed = table.get(&TableKey::Str("minionList".into()));
        if let Some(ModValue::Str(id)) = table.get(&TableKey::Str("skillId".into()))
            && listed.is_none_or(lists)
        {
            ids.push(id.clone());
        }
    }
    if skills.is_empty() && ids.is_empty() {
        ids.push(FALLBACK_SKILL.into());
    }
    for id in ids {
        let skill = data.skill(&id).map_err(CalcError::SkillData)?;
        skills.push(skill.ok_or(CalcError::MissingData {
            table: "skills",
            key: "ExtraMinionSkill",
        })?);
    }
    Ok(skills)
}

/// The summoner's skill cfg, `activeSkill.skillCfg`.
fn summoner_cfg(summoner: &ActiveSkill, spec: &MinionSpec) -> QueryCfg {
    let mut cfg = QueryCfg::default();
    cfg.flags = summoner.mod_flags | summoner.weapon_flags[0];
    cfg.keyword_flags = Some(summoner.keyword_flags);
    cfg.skill = spec.summoner.cfg.clone();
    if spec.summoner.gem_corrupted {
        cfg.set_skill_condition(VarId::from_pob("GemCorrupted"), true);
    }
    cfg
}

/// The level of a minion skill: the last of its levels from 1 whose level requirement the
/// minion's level meets, for a skill with more than one level, else 1.
fn skill_level(ctx: &mut StageCtx<'_>, skill: &Skill, minion_level: u32) -> Result<f64, CalcError> {
    let mut level = 1;
    if skill.levels.len() <= 1 {
        return Ok(f64::from(level));
    }
    ctx.charge_iter(skill.levels.len())?;
    for (expected, (at, data)) in (1..).zip(skill.levels.iter()) {
        if at != expected {
            break;
        }
        let required = data.level_requirement.ok_or(CalcError::MissingData {
            table: "skills",
            key: "levelRequirement",
        })?;
        if required > f64::from(minion_level) {
            break;
        }
        level = at;
    }
    Ok(f64::from(level))
}

/// The index from 0 of the minion's main skill among `count` skills: the saved index from 1,
/// else 1, limited to the skills. `None` when the limited index is not an integer, which PoB
/// cannot index.
fn main_skill(saved: Option<f64>, count: usize) -> Option<usize> {
    let count = u32::try_from(count).ok()?;
    let index = lua::max(lua::min(saved.unwrap_or(1.0), f64::from(count)), 1.0);
    (1..=count)
        .find(|&n| f64::from(n).total_cmp(&index).is_eq())
        .and_then(|n| usize::try_from(n - 1).ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn main_skill_is_the_saved_index_limited_to_the_skills_else_the_first() {
        let rows = [
            ("unsaved", None, 3, Some(0)),
            ("saved", Some(2.0), 3, Some(1)),
            ("beyond the last", Some(7.0), 3, Some(2)),
            ("below the first", Some(-1.0), 3, Some(0)),
            ("fractional", Some(1.5), 3, None),
        ];
        for (name, saved, count, want) in rows {
            assert_eq!(main_skill(saved, count), want, "{name}");
        }
    }
}
