//! Base and hit damage per pass, `offence.hit_damage` (M3-12; CalcOffence.lua lines 4270-4619):
//! the reservation DPS multiplier, the pass's gain table and each type's base damage with its
//! converted and gained parts.

// Behaviour reference: Modules/CalcOffence.lua calcs.offence § reservation DPS, gain table and
// base damage (lines 4269-4360) @ 868135ae

mod names;
mod stats;
#[cfg(test)]
mod tests;

use tc_core::calc::conversion::{GainDestination, GainSums, GainTable};
use tc_core::calc::damage::{DamageType, DamageTypeMap};
use tc_core::calc::hit_damage::DamageRange;
use tc_core::model::{ModKind, ModName, ModValue};

use self::names::{Names, TypeNames};
use self::stats::type_stats;
use super::mods::{Mods, lua_number};
use crate::weapon::PassSource;
use crate::{
    ActorRef, CalcError, CfgSel, HandStat, InvocationId, OffenceAt, OffenceCall, OutFamily,
    OutStat, Stage, StageCtx, StageId,
};

const ID: StageId = StageId::new("offence.hit_damage");

/// The hit damage stage of one calculation.
#[derive(Debug)]
pub struct HitDamage {
    names: Names,
}

impl HitDamage {
    /// The stage.
    #[must_use]
    pub fn new() -> Self {
        Self {
            names: Names::new(),
        }
    }
}

impl Default for HitDamage {
    fn default() -> Self {
        Self::new()
    }
}

impl Stage for HitDamage {
    fn id(&self) -> StageId {
        ID
    }

    fn writes(&self) -> &'static [OutFamily] {
        &[
            OutFamily::Offence,
            OutFamily::HandOffence,
            OutFamily::OffenceHitDamage,
        ]
    }

    fn run(&self, ctx: &mut StageCtx<'_>, invocation: &InvocationId) -> Result<(), CalcError> {
        let pass = Pass::of(ctx, invocation)?;
        self.reservation(ctx, &pass)?;
        let gains = self.gain_table(ctx, &pass)?;
        let bases = self.base_damage(ctx, &pass)?;
        self.summed(ctx, &pass, &bases, &gains)?;
        Ok(())
    }
}

/// The stores and pass one invocation reads.
struct Pass {
    at: OffenceAt,
    mods: Mods,
    enemy: Mods,
}

impl Pass {
    fn of(ctx: &StageCtx<'_>, invocation: &InvocationId) -> Result<Self, CalcError> {
        let at = OffenceAt::of(invocation)?;
        Ok(Self {
            mods: Mods::skill(ctx, &at.skill)?,
            enemy: Mods::actor(ctx, ActorRef::Enemy)?,
            at,
        })
    }

    fn skill_cfg(&self) -> CfgSel<'_> {
        CfgSel::Skill(&self.at.skill)
    }

    fn put(&self, ctx: &mut StageCtx<'_>, stat: HandStat, value: f64) -> Result<(), CalcError> {
        ctx.set_pass_stat(&self.at, stat, value)
    }
}

/// The Lua error PoB raises doing arithmetic on `stat` when it is not a number.
const fn not_a_number(stat: &'static str) -> CalcError {
    CalcError::NotANumber { stage: ID, stat }
}

/// A source or data value PoB adds as `value or 0`.
fn number_or_zero(value: Option<&ModValue>, stat: &'static str) -> Result<f64, CalcError> {
    value.map_or(Ok(0.0), |value| {
        lua_number(value).ok_or_else(|| not_a_number(stat))
    })
}

impl HitDamage {
    fn reservation(&self, ctx: &mut StageCtx<'_>, pass: &Pass) -> Result<(), CalcError> {
        let names = &self.names.life_reservation;
        let percent = pass.enemy.sum(ctx, ModKind::Base, CfgSel::Nil, names)?;
        let multiplier = 100.0 / (100.0 - percent);
        ctx.set_stat(pass.at.actor, OutStat::ReservationDpsMultiplier, multiplier)
    }

    fn gain_table(&self, ctx: &mut StageCtx<'_>, pass: &Pass) -> Result<GainTable, CalcError> {
        let cfg = pass.skill_cfg();
        let sums = GainSums::query(|names| pass.mods.sum(ctx, ModKind::Base, cfg, names))?;
        let destination = if pass.mods.flag(ctx, cfg, &self.names.gain_only_cold)? {
            GainDestination::OnlyCold
        } else {
            GainDestination::AsListed
        };
        Ok(GainTable::new(&sums, destination))
    }

