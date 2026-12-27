//! Both hands' leech combined, the enemy's leech resistance and the per-hit and per-second
//! totals, `offence.combine_leech`.

// Behaviour reference: Modules/CalcOffence.lua calcs.offence § leech combined (lines 5133-5291);
// Modules/CalcDefence.lua calcs.defence § recovery modifiers (lines 1669-1675) @ 868135ae

use tc_core::calc::hands::{Combine, Wielding};
use tc_core::calc::leech::{
    self, CombinedLeech, HandLeech, HandSide, LeechRange, Recovery, RecoveryInputs, Resource, Wield,
};
use tc_core::calc::pob_math::lua;
use tc_core::stats::{HandStat, OutStat};
use tc_data::GameData;

use super::names::Names;
use super::stats::{self, CombinedStats, PassStats};
use super::{Constants, PerResource};
use crate::calc_env::whole_u32;
use crate::stages::offence::mods::Mods;
use crate::stages::offence::speed::{SkillInputs, combine_stats};
use crate::stages::setup::tables::Tables;
use crate::{
    ActorRef, CalcError, CfgSel, Hand, InvocationId, OffenceAt, OutFamily, Stage, StageCtx, StageId,
};

#[cfg(test)]
mod tests;

const ID: StageId = StageId::new("offence.combine_leech");

/// The table of the enemy's leech resistance by level.
const RESISTANCE_TABLE: &str = "monsterLeechResistanceTable";

/// The combined leech stage of one calculation.
#[derive(Debug)]
pub struct CombineLeech {
    constants: Constants,
    resistance: Option<f64>,
    names: Names,
}

impl CombineLeech {
    /// The stage reading the game data's leech constants and the leech resistance of an enemy
    /// of `enemy_level`.
    ///
    /// # Errors
    ///
    /// [`CalcError::MissingData`] when the data lacks `LeechDmgCap` or `LeechBaseDuration`.
    pub fn new(data: &GameData, enemy_level: f64) -> Result<Self, CalcError> {
        let tables = Tables::new(data);
        let entry =
            whole_u32(enemy_level).and_then(|level| tables.entry(RESISTANCE_TABLE, level).ok());
        Ok(Self {
            constants: Constants::new(data)?,
            resistance: entry.map(leech::resistance_multiplier),
            names: Names::new(),
        })
    }
}

impl Stage for CombineLeech {
    fn id(&self) -> StageId {
        ID
    }

    fn writes(&self) -> &'static [OutFamily] {
        &[OutFamily::Offence, OutFamily::OffenceLeech]
    }

    fn run(&self, ctx: &mut StageCtx<'_>, invocation: &InvocationId) -> Result<(), CalcError> {
        let at = OffenceAt::of(invocation)?;
        let skill = Skill::read(ctx, &at)?;
        let hit_rate = hit_rate(ctx, at.actor)?;
        let resistance = self.resistance.ok_or(CalcError::MissingData {
            table: RESISTANCE_TABLE,
            key: "[index]",
        })?;
        let mods = Mods::skill(ctx, &at.skill)?;
        let mut totals = PerResource::<Recovery>::default();
        for resource in Resource::ALL {
            let names = self.names.of(resource);
            let amount_mod = mods.modifier(ctx, CfgSel::Skill(&at.skill), &names.amount)?;
            let recovery_rate = self.recovery_rate(ctx, at.actor, resource)?;
            let combined = self.combine(ctx, &at, &skill, resource)?;
            let out = stats::combined(resource);
            let stat = |ctx: &StageCtx<'_>, stat| actor_or_zero(ctx, at.actor, stat);
            ctx.set_stat(at.actor, out.instances, combined.active_instances)?;
            *totals.get_mut(resource) = Recovery::new(&RecoveryInputs {
                amount_average: stat(ctx, out.amount_average)?,
                effective: combined.amount,
                active_instances: combined.active_instances,
                duration: stat(ctx, out.duration)?,
                instant: stat(ctx, out.instant)?,
                amount_mod: lua::max(amount_mod, 0.0),
                resistance,
                recovery_rate,
                hit_rate,
            });
        }
        if mods.flag(ctx, CfgSel::Nil, &self.names.unaffected_by_non_instant)? {
            let life = &mut totals.life;
            life.rate_over_time = 0.0;
            life.amount_total = life.amount_instant;
            life.rate_total = life.rate_instant;
            life.amount_per_hit = life.amount_instant;
            ctx.set_stat(at.actor, stats::combined(Resource::Life).instances, 0.0)?;
        }
        if mods.flag(ctx, CfgSel::Nil, &self.names.immortal_ambition)? {
            let life = totals.life;
            let shield = &mut totals.energy_shield;
            shield.rate_total += life.rate_total;
            shield.amount_total += life.amount_total;
            shield.amount_per_hit += life.amount_per_hit;
            totals.life.rate_total = 0.0;
            totals.life.amount_total = 0.0;
            totals.life.amount_per_hit = 0.0;
        }
        for resource in Resource::ALL {
            write(ctx, &at, skill, resource, totals.get(resource))?;
        }
        Ok(())
    }
}

