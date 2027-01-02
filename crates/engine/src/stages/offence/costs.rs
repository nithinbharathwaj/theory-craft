//! Costs and the `DealNo*` flags, `offence.costs` (M3-10; CalcOffence.lua lines 2344-2582).

// Behaviour reference: Modules/CalcOffence.lua calcs.offence § calculate costs, Eldritch
// Battery, Sacrificial Zeal, preDamageFunc and corpse explosions (lines 2344-2575) @ 868135ae;
// the skill without a base cost (lines 2428-2430) and Mysticism (lines 2485-2502) @ 60e8e7c4b

use tc_core::calc::cost::{CostPool, CostSums, ReservedMana, Resource, ResourceSums, costs};
use tc_core::calc::pob_math::lua::{floor, min};
use tc_core::model::{ModFlags, ModKind, ModName, ModValue, SkillTypeId};
use tc_core::stats::OutStat;
use tc_data::{GameData, Skill, SkillLevel};

use super::mods::{Mods, lua_number};
use crate::stages::setup::new_mod::NewMod;
use crate::stages::setup::tables::Tables;
use crate::{
    ActorRef, CalcError, CfgSel, DiagnosticKind, InvocationId, OffenceAt, OutFamily, SkillData,
    Stage, StageCtx, StageId, embedded_hook,
};

/// The bytes reserved per byte of a skill's record before decoding it, as setup reserves them.
const BYTES_PER_RECORD_BYTE: usize = 4;

/// The record of the skill's granted effect in `data`, charging the budget for decoding it.
pub(super) fn granted_effect(
    data: &GameData,
    ctx: &mut StageCtx<'_>,
    at: &OffenceAt,
) -> Result<Option<Skill>, CalcError> {
    let id = at.skill.id().as_str();
    let len = data.skill_record_len(id).unwrap_or(0);
    ctx.reserve_bytes(len.saturating_mul(BYTES_PER_RECORD_BYTE))?;
    data.skill(id).map_err(CalcError::SkillData)
}

/// The share of the mana cost Sacrificial Zeal adds as spell physical damage.
const SACRIFICIAL_ZEAL: f64 = 0.25;

/// The `offence.costs` stage: each resource's cost, the mana payable pool, and the effects that
/// read them.
#[derive(Clone, Copy, Debug)]
pub struct Costs<'d> {
    data: &'d GameData,
}

impl<'d> Costs<'d> {
    /// The stage reading the skills and enums of `data`.
    #[must_use]
    pub fn new(data: &'d GameData) -> Self {
        Self { data }
    }

    /// The skill's granted effect, charging the budget for decoding it.
    fn granted_effect(&self, ctx: &mut StageCtx<'_>, at: &OffenceAt) -> Result<Skill, CalcError> {
        granted_effect(self.data, ctx, at)?.ok_or(CalcError::NoSkillLevel)
    }

    /// Whether the skill has the `SkillType` `key`.
    fn has_type(
        &self,
        ctx: &StageCtx<'_>,
        at: &OffenceAt,
        key: &'static str,
    ) -> Result<bool, CalcError> {
        let kind = Tables::new(self.data).constant("SkillType", key)?;
        let kind = SkillTypeId::from_pob(kind).ok_or(CalcError::MissingData {
            table: "SkillType",
            key,
        })?;
        Ok(ctx.skill_calc(&at.skill)?.cfg().skill.types.contains(&kind))
    }

    /// The mana reservation that becomes part of the mana cost, for a skill of type
    /// `ReservationBecomesCost`.
    fn reserved_mana(
        &self,
        ctx: &StageCtx<'_>,
        at: &OffenceAt,
    ) -> Result<Option<ReservedMana>, CalcError> {
        if !self.has_type(ctx, at, "ReservationBecomesCost")? {
            return Ok(None);
        }
        let calc = ctx.skill_calc(&at.skill)?;
        let number = |key| data_number(&calc.data, key, self.id());
        let mana = ctx.state().stats(at.actor)?.get(OutStat::Mana);
        Ok(Some(ReservedMana {
            flat: number("manaReservationFlat")?.unwrap_or(0.0),
            percent: number("manaReservationPercent")?.unwrap_or(0.0),
            mana: mana.unwrap_or(0.0),
        }))
    }
}

