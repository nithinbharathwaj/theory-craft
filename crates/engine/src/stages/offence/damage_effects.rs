//! Double and triple damage, the DPS multiplier and culling per pass, `offence.damage_effects`
//! (M3-15; CalcOffence.lua lines 4199-4269).

// Behaviour reference: Modules/CalcOffence.lua calcs.offence § double and triple damage, the DPS
// multiplier, trigger overlaps and culling (lines 4199-4268) @ 868135ae; the aftershock
// (lines 4338-4347) @ 60e8e7c4b

use tc_core::calc::damage_effects::{
    Cull, DamageChanceSums, DamageChances, Hits, Intimidating, cull_multiplier,
};
use tc_core::model::{ModKind, ModName, ModValue, SkillTypeId};
use tc_data::GameData;

use super::BuffMode;
use super::mods::{Mods, actor_number, lua_number};
use super::speed::{enemy_of, names};
use crate::stages::setup::tables::Tables;
use crate::{
    CalcError, CfgSel, HandStat, InvocationId, OffenceAt, OutFamily, OutStat, Stage, StageCtx,
    StageId,
};

const ID: StageId = StageId::new("offence.damage_effects");
const GAME_CONSTANTS: &str = "gameConstants";

#[derive(Debug)]
struct Names {
    triple: [ModName; 1],
    triple_on_crit: [ModName; 1],
    double: [ModName; 1],
    enemy_double: [ModName; 1],
    double_on_crit: [ModName; 1],
    warcry_max_hit: [ModName; 1],
    aftershock: [ModName; 1],
    dps: [ModName; 1],
    unique: [ModName; 1],
    rare_or_unique: [ModName; 1],
    critical_cull: [ModName; 1],
    crit_can_cull: [ModName; 1],
    cull: [ModName; 1],
    can_cull: [ModName; 1],
}

