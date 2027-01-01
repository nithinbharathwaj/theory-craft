//! The crit, damage, DPS and crossbow stats of both hands combined, the burst damage, and a
//! minion skill's summon speed, `offence.combine_dps`.

// Behaviour reference: Modules/CalcOffence.lua calcs.offence § combine crit stats, average
// damage and DPS, crossbows (lines 4963-5014), summon speed (lines 5129-5131) @ 868135ae; burst
// damage after the combine (lines 5185-5193) @ 60e8e7c4b

use tc_core::calc::dps::burst_damage;
use tc_core::calc::hands::Combine;
use tc_core::model::{ModName, ModValue};
use tc_data::GameData;

use crate::stages::offence::mods::{Mods, actor_number};
use crate::stages::offence::speed::{SkillInputs, combine_stats, has_type, names, skill_type};
use crate::stages::setup::tables::Tables;
use crate::{
    CalcError, CfgSel, HandStat, InvocationId, OffenceAt, OutFamily, OutStat, Stage, StageCtx,
    StageId,
};

const ID: StageId = StageId::new("offence.combine_dps");

const COMBINED: [(HandStat, OutStat, Combine); 26] = [
    (
        HandStat::PreEffectiveCritChance,
        OutStat::PreEffectiveCritChance,
        Combine::Average,
    ),
    (HandStat::CritChance, OutStat::CritChance, Combine::Crit),
    (
        HandStat::PreEffectiveCritMultiplier,
        OutStat::PreEffectiveCritMultiplier,
        Combine::Average,
    ),
    (
        HandStat::CritMultiplier,
        OutStat::CritMultiplier,
        Combine::Average,
    ),
    (
        HandStat::CritBifurcates,
        OutStat::CritBifurcates,
        Combine::Average,
    ),
    (
        HandStat::AverageDamage,
        OutStat::AverageDamage,
        Combine::Dps,
    ),
    (
        HandStat::PvpAverageDamage,
        OutStat::PvpAverageDamage,
        Combine::Dps,
    ),
    (
        HandStat::DpsMultiplier,
        OutStat::DpsMultiplier,
        Combine::Dps,
    ),
    (
        HandStat::AftershockChance,
        OutStat::AftershockChance,
        Combine::Average,
    ),
    (
        HandStat::AftershockEffect,
        OutStat::AftershockEffect,
        Combine::Average,
    ),
    (HandStat::TotalDPS, OutStat::TotalDPS, Combine::Dps),
    (HandStat::PvpTotalDPS, OutStat::PvpTotalDPS, Combine::Dps),
    (HandStat::LifeOnHit, OutStat::LifeOnHit, Combine::Dps),
    (
        HandStat::LifeOnHitRate,
        OutStat::LifeOnHitRate,
        Combine::Dps,
    ),
    (HandStat::LifeOnKill, OutStat::LifeOnKill, Combine::Dps),
    (
        HandStat::EnergyShieldOnHit,
        OutStat::EnergyShieldOnHit,
        Combine::Dps,
    ),
    (
        HandStat::EnergyShieldOnHitRate,
        OutStat::EnergyShieldOnHitRate,
        Combine::Dps,
    ),
    (
        HandStat::EnergyShieldOnKill,
        OutStat::EnergyShieldOnKill,
        Combine::Dps,
    ),
    (HandStat::ManaOnHit, OutStat::ManaOnHit, Combine::Dps),
    (
        HandStat::ManaOnHitRate,
        OutStat::ManaOnHitRate,
        Combine::Dps,
    ),
    (HandStat::ManaOnKill, OutStat::ManaOnKill, Combine::Dps),
    (
        HandStat::PhysicalStoredCombinedAvg,
        OutStat::PhysicalStoredCombinedAvg,
        Combine::Dps,
    ),
    (
        HandStat::LightningStoredCombinedAvg,
        OutStat::LightningStoredCombinedAvg,
        Combine::Dps,
    ),
    (
        HandStat::ColdStoredCombinedAvg,
        OutStat::ColdStoredCombinedAvg,
        Combine::Dps,
    ),
    (
        HandStat::FireStoredCombinedAvg,
        OutStat::FireStoredCombinedAvg,
        Combine::Dps,
    ),
    (
        HandStat::ChaosStoredCombinedAvg,
        OutStat::ChaosStoredCombinedAvg,
        Combine::Dps,
    ),
];