impl Stage for Costs<'_> {
    fn id(&self) -> StageId {
        StageId::new("offence.costs")
    }

    fn writes(&self) -> &'static [OutFamily] {
        &[OutFamily::OffenceCosts]
    }

    fn run(&self, ctx: &mut StageCtx<'_>, invocation: &InvocationId) -> Result<(), CalcError> {
        let at = OffenceAt::of(invocation)?;
        let mods = Mods::skill(ctx, &at.skill)?;
        let skill = self.granted_effect(ctx, &at)?;
        let level = Level::of(ctx.skill_calc(&at.skill)?.level, &skill);
        if !mods.flag(ctx, at.cfg(), &[name("HasNoCost")])? && level.has_cost()? {
            let spell = self.has_type(ctx, &at, "Spell")?;
            let sums = sums(ctx, mods, &at, level, spell, self.id())?;
            let reserved = self.reserved_mana(ctx, &at)?;
            write_costs(ctx, at.actor, &sums, reserved)?;
        }
        write_payable_pool(ctx, at.actor)?;
        sacrificial_zeal(ctx, mods, &at)?;
        if let Some(function) = &skill.pre_damage {
            match embedded_hook(&function.key) {
                Some(hook) => match hook {},
                None => unsupported(ctx, "skill.embedded_function")?,
            }
        }
        let calc = ctx.skill_calc(&at.skill)?;
        if calc.data.truthy("explodeCorpse") || calc.flags.contains("monsterExplode") {
            unsupported(ctx, "offence.corpse_explosion")?;
        }
        Ok(())
    }
}

fn name(pob: &str) -> ModName {
    ModName::from_pob(pob)
}

fn unsupported(ctx: &mut StageCtx<'_>, mechanic: &'static str) -> Result<(), CalcError> {
    ctx.diagnose(DiagnosticKind::Unsupported { mechanic })
}

/// `skillData[key]` as PoB does arithmetic on it: `None` when nil or `false`.
fn data_number(
    data: &SkillData,
    key: &'static str,
    stage: StageId,
) -> Result<Option<f64>, CalcError> {
    match data.get(key) {
        None | Some(ModValue::Bool(false)) => Ok(None),
        Some(value) => lua_number(value)
            .map(Some)
            .ok_or(CalcError::NotANumber { stage, stat: key }),
    }
}

/// The level record of the skill's active effect, read only when a cost needs it.
#[derive(Clone, Copy, Debug)]
enum Level<'s> {
    /// The effect's level record.
    Known(&'s SkillLevel),
    /// No level is known: a cost is read only where every level of the effect has the same.
    Unknown(&'s Skill),
    /// The effect has no record at its level.
    Missing,
}

impl<'s> Level<'s> {
    fn of(level: Option<u32>, skill: &'s Skill) -> Self {
        match level {
            Some(level) => skill.levels.get(level).map_or(Self::Missing, Self::Known),
            None => Self::Unknown(skill),
        }
    }

    /// Whether `grantedEffectLevel.cost` names any resource, even at a cost of 0.
    fn has_cost(self) -> Result<bool, CalcError> {
        match self {
            Self::Known(level) => Ok(!level.cost.is_empty()),
            Self::Unknown(skill) => {
                let mut costed = skill.levels.iter().map(|(_, level)| !level.cost.is_empty());
                let first = costed.next().ok_or(CalcError::NoSkillLevel)?;
                costed
                    .all(|has| has == first)
                    .then_some(first)
                    .ok_or(CalcError::NoSkillLevel)
            }
            Self::Missing => Err(CalcError::NoSkillLevel),
        }
    }

    /// `grantedEffectLevel.cost[resource]`.
    fn cost(self, resource: Resource) -> Result<Option<f64>, CalcError> {
        let of = |level: &SkillLevel| {
            let cost = level
                .cost
                .iter()
                .find(|(name, _)| **name == *resource.pob_name());
            cost.map(|(_, cost)| *cost)
        };
        match self {
            Self::Known(level) => Ok(of(level)),
            Self::Unknown(skill) => {
                let mut costs = skill.levels.iter().map(|(_, level)| of(level));
                let first = costs.next().ok_or(CalcError::NoSkillLevel)?;
                let held = first.unwrap_or(0.0);
                let same = |cost: Option<f64>| cost.unwrap_or(0.0).total_cmp(&held).is_eq();
                costs
                    .all(same)
                    .then_some(first)
                    .ok_or(CalcError::NoSkillLevel)
            }
            Self::Missing => Err(CalcError::NoSkillLevel),
        }
    }
}

/// PoB's name of a cost pool, the `type` of its resources.
const fn pool_name(pool: CostPool) -> &'static str {
    match pool {
        CostPool::Mana => "Mana",
        CostPool::Life => "Life",
        CostPool::Es => "ES",
        CostPool::Ward => "Ward",
        CostPool::Soul => "Soul",
        CostPool::Rage => "Rage",
    }
}