/// What the combination reads of the skill.
#[derive(Clone, Copy, Debug)]
struct Skill {
    attack: bool,
    wielding: Wielding,
    double_hits: bool,
    show_average: bool,
}

impl Skill {
    fn read(ctx: &StageCtx<'_>, at: &OffenceAt) -> Result<Self, CalcError> {
        let calc = ctx.skill_calc(&at.skill)?;
        let data = &calc.data;
        Ok(Self {
            attack: calc.flags.contains("attack"),
            double_hits: data.truthy("doubleHitsWhenDualWielding"),
            show_average: data.truthy("showAverage"),
            wielding: SkillInputs::read(ctx, &at.skill)?.wielding(),
        })
    }
}

impl Skill {
    /// How the attack's hands leech together, combined hits capped at `cap`.
    const fn wield(&self, cap: f64) -> Wield {
        match self.wielding {
            Wielding::Single => Wield::Single,
            Wielding::DualCombined => Wield::Combined { cap },
            Wielding::Dual if self.double_hits => Wield::Double,
            Wielding::Dual => Wield::Alternating,
        }
    }
}

impl CombineLeech {
    /// One resource's effective over-time amount and active instances: both hands combined for
    /// an attack, written, else the pass's own.
    fn combine(
        &self,
        ctx: &mut StageCtx<'_>,
        at: &OffenceAt,
        skill: &Skill,
        resource: Resource,
    ) -> Result<CombinedLeech, CalcError> {
        let pass = stats::pass(resource);
        let out = stats::combined(resource);
        if !skill.attack {
            let actor = |stat| actor_or_zero(ctx, at.actor, stat);
            let hand = HandLeech {
                hit: range(actor(out.hit_min)?, actor(out.hit_max)?),
                crit: range(actor(out.crit_min)?, actor(out.crit_max)?),
                crit_chance: actor(OutStat::CritChance)?,
                duration: actor(out.duration)?,
                instances: actor(out.instances)?,
            };
            let effective = hand.effective();
            return Ok(CombinedLeech {
                amount: effective.amount,
                active_instances: effective.active_instances,
                amount_average: None,
            });
        }
        let hand_stats = [
            (pass.instant, out.instant, Combine::Average),
            (pass.amount_average, out.amount_average, Combine::Dps),
            (pass.duration, out.duration, Combine::Or),
        ];
        combine_stats(ctx, at.actor, skill.wielding, &hand_stats)?;
        let main = side(ctx, at.actor, Hand::MainHand, pass)?;
        let off = side(ctx, at.actor, Hand::OffHand, pass)?;
        if skill.wielding != Wielding::Single {
            let instant = actor_or_zero(ctx, at.actor, out.instant)?;
            let duration = actor_or_zero(ctx, at.actor, out.duration)?;
            if instant < 1.0 && duration <= 0.0 {
                let longest = lua::max(main.leech.duration, off.leech.duration);
                ctx.set_stat(at.actor, out.duration, longest)?;
            }
        }
        let combined = skill.wield(self.constants.cap).combine(&main, &off);
        if let Some(average) = combined.amount_average {
            ctx.set_stat(at.actor, out.amount_average, average)?;
        }
        Ok(combined)
    }

    /// `<Res>RecoveryRateMod` as `calcs.defence` computes it from the actor's ModDB: life's is 1
    /// when life recovers only from leech.
    fn recovery_rate(
        &self,
        ctx: &mut StageCtx<'_>,
        actor: ActorRef,
        resource: Resource,
    ) -> Result<f64, CalcError> {
        let mods = Mods::actor(ctx, actor)?;
        if resource == Resource::Life
            && mods.flag(ctx, CfgSel::Nil, &self.names.life_only_from_leech)?
        {
            return Ok(1.0);
        }
        let names = &self.names.of(resource).recovery_rate;
        mods.modifier(ctx, CfgSel::Nil, names)
    }
}