const CROSSBOW: [(HandStat, OutStat, Combine); 9] = [
    (HandStat::FiringRate, OutStat::FiringRate, Combine::Average),
    (HandStat::ReloadTime, OutStat::ReloadTime, Combine::Average),
    (
        HandStat::EffectiveReloadTime,
        OutStat::EffectiveReloadTime,
        Combine::Average,
    ),
    (HandStat::ReloadRate, OutStat::ReloadRate, Combine::Average),
    (HandStat::BoltCount, OutStat::BoltCount, Combine::Average),
    (
        HandStat::EffectiveBoltCount,
        OutStat::EffectiveBoltCount,
        Combine::Average,
    ),
    (
        HandStat::TotalFiringTime,
        OutStat::TotalFiringTime,
        Combine::Average,
    ),
    (
        HandStat::ChanceToNotConsumeAmmo,
        OutStat::ChanceToNotConsumeAmmo,
        Combine::Average,
    ),
    (
        HandStat::ChanceToReloadInstantly,
        OutStat::ChanceToReloadInstantly,
        Combine::Average,
    ),
];

#[derive(Debug)]
struct Names {
    has_seals: [ModName; 1],
    damage_seal: [ModName; 1],
    no_repeat_bonuses: [ModName; 1],
    seal_repeat_penalty: [ModName; 1],
}

/// The skill-level DPS section after loop B, `offence.combine_dps`.
#[derive(Debug)]
pub struct CombineDps<'d> {
    tables: Tables<'d>,
    names: Names,
}

impl<'d> CombineDps<'d> {
    /// The stage reading the skill types of `data`.
    #[must_use]
    pub fn new(data: &'d GameData) -> Self {
        Self {
            tables: Tables::new(data),
            names: Names {
                has_seals: names(["HasSeals"]),
                damage_seal: names(["DamageSeal"]),
                no_repeat_bonuses: names(["NoRepeatBonuses"]),
                seal_repeat_penalty: names(["SealRepeatPenalty"]),
            },
        }
    }
}

impl Stage for CombineDps<'_> {
    fn id(&self) -> StageId {
        ID
    }

    fn writes(&self) -> &'static [OutFamily] {
        &[OutFamily::Offence, OutFamily::OffenceDps]
    }

    fn run(&self, ctx: &mut StageCtx<'_>, invocation: &InvocationId) -> Result<(), CalcError> {
        let at = OffenceAt::of(invocation)?;
        let flags = &ctx.skill_calc(&at.skill)?.flags;
        let (attack, minion) = (flags.contains("attack"), flags.contains("minion"));
        if attack {
            let wielding = SkillInputs::read(ctx, &at.skill)?.wielding();
            combine_stats(ctx, at.actor, wielding, &COMBINED)?;
            if self.is_crossbow_attack(ctx, &at)? {
                combine_stats(ctx, at.actor, wielding, &CROSSBOW)?;
                ctx.set_skill_data(&at.skill, "showAverage", ModValue::Bool(false))?;
                ctx.set_skill_flag(&at.skill, "showAverage", false)?;
                ctx.set_skill_flag(&at.skill, "notAverage", true)?;
            }
        }
        self.burst(ctx, &at)?;
        if minion {
            summon_speed(ctx, &at)?;
        }
        Ok(())
    }
}

