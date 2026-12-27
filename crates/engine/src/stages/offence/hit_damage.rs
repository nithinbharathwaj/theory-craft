//! Base and hit damage per pass, `offence.hit_damage` (M3-12; CalcOffence.lua lines 4270-4619):
//! the reservation DPS multiplier, the pass's gain table, each type's base damage with its
//! converted and gained parts, the crit and non-crit hits against the enemy, and the damage type
//! conditions they leave on the skill.

// Behaviour reference: Modules/CalcOffence.lua calcDamage (lines 182-231), calcs.offence
// § can deal (lines 2576-2581), § reservation DPS, gain table and hit damage (lines 4269-4619)
// @ 868135ae

mod enemy;
mod names;
pub(super) mod stats;
#[cfg(test)]
mod tests;

use tc_core::calc::conversion::{GainDestination, GainSums, GainTable};
use tc_core::calc::damage::{DamageType, DamageTypeMap};
use tc_core::calc::dps::HitAverages;
use tc_core::calc::hit_damage::{
    DamageEffects, DamageMods, DamageRange, HitTotals, IgnoreChanceMode, ReductionCaps,
    lucky_chance,
};
use tc_core::model::{ModKind, ModName, ModValue};
use tc_data::{GameData, Skill, StatSet};
use tc_moddb::QueryCfg;

use self::names::Names;
use self::stats::{RangeStats, type_stats};
use super::BuffMode;
use super::costs::granted_effect;
use super::mods::{Mods, actor_number, lua_number};
use crate::stages::setup::new_mod::NewMod;
use crate::stages::setup::tables::Tables;
use crate::weapon::PassSource;
use crate::{
    ActorRef, CalcError, CfgSel, HandStat, InvocationId, OffenceAt, OffenceCall, OutFamily,
    OutStat, Stage, StageCtx, StageId,
};

const ID: StageId = StageId::new("offence.hit_damage");

/// Whether Elemental Equilibrium reads the main skill's hit damage (config `EEIgnoreHitDamage`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Equilibrium {
    /// The hit's damage types set the enemy's `HitBy<Type>Damage` conditions.
    #[default]
    CountsHitDamage,
    /// The hit leaves them as they are.
    IgnoresHitDamage,
}

/// The config inputs hit damage reads.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct HitDamageConfig {
    /// `EEIgnoreHitDamage`.
    pub equilibrium: Equilibrium,
    /// `ChanceToIgnoreEnemyPhysicalDamageReductionMode`.
    pub ignore_chance_mode: IgnoreChanceMode,
    /// `enemy<Type>Resist`, by type; the physical entry is never read.
    pub enemy_resists: DamageTypeMap<Option<f64>>,
}

/// The game constants hit damage reads (`data.misc`).
#[derive(Clone, Copy, Debug)]
struct Constants {
    enemy_max_resist: f64,
    max_resist_cap: f64,
    resist_floor: f64,
    armour_ratio: f64,
    reduction_caps: ReductionCaps,
}

/// The hit damage stage of one calculation.
#[derive(Debug)]
pub struct HitDamage<'d> {
    data: &'d GameData,
    mode: BuffMode,
    config: HitDamageConfig,
    constants: Constants,
    config_source: QueryCfg,
    names: Names,
}

impl<'d> HitDamage<'d> {
    /// The stage in `mode` with the config's inputs, reading the game data's constants.
    ///
    /// # Errors
    ///
    /// [`CalcError::MissingData`] when the data lacks one of the constants.
    pub fn new(
        data: &'d GameData,
        mode: BuffMode,
        config: HitDamageConfig,
    ) -> Result<Self, CalcError> {
        let tables = Tables::new(data);
        let misc = |key| tables.constant("misc", key);
        let constants = Constants {
            enemy_max_resist: misc("EnemyMaxResist")?,
            max_resist_cap: misc("MaxResistCap")?,
            resist_floor: misc("ResistFloor")?,
            armour_ratio: misc("ArmourRatio")?,
            reduction_caps: ReductionCaps {
                negative: misc("NegArmourDmgBonusCap")?,
                max: misc("EnemyPhysicalDamageReductionCap")?,
            },
        };
        let mut config_source = QueryCfg::table();
        config_source.source = Some("Config".to_owned());
        Ok(Self {
            data,
            mode,
            config,
            constants,
            config_source,
            names: Names::new(),
        })
    }
}

