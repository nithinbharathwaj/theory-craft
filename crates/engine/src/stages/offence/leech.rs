//! Leech, gain on hit, gain on kill and enemy regeneration per pass, `offence.leech`, then the
//! hands combined, `offence.combine_leech` (M5-09; design note 0025).

// Behaviour reference: Modules/CalcOffence.lua getDmgTypeLeechPercent (lines 572-615),
// calcs.offence § can deal (lines 2576-2581), § leech per hand, gain on hit and on kill, enemy
// regeneration (lines 4620-4798) @ 868135ae

mod combine;
mod names;
mod stats;
#[cfg(test)]
mod tests;

use tc_core::calc::damage::{DamageType, DamageTypeMap};
use tc_core::calc::leech::{self, HandLeech, LeechRange, Resource, TypeHit};
use tc_core::calc::pob_math::lua;
use tc_core::model::ModKind;
use tc_core::stats::OutStat;
use tc_data::GameData;

pub use combine::CombineLeech;

use self::names::Names;
use self::stats::PassStats;
use super::hit_damage::stats::{RangeStats, type_stats};
use super::mods::Mods;
use crate::stages::setup::tables::Tables;
use crate::{
    ActorRef, CalcError, CfgSel, DiagnosticKind, HandStat, InvocationId, OffenceAt, OffenceCall,
    OutFamily, Stage, StageCtx, StageId,
};

const ID: StageId = StageId::new("offence.leech");

/// The mechanic reported for leech based on another type's damage.
const CONVERSION: &str = "offence.leech_conversion";

/// The game constants the leech stages read (`data.misc`).
#[derive(Clone, Copy, Debug)]
struct Constants {
    cap: f64,
    base_duration: f64,
}

impl Constants {
    fn new(data: &GameData) -> Result<Self, CalcError> {
        let tables = Tables::new(data);
        Ok(Self {
            cap: tables.constant("misc", "LeechDmgCap")?,
            base_duration: tables.constant("misc", "LeechBaseDuration")?,
        })
    }
}

/// The leech stage of one calculation.
#[derive(Debug)]
pub struct Leech {
    constants: Constants,
    names: Names,
}

impl Leech {
    /// The stage reading the game data's leech constants.
    ///
    /// # Errors
    ///
    /// [`CalcError::MissingData`] when the data lacks `LeechDmgCap` or `LeechBaseDuration`.
    pub fn new(data: &GameData) -> Result<Self, CalcError> {
        Ok(Self {
            constants: Constants::new(data)?,
            names: Names::new(),
        })
    }
}

impl Stage for Leech {
    fn id(&self) -> StageId {
        ID
    }

    fn writes(&self) -> &'static [OutFamily] {
        &[OutFamily::Offence, OutFamily::HandOffence]
    }

    fn run(&self, ctx: &mut StageCtx<'_>, invocation: &InvocationId) -> Result<(), CalcError> {
        let pass = Pass::of(ctx, invocation)?;
        let amounts = self.amounts(ctx, &pass)?;
        let hit_rate = pass.hit_rate(ctx)?;
        self.instances(ctx, &pass, &amounts, hit_rate)?;
        self.gain_on_hit(ctx, &pass, hit_rate)?;
        self.gain_on_kill(ctx, &pass)?;
        self.enemy_regen(ctx, &pass)
    }
}

/// The stores, flags and pass one invocation reads.
struct Pass {
    at: OffenceAt,
    mods: Mods,
    enemy: Mods,
    hit: bool,
    totem: bool,
    no_gain_on_hit: bool,
    split_hit_rate: bool,
}

impl Pass {
    fn of(ctx: &StageCtx<'_>, invocation: &InvocationId) -> Result<Self, CalcError> {
        let at = OffenceAt::of(invocation)?;
        let calc = ctx.skill_calc(&at.skill)?;
        let flag = |name| calc.flags.contains(name);
        let no_gain_on_hit = flag("mine") || flag("trap") || flag("totem") || flag("fakeHit");
        let split_hit_rate =
            flag("bothWeaponAttack") && !calc.data.truthy("combinesHitsWhenDualWielding");
        Ok(Self {
            hit: flag("hit"),
            totem: flag("totem"),
            no_gain_on_hit,
            split_hit_rate,
            mods: Mods::skill(ctx, &at.skill)?,
            enemy: Mods::actor(ctx, ActorRef::Enemy)?,
            at,
        })
    }