/// Every mod sum the costs read from the skill's mod list, with the skill cfg.
fn sums(
    ctx: &mut StageCtx<'_>,
    mods: Mods,
    at: &OffenceAt,
    level: Level<'_>,
    spell: bool,
    stage: StageId,
) -> Result<CostSums, CalcError> {
    let cfg = at.cfg();
    let base = |ctx: &mut StageCtx<'_>, names: &[ModName]| mods.sum(ctx, ModKind::Base, cfg, names);
    let fraction =
        |ctx: &mut StageCtx<'_>, pob: &str| base(ctx, &[name(pob)]).map(|sum| sum / 100.0);
    let hybrid = base(ctx, &[name("HybridManaAndLifeCost_Life")])?;
    let mut sums = CostSums {
        support_more: mods.more(ctx, cfg, &[name("SupportManaMultiplier")])?,
        more_cost: mods.more(ctx, cfg, &[name("Cost")])?,
        additional_life: fraction(ctx, "BaseManaCostAsLifeCost")?,
        additional_es: fraction(ctx, "ManaCostAsEnergyShieldCost")?,
        hybrid_life: min(hybrid, 100.0) / 100.0,
        ward_of_life: fraction(ctx, "WardCostAsPercentOfLifeCost")?,
        ward_of_mana: fraction(ctx, "WardCostAsPercentOfManaCost")?,
        life_instead_of_mana: mods.flag(ctx, cfg, &[name("CostLifeInsteadOfMana")])?,
        rage_instead_of_souls: mods.flag(ctx, cfg, &[name("CostRageInsteadOfSouls")])?,
        ..CostSums::default()
    };
    sums.es_instead_of_mana = mods.flag(ctx, cfg, &[name("SpellCostESInsteadOfMana")])? && spell;
    let moves_mana = sums.life_instead_of_mana || sums.es_instead_of_mana || sums.hybrid_life > 0.0;
    for resource in Resource::ALL {
        let r = resource.pob_name();
        let pool = pool_name(resource.pool());
        let upfront = |ctx: &mut StageCtx<'_>, names: &[ModName]| {
            if resource.is_upfront() {
                base(ctx, names)
            } else {
                Ok(0.0)
            }
        };
        let overridden = mods.override_value(ctx, cfg, &[name(&format!("Base{r}CostOverride"))])?;
        let skill_cost = match overridden {
            Some(value) => Some(lua_number(&value).ok_or(CalcError::NotANumber {
                stage,
                stat: "Base<resource>CostOverride",
            })?),
            None => level.cost(resource)?,
        };
        let own_total = if moves_mana && resource.pool() == CostPool::Mana {
            upfront(ctx, &[name(&format!("{r}Cost"))])?
        } else {
            0.0
        };
        let mut increases = vec![name(&format!("{pool}Cost"))];
        if resource.has_generic_mults() {
            increases.push(name("Cost"));
        }
        let efficiency = [
            name(&format!("{pool}CostEfficiency")),
            name("CostEfficiency"),
        ];
        sums.resources[resource] = ResourceSums {
            skill_cost,
            no_mult: base(ctx, &[name(&format!("{r}CostNoMult"))])?,
            cost_base: upfront(ctx, &[name(&format!("{r}CostBase"))])?,
            total: upfront(ctx, &[name(&format!("{r}Cost")), name("Cost")])?,
            own_total,
            efficiency: mods.modifier(ctx, cfg, &efficiency)?,
            more: mods.more(ctx, cfg, &[name(&format!("{pool}Cost"))])?,
            inc: mods.sum(ctx, ModKind::Inc, cfg, &increases)?,
        };
    }
    Ok(sums)
}

/// The output stats of one resource's cost.
struct CostStats {
    has: OutStat,
    cost: OutStat,
    raw: Option<OutStat>,
}