impl Stage for HitDamage<'_> {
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
        let can_hit = self.can_hit(ctx, &pass)?;
        self.reservation(ctx, &pass)?;
        let gains = self.gain_table(ctx, &pass)?;
        let bases = self.base_damage(ctx, &pass)?;
        let summed = self.summed(ctx, &pass, &bases, &gains)?;
        let averages = self.hits(ctx, &pass, &summed, &can_hit)?;
        self.equilibrium(ctx, &pass, &averages)?;
        self.damage_conditions(ctx, &pass, &averages)
    }
}

/// The stores, flags and pass one invocation reads.
struct Pass {
    at: OffenceAt,
    mods: Mods,
    enemy: Mods,
    actor: Mods,
    player: Mods,
    hit: bool,
    projectile: bool,
    attack: bool,
    trap_or_mine: bool,
}

impl Pass {
    fn of(ctx: &StageCtx<'_>, invocation: &InvocationId) -> Result<Self, CalcError> {
        let at = OffenceAt::of(invocation)?;
        let flags = &ctx.skill_calc(&at.skill)?.flags;
        let (hit, projectile, attack) = (
            flags.contains("hit"),
            flags.contains("projectile"),
            flags.contains("attack"),
        );
        let trap_or_mine = flags.contains("trap") || flags.contains("mine");
        Ok(Self {
            mods: Mods::skill(ctx, &at.skill)?,
            enemy: Mods::actor(ctx, ActorRef::Enemy)?,
            actor: Mods::actor(ctx, at.actor)?,
            player: Mods::actor(ctx, ActorRef::Player)?,
            at,
            hit,
            projectile,
            attack,
            trap_or_mine,
        })
    }

    fn skill_cfg(&self) -> CfgSel<'_> {
        CfgSel::Skill(&self.at.skill)
    }

    fn put(&self, ctx: &mut StageCtx<'_>, stat: HandStat, value: f64) -> Result<(), CalcError> {
        ctx.set_pass_stat(&self.at, stat, value)
    }

    fn put_range(
        &self,
        ctx: &mut StageCtx<'_>,
        stats: RangeStats,
        range: DamageRange,
        average: f64,
    ) -> Result<(), CalcError> {
        self.put(ctx, stats.min, range.min)?;
        self.put(ctx, stats.max, range.max)?;
        self.put(ctx, stats.average, average)
    }

    /// A number of the pass output PoB does arithmetic on.
    fn stat(&self, ctx: &StageCtx<'_>, stat: HandStat) -> Result<f64, CalcError> {
        ctx.pass_stat(&self.at, stat)?
            .ok_or_else(|| not_a_number(stat.pob_name()))
    }

    /// A number of the actor's own output PoB does arithmetic on.
    fn actor_stat(&self, ctx: &StageCtx<'_>, name: &'static str) -> Result<f64, CalcError> {
        actor_number(ctx, self.at.actor, name)?.ok_or_else(|| not_a_number(name))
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

/// Which inner pass of hit damage: crits first, then non-crits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Strike {
    Crit,
    NonCrit,
}