    fn put(&self, ctx: &mut StageCtx<'_>, stat: HandStat, value: f64) -> Result<(), CalcError> {
        ctx.set_pass_stat(&self.at, stat, value)
    }

    fn put_range(
        &self,
        ctx: &mut StageCtx<'_>,
        stats: stats::RangeStats,
        range: LeechRange,
    ) -> Result<(), CalcError> {
        self.put(ctx, stats.average, range.average)?;
        self.put(ctx, stats.min, range.min)?;
        self.put(ctx, stats.max, range.max)
    }

    /// A number of the pass output, `nil` read as 0.
    fn or_zero(&self, ctx: &StageCtx<'_>, stat: HandStat) -> Result<f64, CalcError> {
        Ok(ctx.pass_stat(&self.at, stat)?.unwrap_or(0.0))
    }

    /// A number of the pass output PoB does arithmetic on.
    fn required(&self, ctx: &StageCtx<'_>, stat: HandStat) -> Result<f64, CalcError> {
        ctx.pass_stat(&self.at, stat)?
            .ok_or_else(|| not_a_number(stat.pob_name()))
    }

    /// The pass's hits per second: hit chance, the skill's hit rate and the DPS multiplier.
    fn hit_rate(&self, ctx: &StageCtx<'_>) -> Result<f64, CalcError> {
        let hit_chance = self.required(ctx, HandStat::HitChance)?;
        let stats = ctx.state().stats(self.at.actor)?;
        let speed = stats.get(OutStat::HitSpeed).or(stats.get(OutStat::Speed));
        let speed = speed.ok_or_else(|| not_a_number("Speed"))?;
        let dps_multiplier = self.required(ctx, HandStat::DpsMultiplier)?;
        Ok(hit_chance / 100.0 * speed * dps_multiplier)
    }
}

/// The Lua error PoB raises doing arithmetic on `stat` when it is not a number.
const fn not_a_number(stat: &'static str) -> CalcError {
    CalcError::NotANumber { stage: ID, stat }
}

/// Which inner pass: crits first, then non-crits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Strike {
    Crit,
    NonCrit,
}

/// One value per resource.
#[derive(Clone, Copy, Debug, Default)]
struct PerResource<T> {
    life: T,
    mana: T,
    energy_shield: T,
}

impl<T> PerResource<T> {
    const fn get(&self, resource: Resource) -> &T {
        match resource {
            Resource::Life => &self.life,
            Resource::Mana => &self.mana,
            Resource::EnergyShield => &self.energy_shield,
        }
    }

    const fn get_mut(&mut self, resource: Resource) -> &mut T {
        match resource {
            Resource::Life => &mut self.life,
            Resource::Mana => &mut self.mana,
            Resource::EnergyShield => &mut self.energy_shield,
        }
    }
}

/// A resource's leech per inner pass.
#[derive(Clone, Copy, Debug, Default)]
struct Amounts {
    crit: LeechRange,
    hit: LeechRange,
}