    /// `activeEffect.grantedEffectLevel.baseMultiplier or skillData.baseMultiplier or 1`.
    fn base_multiplier(&self, ctx: &StageCtx<'_>, pass: &Pass) -> Result<f64, CalcError> {
        let calc = ctx.skill_calc(&pass.at.skill)?;
        if let Some(multiplier) = calc.base_multiplier() {
            return Ok(multiplier);
        }
        let key = self.names.base_multiplier;
        match calc.data.get(key) {
            None => Ok(1.0),
            Some(value) => lua_number(value).ok_or_else(|| not_a_number(key)),
        }
    }

    /// Each type's base damage from the source and added damage, written.
    fn base_damage(
        &self,
        ctx: &mut StageCtx<'_>,
        pass: &Pass,
    ) -> Result<DamageTypeMap<DamageRange>, CalcError> {
        let multiplier = self.base_multiplier(ctx, pass)?;
        let cfg = pass.at.cfg();
        let mut bases = DamageTypeMap::<DamageRange>::default();
        for kind in DamageType::ALL {
            let names = &self.names.types[kind];
            let source = Source::read(ctx.pass_source(&pass.at)?, names)?;
            let added = |ctx: &mut StageCtx<'_>, own: &[ModName], enemy: &[ModName]| {
                let own = pass.mods.sum(ctx, ModKind::Base, cfg, own)?;
                Ok::<_, CalcError>(own + pass.enemy.sum(ctx, ModKind::Base, cfg, enemy)?)
            };
            let added_min = added(ctx, &names.added_min, &names.enemy_added_min)?;
            let added_max = added(ctx, &names.added_max, &names.enemy_added_max)?;
            let added_mult = pass.mods.modifier(ctx, cfg, &names.added_mult)?;
            let base = DamageRange {
                min: (source.min + source.bonus_min + added_min * added_mult) * multiplier,
                max: (source.max + source.bonus_max + added_max * added_mult) * multiplier,
            };
            let stats = type_stats(kind);
            pass.put(ctx, stats.min_base, base.min)?;
            pass.put(ctx, stats.max_base, base.max)?;
            bases[kind] = base;
        }
        Ok(bases)
    }

    /// Each type's base after conversion and gain, written, with its stored combined average
    /// reset.
    fn summed(
        &self,
        ctx: &mut StageCtx<'_>,
        pass: &Pass,
        bases: &DamageTypeMap<DamageRange>,
        gains: &GainTable,
    ) -> Result<DamageTypeMap<DamageRange>, CalcError> {
        let call = ctx.offence_call(pass.at.actor)?;
        let matrix = *call
            .and_then(OffenceCall::conversion)
            .ok_or(CalcError::NoConversionTable)?;
        let mins = bases.map(|_, base| base.min);
        let maxes = bases.map(|_, base| base.max);
        let mut summed = DamageTypeMap::<DamageRange>::default();
        for kind in DamageType::ALL {
            let range = DamageRange {
                min: matrix.summed(&mins, gains, kind),
                max: matrix.summed(&maxes, gains, kind),
            };
            let stats = type_stats(kind);
            pass.put(ctx, stats.summed_min_base, range.min)?;
            pass.put(ctx, stats.summed_max_base, range.max)?;
            pass.put(ctx, stats.stored_combined, 0.0)?;
            summed[kind] = range;
        }
        Ok(summed)
    }
}

/// The source's damage of one type, `nil` read as 0.
struct Source {
    min: f64,
    max: f64,
    bonus_min: f64,
    bonus_max: f64,
}

impl Source {
    fn read(source: PassSource<'_>, names: &TypeNames) -> Result<Self, CalcError> {
        let value = |key: &str| source.get(key);
        Ok(Self {
            min: number_or_zero(value(&names.source_min).as_deref(), "source damage")?,
            max: number_or_zero(value(&names.source_max).as_deref(), "source damage")?,
            bonus_min: number_or_zero(value(&names.bonus_min).as_deref(), "source bonus damage")?,
            bonus_max: number_or_zero(value(&names.bonus_max).as_deref(), "source bonus damage")?,
        })
    }
}