/// The output stats of `resource`: named by the resource, a cost per minute as one per second.
const fn cost_stats(resource: Resource) -> CostStats {
    use OutStat as S;
    let (has, cost, raw) = match resource {
        Resource::Mana => (S::ManaHasCost, S::ManaCost, Some(S::ManaCostRaw)),
        Resource::Life => (S::LifeHasCost, S::LifeCost, None),
        Resource::Es => (S::ESHasCost, S::ESCost, None),
        Resource::Ward => (S::WardHasCost, S::WardCost, None),
        Resource::Soul => (S::SoulHasCost, S::SoulCost, None),
        Resource::Rage => (S::RageHasCost, S::RageCost, None),
        Resource::ManaPercent => (
            S::ManaPercentHasCost,
            S::ManaPercentCost,
            Some(S::ManaPercentCostRaw),
        ),
        Resource::EsPercent => (S::ESPercentHasCost, S::ESPercentCost, None),
        Resource::LifePercent => (S::LifePercentHasCost, S::LifePercentCost, None),
        Resource::WardPercent => (S::WardPercentHasCost, S::WardPercentCost, None),
        Resource::ManaPerMinute => (
            S::ManaPerSecondHasCost,
            S::ManaPerSecondCost,
            Some(S::ManaPerSecondCostRaw),
        ),
        Resource::LifePerMinute => (S::LifePerSecondHasCost, S::LifePerSecondCost, None),
        Resource::WardPerMinute => (S::WardPerSecondHasCost, S::WardPerSecondCost, None),
        Resource::ManaPercentPerMinute => (
            S::ManaPercentPerSecondHasCost,
            S::ManaPercentPerSecondCost,
            Some(S::ManaPercentPerSecondCostRaw),
        ),
        Resource::LifePercentPerMinute => (
            S::LifePercentPerSecondHasCost,
            S::LifePercentPerSecondCost,
            None,
        ),
        Resource::EsPerMinute => (S::ESPerSecondHasCost, S::ESPerSecondCost, None),
        Resource::EsPercentPerMinute => (
            S::ESPercentPerSecondHasCost,
            S::ESPercentPerSecondCost,
            None,
        ),
    };
    CostStats { has, cost, raw }
}

/// Writes each resource's cost, in PoB's order.
fn write_costs(
    ctx: &mut StageCtx<'_>,
    actor: ActorRef,
    sums: &CostSums,
    reserved: Option<ReservedMana>,
) -> Result<(), CalcError> {
    for (resource, cost) in costs(sums, reserved).iter() {
        let stats = cost_stats(resource);
        ctx.set_flag(actor, stats.has, cost.has_cost)?;
        ctx.set_stat(actor, stats.cost, cost.cost)?;
        if let (Some(stat), Some(raw)) = (stats.raw, cost.raw) {
            ctx.set_stat(actor, stat, raw)?;
        }
    }
    Ok(())
}

/// `ManaCostPayablePool`: unreserved mana, and energy shield when it protects mana (Eldritch
/// Battery).
fn write_payable_pool(ctx: &mut StageCtx<'_>, actor: ActorRef) -> Result<(), CalcError> {
    let protects = [name("EnergyShieldProtectsMana")];
    let protects = Mods::actor(ctx, actor)?.flag(ctx, CfgSel::Nil, &protects)?;
    let stats = ctx.state().stats(actor)?;
    let unreserved = stats.get(OutStat::ManaUnreserved).unwrap_or(0.0);
    let shield = if protects {
        stats.get(OutStat::EnergyShield).unwrap_or(0.0)
    } else {
        0.0
    };
    ctx.set_stat(actor, OutStat::ManaCostPayablePool, unreserved + shield)
}

/// Sacrificial Zeal: spell physical damage of a quarter of the mana cost.
fn sacrificial_zeal(ctx: &mut StageCtx<'_>, mods: Mods, at: &OffenceAt) -> Result<(), CalcError> {
    let zeal = mods.flag(ctx, CfgSel::Nil, &[name("Condition:SacrificialZeal")])?;
    let stats = ctx.state().stats(at.actor)?;
    if !zeal || stats.flag(OutStat::ManaHasCost) != Some(true) {
        return Ok(());
    }
    let added = floor(stats.get(OutStat::ManaCost).unwrap_or(0.0) * SACRIFICIAL_ZEAL);
    for stat in ["PhysicalMin", "PhysicalMax"] {
        let modifier = NewMod::new(stat, ModKind::Base, added)
            .source("Sacrificial Zeal")
            .flags(ModFlags::SPELL)
            .build();
        ctx.add_skill_mod(&at.skill, modifier)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests;