impl Leech {
    /// Each resource's leech of the crit and the non-crit hit, written with each type's
    /// percent.
    fn amounts(
        &self,
        ctx: &mut StageCtx<'_>,
        pass: &Pass,
    ) -> Result<PerResource<Amounts>, CalcError> {
        let names = &self.names;
        let ghost_reaver = pass.mods.flag(ctx, CfgSel::Nil, &names.ghost_reaver)?;
        let can_hit = self.can_hit(ctx, pass)?;
        let averages = ctx
            .offence_call(pass.at.actor)?
            .and_then(OffenceCall::hit_averages)
            .ok_or(CalcError::NoHitAverages)?;
        let mut amounts = PerResource::<Amounts>::default();
        let mut converted = false;
        for strike in [Strike::Crit, Strike::NonCrit] {
            let crit = strike == Strike::Crit;
            ctx.set_cfg_condition(&pass.at.skill, pass.at.hand, names.critical_strike, crit)?;
            let blocked = self.blocked(ctx, pass)?;
            let total = if crit { averages.crit } else { averages.hit };
            let mut ranges = PerResource::<LeechRange>::default();
            for kind in DamageType::ALL {
                if !can_hit[kind] {
                    continue;
                }
                let percents = self.percents(ctx, pass, kind, blocked, ghost_reaver)?;
                converted |= percents.converted;
                let percents = percents.values;
                for resource in Resource::ALL {
                    let stat = stats::pass(resource).leech_from(kind);
                    pass.put(ctx, stat, *percents.get(resource))?;
                }
                let hit = type_hit(ctx, pass, kind, strike)?;
                let Some(leechable) = LeechRange::leechable(self.constants.cap, total, hit) else {
                    continue;
                };
                for resource in Resource::ALL {
                    let fraction = *percents.get(resource) / 100.0;
                    if fraction > 0.0 {
                        ranges.get_mut(resource).add(leechable, fraction);
                    }
                }
            }
            for resource in Resource::ALL {
                let stats = stats::pass(resource);
                let range = *ranges.get(resource);
                let (written, held) = match strike {
                    Strike::Crit => (stats.crit, &mut amounts.get_mut(resource).crit),
                    Strike::NonCrit => (stats.hit, &mut amounts.get_mut(resource).hit),
                };
                *held = range;
                pass.put_range(ctx, written, range)?;
            }
        }
        if converted {
            ctx.diagnose(DiagnosticKind::Unsupported {
                mechanic: CONVERSION,
            })?;
        }
        Ok(amounts)
    }

    /// PoB's `canDeal` with the skill's hit flag: whether each type can hit at all.
    fn can_hit(
        &self,
        ctx: &mut StageCtx<'_>,
        pass: &Pass,
    ) -> Result<DamageTypeMap<bool>, CalcError> {
        let mut can_hit = DamageTypeMap::default();
        for kind in DamageType::ALL {
            let deal_no = &self.names.deal_no[kind];
            let cfg = CfgSel::Skill(&pass.at.skill);
            can_hit[kind] = pass.hit && !pass.mods.flag(ctx, cfg, deal_no)?;
        }
        Ok(can_hit)
    }

    /// The resources this inner pass cannot leech, in PoB's order of asking.
    fn blocked(&self, ctx: &mut StageCtx<'_>, pass: &Pass) -> Result<PerResource<bool>, CalcError> {
        let mut blocked = |resource| {
            let names = self.names.of(resource);
            let cfg = pass.at.cfg();
            Ok::<_, CalcError>(
                pass.mods.flag(ctx, cfg, &names.cannot_leech)?
                    || pass
                        .enemy
                        .flag(ctx, CfgSel::Nil, &names.cannot_leech_from_enemy)?
                    || pass.mods.flag(ctx, cfg, &names.cannot_gain)?,
            )
        };
        Ok(PerResource {
            life: blocked(Resource::Life)?,
            energy_shield: blocked(Resource::EnergyShield)?,
            mana: blocked(Resource::Mana)?,
        })
    }

    /// Each resource's leech percent of `kind`, a totem's life leech to its owner, and Ghost
    /// Reaver's life leech moved to energy shield.
    fn percents(
        &self,
        ctx: &mut StageCtx<'_>,
        pass: &Pass,
        kind: DamageType,
        blocked: PerResource<bool>,
        ghost_reaver: bool,
    ) -> Result<Percents, CalcError> {
        let mut percents = Percents::default();
        if pass.totem {
            if !blocked.life {
                let names = &self.names.totem_leech;
                percents.values.life = pass.mods.sum(ctx, ModKind::Base, pass.at.cfg(), names)?;
            }
        } else {
            for resource in [Resource::Life, Resource::Mana, Resource::EnergyShield] {
                if !*blocked.get(resource) {
                    let (percent, converted) = self.type_percent(ctx, pass, resource, kind)?;
                    *percents.values.get_mut(resource) = percent;
                    percents.converted |= converted;
                }
            }
        }
        if ghost_reaver && !blocked.life {
            percents.values.energy_shield += percents.values.life;
            percents.values.life = 0.0;
        }
        Ok(percents)
    }