/// Writes one resource's totals and its skill flag, and the gain per hit or per second.
fn write(
    ctx: &mut StageCtx<'_>,
    at: &OffenceAt,
    skill: Skill,
    resource: Resource,
    totals: &Recovery,
) -> Result<(), CalcError> {
    let out: &CombinedStats = stats::combined(resource);
    for (stat, value) in [
        (out.amount_instant, totals.amount_instant),
        (out.rate_instant, totals.rate_instant),
        (out.rate_over_time, totals.rate_over_time),
        (out.amount_total, totals.amount_total),
        (out.rate_total, totals.rate_total),
        (out.amount_per_hit, totals.amount_per_hit),
    ] {
        ctx.set_stat(at.actor, stat, value)?;
    }
    let leeches = totals.rate_total > 0.0 || totals.amount_per_hit > 0.0;
    ctx.set_skill_flag(&at.skill, skill_flag(resource), leeches)?;
    if skill.show_average {
        let on_hit = required(ctx, at.actor, out.on_hit)?;
        ctx.set_stat(at.actor, out.gain_per_hit, totals.amount_per_hit + on_hit)
    } else {
        let on_hit_rate = required(ctx, at.actor, out.on_hit_rate)?;
        ctx.set_stat(at.actor, out.gain_rate, totals.rate_total + on_hit_rate)
    }
}

/// The skill flag that marks a skill leeching `resource`.
const fn skill_flag(resource: Resource) -> &'static str {
    match resource {
        Resource::Life => "leechLife",
        Resource::Mana => "leechMana",
        Resource::EnergyShield => "leechES",
    }
}

/// The combined hits per second: hit chance, the skill's hit rate and the DPS multiplier,
/// 1 when unset.
fn hit_rate(ctx: &StageCtx<'_>, actor: ActorRef) -> Result<f64, CalcError> {
    let hit_chance = required(ctx, actor, OutStat::HitChance)?;
    let stats = ctx.state().stats(actor)?;
    let speed = stats.get(OutStat::HitSpeed).or(stats.get(OutStat::Speed));
    let speed = speed.ok_or_else(|| not_a_number("Speed"))?;
    let dps_multiplier = stats.get(OutStat::DpsMultiplier).unwrap_or(1.0);
    Ok(hit_chance / 100.0 * speed * dps_multiplier)
}

/// One hand's leech and whole-hit values from its table, `nil` read as 0.
fn side(
    ctx: &StageCtx<'_>,
    actor: ActorRef,
    hand: Hand,
    pass: &PassStats,
) -> Result<HandSide, CalcError> {
    let stats = ctx.state().stats(actor)?;
    let value = |stat: HandStat| stats.hand(hand, stat).unwrap_or(0.0);
    Ok(HandSide {
        leech: HandLeech {
            hit: range(value(pass.hit.min), value(pass.hit.max)),
            crit: range(value(pass.crit.min), value(pass.crit.max)),
            crit_chance: value(HandStat::CritChance),
            duration: value(pass.duration),
            instances: value(pass.instances),
        },
        average_hit: value(HandStat::AverageHit),
        amount_average: value(pass.amount_average),
    })
}

const fn range(min: f64, max: f64) -> LeechRange {
    LeechRange {
        average: 0.0,
        min,
        max,
    }
}

/// A number of the actor's output, `nil` read as 0.
fn actor_or_zero(ctx: &StageCtx<'_>, actor: ActorRef, stat: OutStat) -> Result<f64, CalcError> {
    Ok(ctx.state().stats(actor)?.get(stat).unwrap_or(0.0))
}

/// A number of the actor's output PoB does arithmetic on.
fn required(ctx: &StageCtx<'_>, actor: ActorRef, stat: OutStat) -> Result<f64, CalcError> {
    ctx.state()
        .stats(actor)?
        .get(stat)
        .ok_or_else(|| not_a_number(stat.pob_name()))
}

/// The Lua error PoB raises doing arithmetic on `stat` when it is not a number.
const fn not_a_number(stat: &'static str) -> CalcError {
    CalcError::NotANumber { stage: ID, stat }
}