impl Names {
    fn new() -> Self {
        Self {
            triple: names(["TripleDamageChance"]),
            triple_on_crit: names(["TripleDamageChanceOnCrit"]),
            double: names(["DoubleDamageChance"]),
            enemy_double: names(["SelfDoubleDamageChance"]),
            double_on_crit: names(["DoubleDamageChanceOnCrit"]),
            warcry_max_hit: names(["Condition:WarcryMaxHit"]),
            aftershock: names(["AftershockChance"]),
            dps: names(["DPS"]),
            unique: names(["Condition:Unique"]),
            rare_or_unique: names(["Condition:RareOrUnique"]),
            critical_cull: names(["CriticalCullPercent"]),
            crit_can_cull: names(["CritCanCull"]),
            cull: names(["CullPercent"]),
            can_cull: names(["CanCull"]),
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct CullThresholds {
    unique: f64,
    rare: f64,
    normal: f64,
}

/// The double and triple damage, DPS multiplier and culling stage of one calculation.
#[derive(Debug)]
pub struct DamageEffects {
    mode: BuffMode,
    thresholds: CullThresholds,
    slam: SkillTypeId,
    names: Names,
}

impl DamageEffects {
    /// The stage in `mode`, reading the culling strike thresholds of `data`.
    ///
    /// # Errors
    ///
    /// [`CalcError::MissingData`] when the data lacks a culling strike threshold or the `Slam`
    /// skill type.
    pub fn new(data: &GameData, mode: BuffMode) -> Result<Self, CalcError> {
        let tables = Tables::new(data);
        let threshold = |key| tables.constant(GAME_CONSTANTS, key);
        let slam = tables.constant("SkillType", "Slam")?;
        let slam = SkillTypeId::from_pob(slam).ok_or(CalcError::MissingData {
            table: "SkillType",
            key: "Slam",
        })?;
        Ok(Self {
            mode,
            thresholds: CullThresholds {
                unique: threshold("CullingStrikeUniqueThreshold")?,
                rare: threshold("CullingStrikeRareThreshold")?,
                normal: threshold("CullingStrikeNormalThreshold")?,
            },
            slam,
            names: Names::new(),
        })
    }
}

impl Stage for DamageEffects {
    fn id(&self) -> StageId {
        ID
    }

    fn writes(&self) -> &'static [OutFamily] {
        &[
            OutFamily::Offence,
            OutFamily::HandOffence,
            OutFamily::OffenceDamageEffects,
        ]
    }

    fn run(&self, ctx: &mut StageCtx<'_>, invocation: &InvocationId) -> Result<(), CalcError> {
        let at = OffenceAt::of(invocation)?;
        let enemy = enemy_of(ctx, at.actor)?;
        let pass = Pass {
            mods: Mods::skill(ctx, &at.skill)?,
            enemy: Mods::actor(ctx, enemy)?,
            at,
        };
        let crit_chance = pass.required(ctx, HandStat::CritChance)?;
        self.double_and_triple(ctx, &pass, crit_chance)?;
        let dps_multiplier = self.dps_multiplier(ctx, &pass)?;
        self.cull(ctx, &pass, crit_chance, dps_multiplier)
    }
}

struct Pass {
    mods: Mods,
    enemy: Mods,
    at: OffenceAt,
}

impl Pass {
    fn sum(
        &self,
        ctx: &mut StageCtx<'_>,
        kind: ModKind,
        name: &[ModName],
    ) -> Result<f64, CalcError> {
        self.mods.sum(ctx, kind, self.at.cfg(), name)
    }

    fn set(&self, ctx: &mut StageCtx<'_>, stat: HandStat, value: f64) -> Result<(), CalcError> {
        ctx.set_pass_stat(&self.at, stat, value)
    }

    fn required(&self, ctx: &StageCtx<'_>, stat: HandStat) -> Result<f64, CalcError> {
        let value = ctx.pass_stat(&self.at, stat)?;
        value.ok_or(not_a_number(stat.pob_name()))
    }
}

const fn not_a_number(stat: &'static str) -> CalcError {
    CalcError::NotANumber { stage: ID, stat }
}

fn number_or_nil(value: Option<&ModValue>, stat: &'static str) -> Result<Option<f64>, CalcError> {
    match value {
        None | Some(ModValue::Bool(false)) => Ok(None),
        Some(value) => lua_number(value).map(Some).ok_or(not_a_number(stat)),
    }
}

impl DamageEffects {
    fn double_and_triple(
        &self,
        ctx: &mut StageCtx<'_>,
        pass: &Pass,
        crit_chance: f64,
    ) -> Result<(), CalcError> {
        let names = &self.names;
        let enemy_double = if self.mode.is_effective() {
            let cfg = pass.at.cfg();
            pass.enemy
                .sum(ctx, ModKind::Base, cfg, &names.enemy_double)?
        } else {
            0.0
        };
        let sums = DamageChanceSums {
            triple: pass.sum(ctx, ModKind::Base, &names.triple)?,
            triple_on_crit: pass.sum(ctx, ModKind::Base, &names.triple_on_crit)?,
            double: pass.sum(ctx, ModKind::Base, &names.double)?,
            enemy_double,
            double_on_crit: pass.sum(ctx, ModKind::Base, &names.double_on_crit)?,
        };
        let intimidating = match actor_number(ctx, pass.at.actor, "IntimidatingUpTimeRatio")? {
            Some(_) if pass.mods.flag(ctx, CfgSel::Nil, &names.warcry_max_hit)? => {
                Some(Intimidating::MaxHit)
            }
            Some(uptime) => Some(Intimidating::Uptime(uptime)),
            None => None,
        };
        let chances = DamageChances::new(&sums, crit_chance, intimidating);
        let scaled = pass.required(ctx, HandStat::ScaledDamageEffect)?;
        for (stat, value) in [
            (HandStat::TripleDamageChanceOnCrit, chances.triple_on_crit),
            (HandStat::TripleDamageChance, chances.triple),
            (HandStat::TripleDamageEffect, chances.triple_effect),
            (HandStat::DoubleDamageChanceOnCrit, chances.double_on_crit),
            (HandStat::DoubleDamageChance, chances.double),
            (HandStat::DoubleDamageEffect, chances.double_effect),
            (HandStat::ScaledDamageEffect, chances.scale(scaled)),
        ] {
            pass.set(ctx, stat, value)?;
        }
        Ok(())
    }

    fn aftershock(&self, ctx: &mut StageCtx<'_>, pass: &Pass) -> Result<f64, CalcError> {
        let calc = ctx.skill_calc(&pass.at.skill)?;
        let slams = calc.cfg().skill.types.contains(&self.slam)
            && !calc.data.truthy("cannotCauseAftershock");
        let effect = if slams {
            let chance = pass.sum(ctx, ModKind::Base, &self.names.aftershock)?;
            pass.set(ctx, HandStat::AftershockChance, chance)?;
            1.0 + chance / 100.0
        } else {
            1.0
        };
        pass.set(ctx, HandStat::AftershockEffect, effect)?;
        Ok(effect)
    }

    fn dps_multiplier(&self, ctx: &mut StageCtx<'_>, pass: &Pass) -> Result<f64, CalcError> {
        let aftershock = self.aftershock(ctx, pass)?;
        let skill = &pass.at.skill;
        let data = &ctx.skill_calc(skill)?.data;
        let base = number_or_nil(data.get("dpsMultiplier"), "dpsMultiplier")?;
        let overlaps = data.truthy("triggerOverlapsDuration") && data.truthy("triggerRate");
        let rate = data.get("triggerRate").and_then(lua_number);
        let dps = pass
            .mods
            .modifier(ctx, CfgSel::Skill(skill), &self.names.dps)?;
        let mut multiplier = base.unwrap_or(1.0) * dps * aftershock;
        if overlaps && let Some(duration) = actor_number(ctx, pass.at.actor, "Duration")? {
            let overlaps = rate.ok_or(not_a_number("triggerRate"))? * duration;
            ctx.set_stat(pass.at.actor, OutStat::TriggerOverlaps, overlaps)?;
            multiplier *= overlaps;
        }
        pass.set(ctx, HandStat::DpsMultiplier, multiplier)?;
        Ok(multiplier)
    }

    fn cull(
        &self,
        ctx: &mut StageCtx<'_>,
        pass: &Pass,
        crit_chance: f64,
        dps_multiplier: f64,
    ) -> Result<(), CalcError> {
        let names = &self.names;
        let hit_chance = pass.required(ctx, HandStat::HitChance)?;
        let actor = pass.at.actor;
        let speed = match actor_number(ctx, actor, "HitSpeed")? {
            Some(speed) => Some(speed),
            None => actor_number(ctx, actor, "Speed")?,
        };
        let speed = speed.ok_or(not_a_number("Speed"))?;
        let hit_rate = hit_chance / 100.0 * speed * dps_multiplier;
        let threshold = self.threshold(ctx, pass)?;
        let critical = match self.cull_override(ctx, pass, &names.critical_cull)? {
            Some(ModValue::Number(percent)) => percent,
            Some(_) => return Err(not_a_number("CriticalCullPercent")),
            None => self.can_cull(ctx, pass, &names.crit_can_cull, threshold)?,
        };
        let regular = match self.cull_override(ctx, pass, &names.cull)? {
            Some(percent) => lua_number(&percent).ok_or(not_a_number("CullPercent"))?,
            None => self.can_cull(ctx, pass, &names.can_cull, threshold)?,
        };
        let cull = Cull {
            critical,
            regular,
            increased: pass.sum(ctx, ModKind::Inc, &names.cull)?,
        };
        let hits = if ctx.skill_calc(&pass.at.skill)?.flags.contains("fakeHit") {
            Hits::Fake
        } else {
            Hits::Real
        };
        let percent = cull.percent(crit_chance, hit_rate, hits);
        ctx.set_stat(actor, OutStat::CullPercent, percent)?;
        ctx.set_stat(actor, OutStat::CullMultiplier, cull_multiplier(percent))
    }

    fn threshold(&self, ctx: &mut StageCtx<'_>, pass: &Pass) -> Result<f64, CalcError> {
        let names = &self.names;
        Ok(if pass.enemy.flag(ctx, CfgSel::Nil, &names.unique)? {
            self.thresholds.unique
        } else if pass.enemy.flag(ctx, CfgSel::Nil, &names.rare_or_unique)? {
            self.thresholds.rare
        } else {
            self.thresholds.normal
        })
    }

    fn cull_override(
        &self,
        ctx: &mut StageCtx<'_>,
        pass: &Pass,
        percent: &[ModName],
    ) -> Result<Option<ModValue>, CalcError> {
        let value = pass.mods.override_value(ctx, pass.at.cfg(), percent)?;
        Ok(value.filter(|value| !matches!(value, ModValue::Bool(false))))
    }

    fn can_cull(
        &self,
        ctx: &mut StageCtx<'_>,
        pass: &Pass,
        can: &[ModName],
        threshold: f64,
    ) -> Result<f64, CalcError> {
        let can = pass.mods.flag(ctx, pass.at.cfg(), can)?;
        Ok(if can { threshold } else { 0.0 })
    }
}

#[cfg(test)]
mod tests;