    /// `getDmgTypeLeechPercent`: `resource`'s leech percent of `kind`, and whether the type's
    /// leech is based on another's.
    fn type_percent(
        &self,
        ctx: &mut StageCtx<'_>,
        pass: &Pass,
        resource: Resource,
        kind: DamageType,
    ) -> Result<(f64, bool), CalcError> {
        let resource_names = self.names.of(resource);
        let names = &resource_names.types[kind];
        let cfg = pass.at.cfg();
        let flag = |ctx: &mut StageCtx<'_>, names: Option<&[_; 1]>| match names {
            Some(names) => pass.mods.flag(ctx, cfg, names),
            None => Ok(false),
        };
        if flag(ctx, Some(&names.excluded))? || flag(ctx, names.no_elemental.as_ref())? {
            return Ok((0.0, false));
        }
        let converted =
            flag(ctx, names.based_on_elemental.as_ref())? || flag(ctx, Some(&names.based_on_type))?;
        let own = pass.mods.sum(ctx, ModKind::Base, cfg, &names.leech)?;
        let enemy_names = &resource_names.enemy_leech;
        let enemy = pass.enemy.sum(ctx, ModKind::Base, cfg, enemy_names)?;
        Ok((own + enemy / 100.0, converted))
    }

    /// Each resource's instant share, duration and instances, its effective instance and its
    /// range, written.
    fn instances(
        &self,
        ctx: &mut StageCtx<'_>,
        pass: &Pass,
        amounts: &PerResource<Amounts>,
        hit_rate: f64,
    ) -> Result<(), CalcError> {
        let crit_chance = pass.or_zero(ctx, HandStat::CritChance)?;
        let hand_hit_rate = if pass.split_hit_rate {
            hit_rate / 2.0
        } else {
            hit_rate
        };
        let mut instant = PerResource::<f64>::default();
        for resource in Resource::ALL {
            let names = self.names.of(resource);
            let stats = stats::pass(resource);
            let cfg = pass.at.cfg();
            let share = leech::instant_proportion(pass.mods.sum(
                ctx,
                ModKind::Base,
                cfg,
                &names.instant,
            )?);
            let rate_mod = pass.mods.modifier(ctx, cfg, &names.rate)?;
            let duration = leech::duration(self.constants.base_duration, rate_mod);
            let held = amounts.get(resource);
            let average =
                leech::average_amount(crit_chance / 100.0, held.crit.average, held.hit.average);
            *instant.get_mut(resource) = share;
            pass.put(ctx, stats.instant, share)?;
            pass.put(ctx, stats.duration, duration)?;
            pass.put(ctx, stats.instances, duration * hand_hit_rate)?;
            pass.put(ctx, stats.amount_average, average)?;
        }
        let recovers = &self.names.mana_recovers_energy_shield;
        if pass.mods.flag(ctx, pass.at.cfg(), recovers)? {
            let share = lua::min(instant.energy_shield + instant.mana, 1.0);
            instant.energy_shield = share;
            let stat = stats::pass(Resource::EnergyShield).instant;
            pass.put(ctx, stat, share)?;
        }
        for resource in Resource::ALL {
            let held = amounts.get(resource);
            effective(
                ctx,
                pass,
                stats::pass(resource),
                *instant.get(resource),
                held,
                crit_chance,
            )?;
        }
        Ok(())
    }

    /// Life, energy shield and mana gained on each hit, and per second.
    fn gain_on_hit(
        &self,
        ctx: &mut StageCtx<'_>,
        pass: &Pass,
        hit_rate: f64,
    ) -> Result<(), CalcError> {
        for resource in [Resource::Life, Resource::EnergyShield, Resource::Mana] {
            let names = self.names.of(resource);
            let gained = if pass.no_gain_on_hit || !self.can_gain(ctx, pass, resource)? {
                0.0
            } else {
                let cfg = pass.at.cfg();
                let own = pass.mods.sum(ctx, ModKind::Base, cfg, &names.on_hit)?;
                own + pass
                    .enemy
                    .sum(ctx, ModKind::Base, cfg, &names.enemy_on_hit)?
            };
            let stats = stats::pass(resource);
            pass.put(ctx, stats.on_hit, gained)?;
            pass.put(ctx, stats.on_hit_rate, gained * hit_rate)?;
        }
        Ok(())
    }

    /// Life, energy shield and mana gained on each kill, whole.
    fn gain_on_kill(&self, ctx: &mut StageCtx<'_>, pass: &Pass) -> Result<(), CalcError> {
        for resource in [Resource::Life, Resource::EnergyShield, Resource::Mana] {
            let gained = if pass.totem || !self.can_gain(ctx, pass, resource)? {
                0.0
            } else {
                let names = &self.names.of(resource).on_kill;
                lua::floor(pass.mods.sum(ctx, ModKind::Base, pass.at.cfg(), names)?)
            };
            pass.put(ctx, stats::pass(resource).on_kill, gained)?;
        }
        Ok(())
    }

    /// Whether the skill can gain `resource` outside leech.
    fn can_gain(
        &self,
        ctx: &mut StageCtx<'_>,
        pass: &Pass,
        resource: Resource,
    ) -> Result<bool, CalcError> {
        let cfg = pass.at.cfg();
        let names = self.names.of(resource);
        Ok(!pass.mods.flag(ctx, cfg, &names.cannot_gain)?
            && (resource != Resource::Life
                || !pass.mods.flag(ctx, cfg, &self.names.life_only_from_leech)?))
    }

    /// The enemy's increased life, mana and energy shield regeneration.
    fn enemy_regen(&self, ctx: &mut StageCtx<'_>, pass: &Pass) -> Result<(), CalcError> {
        for resource in Resource::ALL {
            let names = &self.names.of(resource).regen;
            let increased = pass.enemy.sum(ctx, ModKind::Inc, pass.at.cfg(), names)?;
            pass.put(ctx, stats::pass(resource).enemy_regen, increased)?;
        }
        Ok(())
    }
}