impl HitDamage<'_> {
    /// PoB's `canDeal` with the pass's hit flag: whether each type can hit at all.
    fn can_hit(
        &self,
        ctx: &mut StageCtx<'_>,
        pass: &Pass,
    ) -> Result<DamageTypeMap<bool>, CalcError> {
        let mut can_hit = DamageTypeMap::default();
        for kind in DamageType::ALL {
            let deal_no = &self.names.types[kind].deal_no;
            can_hit[kind] = pass.hit && !pass.mods.flag(ctx, pass.skill_cfg(), deal_no)?;
        }
        Ok(can_hit)
    }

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

    /// `activeEffect.grantedEffectLevel.baseMultiplier or skillData.baseMultiplier or 1`, the
    /// granted level overlaid by the active stat set's level.
    fn base_multiplier(&self, ctx: &mut StageCtx<'_>, pass: &Pass) -> Result<f64, CalcError> {
        let record = granted_effect(self.data, ctx, &pass.at)?;
        let calc = ctx.skill_calc(&pass.at.skill)?;
        if let Some(record) = record
            && let Some(multiplier) = granted_base_multiplier(&record, calc.level, calc.stat_set)?
        {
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

    /// The crit, then the non-crit hits of every type, written with their totals; each type's
    /// non-crit average.
    fn hits(
        &self,
        ctx: &mut StageCtx<'_>,
        pass: &Pass,
        summed: &DamageTypeMap<DamageRange>,
        can_hit: &DamageTypeMap<bool>,
    ) -> Result<DamageTypeMap<f64>, CalcError> {
        let mut averages = DamageTypeMap::default();
        let mut hit_averages = HitAverages::default();
        for strike in [Strike::Crit, Strike::NonCrit] {
            let var = self.names.critical_strike;
            let crit = strike == Strike::Crit;
            ctx.set_cfg_condition(&pass.at.skill, pass.at.hand, var, crit)?;
            let mut totals = HitTotals::default();
            for kind in DamageType::ALL {
                let (range, average) = if can_hit[kind] {
                    self.hit(ctx, pass, strike, kind, summed[kind])?
                } else {
                    (DamageRange::ZERO, 0.0)
                };
                let stats = type_stats(kind);
                let written = if crit { stats.crit } else { stats.hit };
                pass.put_range(ctx, written, range, average)?;
                totals.add(range, average);
                averages[kind] = average;
            }
            if crit {
                hit_averages.crit = totals.average;
            } else {
                hit_averages.hit = totals.average;
                pass.put(ctx, HandStat::TotalMin, totals.min)?;
                pass.put(ctx, HandStat::TotalMax, totals.max)?;
            }
        }
        ctx.set_hit_averages(pass.at.actor, hit_averages)?;
        Ok(averages)
    }

    /// One type's hit in one inner pass, and its average, after the enemy's mitigation.
    fn hit(
        &self,
        ctx: &mut StageCtx<'_>,
        pass: &Pass,
        strike: Strike,
        kind: DamageType,
        summed: DamageRange,
    ) -> Result<(DamageRange, f64), CalcError> {
        let rolled = if summed.is_zero() {
            DamageRange::ZERO
        } else {
            summed.rolled(&self.damage_mods(ctx, pass, kind)?)
        };
        let all_mult = self.all_mult(ctx, pass)?;
        pass.put(ctx, HandStat::AllMult, all_mult)?;
        let mult = match strike {
            Strike::Crit => all_mult * pass.stat(ctx, HandStat::CritMultiplier)?,
            Strike::NonCrit => all_mult,
        };
        let mut range = rolled.scaled(mult);
        let mut average = range.average(self.lucky(ctx, pass, strike, kind)?);
        self.store(ctx, pass, strike, kind, range, average)?;
        if !range.is_zero() && self.mode.is_effective() {
            let eff_mult = self.enemy_multiplier(ctx, pass, kind, average)?;
            range = range.scaled(eff_mult);
            average *= eff_mult;
            pass.put(ctx, type_stats(kind).eff_mult, eff_mult)?;
        }
        Ok((range, average))
    }

    fn damage_mods(
        &self,
        ctx: &mut StageCtx<'_>,
        pass: &Pass,
        kind: DamageType,
    ) -> Result<DamageMods, CalcError> {
        let names = &self.names.types[kind];
        let cfg = pass.at.cfg();
        Ok(DamageMods {
            increased: pass.mods.sum(ctx, ModKind::Inc, cfg, &names.damage)?,
            more: pass.mods.more(ctx, cfg, &names.damage)?,
            more_min: pass.mods.more(ctx, cfg, &names.more_min)?,
            more_max: pass.mods.more(ctx, cfg, &names.more_max)?,
        })
    }

    fn all_mult(&self, ctx: &mut StageCtx<'_>, pass: &Pass) -> Result<f64, CalcError> {
        let max_hit = pass
            .mods
            .flag(ctx, CfgSel::Nil, &self.names.warcry_max_hit)?;
        let warcry = if max_hit {
            "MaxOffensiveWarcryEffect"
        } else {
            "OffensiveWarcryEffect"
        };
        let effects = DamageEffects {
            scaled: pass.stat(ctx, HandStat::ScaledDamageEffect)?,
            fist_of_war: pass.stat(ctx, HandStat::FistOfWarDamageEffect)?,
            ancestral_call: pass.stat(ctx, HandStat::AncestralCallDamageEffect)?,
            ancestral_empowerment: pass.stat(ctx, HandStat::AncestralEmpowermentDamageEffect)?,
            ancestral_empowerment_combined: pass
                .stat(ctx, HandStat::AncestralEmpowermentCombinedDamageEffect)?,
            warcry: pass.actor_stat(ctx, warcry)?,
        };
        Ok(effects.product())
    }

    fn lucky(
        &self,
        ctx: &mut StageCtx<'_>,
        pass: &Pass,
        strike: Strike,
        kind: DamageType,
    ) -> Result<f64, CalcError> {
        let cfg = pass.skill_cfg();
        let names = &self.names;
        let flag = |ctx: &mut StageCtx<'_>, name: &[ModName]| pass.mods.flag(ctx, cfg, name);
        let always = flag(ctx, &names.lucky_hits)?
            || (strike == Strike::NonCrit
                && kind == DamageType::Lightning
                && flag(ctx, &names.lightning_no_crit_lucky)?)
            || (strike == Strike::Crit && flag(ctx, &names.crit_lucky)?)
            || (kind.is_elemental() && flag(ctx, &names.elemental_lucky)?);
        let chance = if always {
            0.0
        } else {
            let names = &names.types[kind].lucky_chance;
            pass.mods.sum(ctx, ModKind::Base, cfg, names)?
        };
        Ok(lucky_chance(always, chance))
    }

    /// Stores the hit before mitigation for the ailments, and adds it to the combined average.
    fn store(
        &self,
        ctx: &mut StageCtx<'_>,
        pass: &Pass,
        strike: Strike,
        kind: DamageType,
        range: DamageRange,
        average: f64,
    ) -> Result<(), CalcError> {
        let stats = type_stats(kind);
        let chance = pass.stat(ctx, HandStat::CritChance)? / 100.0;
        let (stored, weight) = match strike {
            Strike::Crit => (stats.stored_crit, chance),
            Strike::NonCrit => (stats.stored_hit, 1.0 - chance),
        };
        let combined = pass.stat(ctx, stats.stored_combined)? + average * weight;
        pass.put(ctx, stats.stored_combined, combined)?;
        pass.put_range(ctx, stored, range, average)
    }

    /// Sets the enemy's `HitBy<Type>Damage` conditions from the elemental averages, with
    /// Elemental Equilibrium.
    fn equilibrium(
        &self,
        ctx: &mut StageCtx<'_>,
        pass: &Pass,
        averages: &DamageTypeMap<f64>,
    ) -> Result<(), CalcError> {
        if !pass
            .mods
            .flag(ctx, pass.skill_cfg(), &self.names.equilibrium)?
            || self.config.equilibrium == Equilibrium::IgnoresHitDamage
        {
            return Ok(());
        }
        let elemental = averages[DamageType::Fire]
            + averages[DamageType::Cold]
            + averages[DamageType::Lightning];
        if elemental > 0.0 {
            for kind in [DamageType::Fire, DamageType::Cold, DamageType::Lightning] {
                let var = self.names.types[kind].hit_by;
                ctx.set_condition(ActorRef::Enemy, var, averages[kind] > 0.0)?;
            }
        }
        Ok(())
    }

    /// Flags each type that deals damage and the highest type on the skill.
    fn damage_conditions(
        &self,
        ctx: &mut StageCtx<'_>,
        pass: &Pass,
        averages: &DamageTypeMap<f64>,
    ) -> Result<(), CalcError> {
        let mut highest = DamageType::Physical;
        for (kind, &average) in averages.iter() {
            if average > 0.0 {
                let condition = &self.names.types[kind].has_damage;
                ctx.add_skill_mod(&pass.at.skill, config_flag(condition))?;
                if average > averages[highest] {
                    highest = kind;
                }
            }
        }
        let names = &self.names.highest_override;
        if !pass.mods.flag(ctx, CfgSel::Nil, names)? {
            let condition = &self.names.types[highest].highest;
            ctx.add_skill_mod(&pass.at.skill, config_flag(condition))?;
        }
        Ok(())
    }
}

/// `NewMod(name, "FLAG", true, "Config")`.
fn config_flag(name: &str) -> tc_core::model::Modifier {
    NewMod::new(name, ModKind::Flag, true)
        .source("Config")
        .build()
}

/// The `baseMultiplier` of `skill`'s `grantedEffectLevel`: its level `level` overlaid by the
/// active stat set `stat_set`'s level (indexed from 1). With no level known, the one every level
/// shares; with no stat set known, the one every stat set gives.
fn granted_base_multiplier(
    skill: &Skill,
    level: Option<u32>,
    stat_set: Option<u32>,
) -> Result<Option<f64>, CalcError> {
    let sets: Vec<Option<&StatSet>> = match stat_set {
        Some(index) => vec![stat_set_at(skill, index)],
        None if skill.stat_sets.is_empty() => vec![None],
        None => skill.stat_sets.iter().map(Some).collect(),
    };
    let mut each = sets.into_iter().map(|set| match level {
        Some(level) => overlaid(skill, set, level).ok_or(CalcError::NoSkillLevel),
        None => {
            let mut each = skill
                .levels
                .iter()
                .map(|(level, _)| overlaid(skill, set, level));
            let first = each.next().flatten().ok_or(CalcError::NoSkillLevel)?;
            agreed(
                first,
                each.map(|value| value.ok_or(CalcError::NoSkillLevel)),
            )
            .ok_or(CalcError::NoSkillLevel)?
        }
    });
    let first = each.next().ok_or(CalcError::NoStatSet)??;
    agreed(first, each).ok_or(CalcError::NoStatSet)?
}

/// `first`, when every value of `rest` is the same; `None` when one differs.
fn agreed(
    first: Option<f64>,
    rest: impl Iterator<Item = Result<Option<f64>, CalcError>>,
) -> Option<Result<Option<f64>, CalcError>> {
    let same = |held: &Option<f64>| match (held, first) {
        (Some(held), Some(first)) => held.total_cmp(&first).is_eq(),
        (held, first) => held.is_none() && first.is_none(),
    };
    for value in rest {
        match value {
            Ok(value) if same(&value) => {}
            Ok(_) => return None,
            Err(err) => return Some(Err(err)),
        }
    }
    Some(Ok(first))
}

/// `grantedEffect.statSets[index]`, PoB's `activeStatSet`, if the skill has it.
fn stat_set_at(skill: &Skill, index: u32) -> Option<&StatSet> {
    let at = usize::try_from(index.checked_sub(1)?).ok()?;
    skill.stat_sets.get(at)
}

/// The `baseMultiplier` of the skill's level `level` with the stat set's level copied over it;
/// `None` when the skill has no record at `level`.
fn overlaid(skill: &Skill, set: Option<&StatSet>, level: u32) -> Option<Option<f64>> {
    let record = skill.levels.get(level)?;
    let over = set.and_then(|set| set.levels.get(level)?.base_multiplier);
    Some(over.or(record.base_multiplier))
}

/// The source's damage of one type, `nil` read as 0.
struct Source {
    min: f64,
    max: f64,
    bonus_min: f64,
    bonus_max: f64,
}

impl Source {
    fn read(source: PassSource<'_>, names: &names::TypeNames) -> Result<Self, CalcError> {
        let value = |key: &str| source.get(key);
        Ok(Self {
            min: number_or_zero(value(&names.source_min).as_deref(), "source damage")?,
            max: number_or_zero(value(&names.source_max).as_deref(), "source damage")?,
            bonus_min: number_or_zero(value(&names.bonus_min).as_deref(), "source bonus damage")?,
            bonus_max: number_or_zero(value(&names.bonus_max).as_deref(), "source bonus damage")?,
        })
    }
}
