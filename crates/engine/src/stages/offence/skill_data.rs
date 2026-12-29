//! Skill data, area, duration and cooldown, `offence.skill_data` (M3-09; CalcOffence.lua lines 670-2343).

// Behaviour reference: Modules/CalcOffence.lua calcs.offence § skill data, skill type stats,
// skill duration and uptime (lines 670-2343), calcSkillCooldown (lines 414-438) @ 868135ae

mod prelude;
mod projectiles;
mod skill_types;
mod timing;
mod totems;
mod traps_mines;

use tc_core::model::{ModKind, ModName, ModValue, Modifier, SkillTypeId};
use tc_data::GameData;

use super::mods::{Mods, actor_number, lua_number};
use crate::stages::setup::tables::Tables;
use crate::{
    ActorRef, CalcError, CfgSel, DiagnosticKind, InvocationId, OffenceAt, OutFamily, OutStat,
    SkillRef, Stage, StageCtx, StageId,
};

/// The stage's id, which `checkpoint_map.toml` names.
const ID: StageId = StageId::new("offence.skill_data");

/// A mod conversion or skill-specific step of the prelude the stage does not calculate.
const CONVERSION: &str = "offence.skill_mod_conversion";
/// `env.modDB:Override(nil, name)`, the player's override of an output, which PoB keeps as it is.
fn player_override(ctx: &mut StageCtx<'_>, name: &'static str) -> Result<Option<f64>, CalcError> {
    let player = Mods::actor(ctx, ActorRef::Player)?;
    match player.override_value(ctx, CfgSel::Nil, &mod_names(&[name]))? {
        Some(ModValue::Number(value)) => Ok(Some(value)),
        Some(_) => Err(CalcError::NotANumber {
            stage: ID,
            stat: name,
        }),
        None => Ok(None),
    }
}

/// A skill type's stats the stage does not calculate: brands, corpses, reviving minions,
/// remnants, hazards, tertiary radii and crossbow ammunition.
const SKILL_TYPE: &str = "offence.skill_type_stats";
/// A summoning skill's minion limit and permanent duration, which read minion data the game
/// data does not hold.
const MINION_DATA: &str = "offence.minion_data";

/// The skill-level prelude of offence: the skill's data, flags and stat bonuses, its skill type
/// stats (area, projectiles, chains), its durations, cooldown and uptime.
#[derive(Clone, Copy, Debug)]
pub struct SkillStats<'d> {
    tables: Tables<'d>,
}

impl<'d> SkillStats<'d> {
    /// The stage, reading PoB's constants and enums from `data`.
    #[must_use]
    pub fn new(data: &'d GameData) -> Self {
        Self {
            tables: Tables::new(data),
        }
    }
}

impl Stage for SkillStats<'_> {
    fn id(&self) -> StageId {
        ID
    }

    fn writes(&self) -> &'static [OutFamily] {
        &[
            OutFamily::OffenceSkill,
            OutFamily::Totems,
            OutFamily::Offence,
            OutFamily::CombinedDps,
        ]
    }

    fn run(&self, ctx: &mut StageCtx<'_>, invocation: &InvocationId) -> Result<(), CalcError> {
        let at = OffenceAt::of(invocation)?;
        let run = Run {
            list: Mods::skill(ctx, &at.skill)?,
            at,
            tables: self.tables,
        };
        if !prelude::run(&run, ctx)? {
            return Ok(());
        }
        let tick = run.constant("ServerTickRate")?;
        let cooldown = skill_types::run(&run, ctx, tick)?;
        timing::run(&run, ctx, tick, cooldown)
    }
}

/// One run of the stage: the skill, its mod list and the game data's tables.
struct Run<'t> {
    at: OffenceAt,
    list: Mods,
    tables: Tables<'t>,
}