/// Each resource's leech percent of one type.
#[derive(Clone, Copy, Debug, Default)]
struct Percents {
    values: PerResource<f64>,
    converted: bool,
}

/// `kind`'s hit in the inner pass `strike`, `nil` read as 0.
fn type_hit(
    ctx: &StageCtx<'_>,
    pass: &Pass,
    kind: DamageType,
    strike: Strike,
) -> Result<TypeHit, CalcError> {
    let stats = type_stats(kind);
    let range: RangeStats = match strike {
        Strike::Crit => stats.crit,
        Strike::NonCrit => stats.hit,
    };
    Ok(TypeHit {
        min: pass.or_zero(ctx, range.min)?,
        max: pass.or_zero(ctx, range.max)?,
        average: pass.or_zero(ctx, range.average)?,
    })
}

/// One resource's effective instance, its range and, for fully instant leech, no duration.
fn effective(
    ctx: &mut StageCtx<'_>,
    pass: &Pass,
    stats: &PassStats,
    instant: f64,
    amounts: &Amounts,
    crit_chance: f64,
) -> Result<(), CalcError> {
    if instant >= 1.0 {
        pass.put(ctx, stats.duration, 0.0)?;
        pass.put(ctx, stats.instances, 0.0)?;
    }
    let hand = HandLeech {
        hit: amounts.hit,
        crit: amounts.crit,
        crit_chance,
        duration: pass.or_zero(ctx, stats.duration)?,
        instances: pass.or_zero(ctx, stats.instances)?,
    };
    let effective = hand.effective();
    pass.put(ctx, stats.active_instances, effective.active_instances)?;
    pass.put(ctx, stats.crit_active_chance, effective.crit_active_chance)?;
    let base = if instant >= 1.0 {
        pass.or_zero(ctx, stats.amount_average)?
    } else {
        effective.amount
    };
    pass.put(ctx, stats.base_effective, base)?;
    let (min, max) = hand.base_range();
    pass.put(ctx, stats.base_min, min)?;
    pass.put(ctx, stats.base_max, max)
}