impl CombineDps<'_> {
    /// `AverageBurstHits`, `ShowBurst` and `AverageBurstDamage` of the combined output: the
    /// skill's `averageBurstHits`, else its repeats above one, else the held value, else 1;
    /// doubled for a skill that hits with both weapons at once.
    fn burst(&self, ctx: &mut StageCtx<'_>, at: &OffenceAt) -> Result<(), CalcError> {
        let calc = ctx.skill_calc(&at.skill)?;
        let average = calc.data.number("averageBurstHits");
        let doubles = calc.flags.contains("bothWeaponAttack")
            && calc.data.truthy("doubleHitsWhenDualWielding");
        let stats = ctx.state().stats(at.actor)?;
        let hits = match average {
            Some(hits) => hits,
            None => {
                let repeats = stats.get(OutStat::Repeats);
                let repeats = repeats.ok_or_else(|| not_a_number("Repeats"))?;
                let held = stats.get(OutStat::AverageBurstHits);
                (repeats > 1.0).then_some(repeats).or(held).unwrap_or(1.0)
            }
        };
        let hits = if doubles { hits * 2.0 } else { hits };
        ctx.set_stat(at.actor, OutStat::AverageBurstHits, hits)?;
        ctx.set_flag(at.actor, OutStat::ShowBurst, hits > 1.0)?;
        let penalty = self.repeat_penalty(ctx, at)?;
        let damage = ctx.state().stats(at.actor)?.get(OutStat::AverageDamage);
        let damage = damage.ok_or_else(|| not_a_number("AverageDamage"))?;
        let burst = burst_damage(damage, hits, penalty);
        ctx.set_stat(at.actor, OutStat::AverageBurstDamage, burst)
    }

    /// The share of each repeat's damage in the burst: a Seal's `SealRepeatPenalty`, else 1.
    fn repeat_penalty(&self, ctx: &mut StageCtx<'_>, at: &OffenceAt) -> Result<f64, CalcError> {
        let mods = Mods::skill(ctx, &at.skill)?;
        let names = &self.names;
        let sealed = mods.flag(ctx, CfgSel::Nil, &names.has_seals)?
            && mods.flag(ctx, CfgSel::Nil, &names.damage_seal)?
            && !mods.flag(ctx, CfgSel::Nil, &names.no_repeat_bonuses)?;
        if sealed {
            let skill_cfg = CfgSel::Skill(&at.skill);
            mods.modifier(ctx, skill_cfg, &names.seal_repeat_penalty)
        } else {
            Ok(1.0)
        }
    }

    /// A crossbow skill that is not a grenade.
    fn is_crossbow_attack(&self, ctx: &StageCtx<'_>, at: &OffenceAt) -> Result<bool, CalcError> {
        let crossbow = skill_type(self.tables, "CrossbowSkill")?;
        let grenade = skill_type(self.tables, "Grenade")?;
        Ok(has_type(ctx, &at.skill, crossbow)? && !has_type(ctx, &at.skill, grenade)?)
    }
}

/// `skillData.summonSpeed`: the minions summoned per cast at the skill's rate, scaled by its DPS
/// multiplier.
fn summon_speed(ctx: &mut StageCtx<'_>, at: &OffenceAt) -> Result<(), CalcError> {
    let per_cast = actor_number(ctx, at.actor, "SummonedMinionsPerCast")?;
    let per_cast = per_cast.ok_or_else(|| not_a_number("SummonedMinionsPerCast"))?;
    let stats = ctx.state().stats(at.actor)?;
    let rate = stats.get(OutStat::HitSpeed).or(stats.get(OutStat::Speed));
    let rate = rate.ok_or_else(|| not_a_number("Speed"))?;
    let dps_multiplier = stats.get(OutStat::DpsMultiplier);
    let dps_multiplier = dps_multiplier.ok_or_else(|| not_a_number("DpsMultiplier"))?;
    let speed = per_cast * rate * dps_multiplier;
    ctx.set_skill_data(&at.skill, "summonSpeed", ModValue::Number(speed))
}

/// The Lua error PoB raises doing arithmetic on `stat` when it is not a number.
const fn not_a_number(stat: &'static str) -> CalcError {
    CalcError::NotANumber { stage: ID, stat }
}