impl Run<'_> {
    fn cfg(&self) -> CfgSel<'_> {
        CfgSel::Skill(&self.at.skill)
    }

    fn actor(&self) -> ActorRef {
        self.at.actor
    }

    /// `data.misc[key]`.
    fn constant(&self, key: &'static str) -> Result<f64, CalcError> {
        self.tables.constant("misc", key)
    }

    /// Whether the skill has PoB's skill type `name`.
    fn has_type(&self, ctx: &StageCtx<'_>, name: &'static str) -> Result<bool, CalcError> {
        let value = self.tables.constant("SkillType", name)?;
        let types = &ctx.skill_calc(&self.at.skill)?.cfg().skill.types;
        Ok(SkillTypeId::from_pob(value).is_some_and(|id| types.contains(&id)))
    }

    /// `skillFlags[name]`.
    fn skill_flag(&self, ctx: &StageCtx<'_>, name: &str) -> Result<bool, CalcError> {
        Ok(ctx.skill_calc(&self.at.skill)?.flags.contains(name))
    }

    /// `skillData[key]` as a number, if it is one.
    fn data(&self, ctx: &StageCtx<'_>, key: &str) -> Result<Option<f64>, CalcError> {
        let data = &ctx.skill_calc(&self.at.skill)?.data;
        Ok(data.get(key).and_then(lua_number))
    }

    /// Whether `skillData[key]` is truthy.
    fn truthy(&self, ctx: &StageCtx<'_>, key: &str) -> Result<bool, CalcError> {
        Ok(ctx.skill_calc(&self.at.skill)?.data.truthy(key))
    }

    /// `skillModList:Sum("BASE", skillCfg, names…)`.
    fn sum(&self, ctx: &mut StageCtx<'_>, names: &[&str]) -> Result<f64, CalcError> {
        self.list
            .sum(ctx, ModKind::Base, self.cfg(), &mod_names(names))
    }

    /// `skillModList:More(skillCfg, names…)`.
    fn more(&self, ctx: &mut StageCtx<'_>, names: &[&str]) -> Result<f64, CalcError> {
        self.list.more(ctx, self.cfg(), &mod_names(names))
    }

    /// `calcLib.mods(skillModList, skillCfg, names…)`: `1 + INC / 100`, then the More product.
    fn mods(&self, ctx: &mut StageCtx<'_>, names: &[&str]) -> Result<(f64, f64), CalcError> {
        let names = mod_names(names);
        let increased = self.list.sum(ctx, ModKind::Inc, self.cfg(), &names)?;
        Ok((
            1.0 + increased / 100.0,
            self.list.more(ctx, self.cfg(), &names)?,
        ))
    }

    /// `calcLib.mod(skillModList, skillCfg, names…)`.
    fn modifier(&self, ctx: &mut StageCtx<'_>, names: &[&str]) -> Result<f64, CalcError> {
        self.list.modifier(ctx, self.cfg(), &mod_names(names))
    }

    /// `skillModList:Flag(skillCfg, name)`.
    fn flag(&self, ctx: &mut StageCtx<'_>, name: &str) -> Result<bool, CalcError> {
        self.list.flag(ctx, self.cfg(), &mod_names(&[name]))
    }

    /// `skillModList:Flag(nil, name)`.
    fn flag_nil(&self, ctx: &mut StageCtx<'_>, name: &str) -> Result<bool, CalcError> {
        self.list.flag(ctx, CfgSel::Nil, &mod_names(&[name]))
    }

    /// Sets the actor's `output[stat]`.
    fn set(&self, ctx: &mut StageCtx<'_>, stat: OutStat, value: f64) -> Result<(), CalcError> {
        ctx.set_stat(self.actor(), stat, value)
    }

    /// Sets `skillFlags[name]`.
    fn set_flag(&self, ctx: &mut StageCtx<'_>, name: &str, value: bool) -> Result<(), CalcError> {
        ctx.set_skill_flag(&self.at.skill, name, value)
    }

    /// `skillModList:NewMod(modifier)`.
    fn add(&self, ctx: &mut StageCtx<'_>, modifier: Modifier) -> Result<(), CalcError> {
        ctx.add_skill_mod(&self.at.skill, modifier)
    }

    /// The actor's output `stat`, which an earlier step has set.
    fn stat(&self, ctx: &StageCtx<'_>, stat: OutStat) -> Result<f64, CalcError> {
        let value = ctx.state().stats(self.actor())?.get(stat);
        value.ok_or(CalcError::NotANumber {
            stage: ID,
            stat: stat.pob_name(),
        })
    }

    /// The actor's `output.ActionSpeedMod`.
    fn action_speed(&self, ctx: &StageCtx<'_>) -> Result<f64, CalcError> {
        let action = actor_number(ctx, self.actor(), "ActionSpeedMod")?;
        action.ok_or(CalcError::NotANumber {
            stage: ID,
            stat: "ActionSpeedMod",
        })
    }

    /// The number of projectiles PoB counts before its More product, and that product:
    /// `ProjectileCount + 2 × TwoAdditionalProjectilesChance / 100 +
    /// SurpassingProjectileChance / 100`, and `More(ProjectileCount)`.
    fn projectiles(&self, ctx: &mut StageCtx<'_>) -> Result<(f64, f64), CalcError> {
        let base = self.sum(ctx, &["ProjectileCount"])?
            + 2.0 * self.sum(ctx, &["TwoAdditionalProjectilesChance"])? / 100.0
            + self.sum(ctx, &["SurpassingProjectileChance"])? / 100.0;
        Ok((base, self.more(ctx, &["ProjectileCount"])?))
    }
}

/// What the exert loop reads of a warcry of the actor: `calcSkillDuration`,
/// `calcSkillCooldown`, `calcWarcryCastTime` and its stored uses.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct WarcryTimes {
    pub(super) duration: f64,
    pub(super) cooldown: f64,
    pub(super) cast_time: f64,
    pub(super) stored_uses: f64,
}

/// The [`WarcryTimes`] of the warcry `skill` of `actor`, from its own mod list and cfg.
pub(super) fn warcry_times(
    ctx: &mut StageCtx<'_>,
    actor: ActorRef,
    skill: &SkillRef,
    data: &GameData,
) -> Result<WarcryTimes, CalcError> {
    let run = Run {
        list: Mods::skill(ctx, skill)?,
        at: OffenceAt {
            actor,
            skill: skill.clone(),
            hand: None,
        },
        tables: Tables::new(data),
    };
    let tick = run.constant("ServerTickRate")?;
    let stored_uses = match run.data(ctx, "storedUses")? {
        Some(uses) => uses,
        None => run.sum(ctx, &["AdditionalCooldownUses"])?,
    };
    Ok(WarcryTimes {
        duration: timing::duration(&run, ctx)?,
        cooldown: skill_types::cooldown_inputs(&run, ctx)?
            .cooldown(tick)
            .seconds,
        cast_time: skill_types::warcry_cast_time(&run, ctx, tick)?,
        stored_uses,
    })
}

/// Reports `mechanic` as not calculated.
fn unsupported(ctx: &mut StageCtx<'_>, mechanic: &'static str) -> Result<(), CalcError> {
    ctx.diagnose(DiagnosticKind::Unsupported { mechanic })
}

/// The mod names of PoB's strings `names`.
fn mod_names(names: &[&str]) -> Box<[ModName]> {
    names.iter().map(|name| ModName::from_pob(name)).collect()
}
