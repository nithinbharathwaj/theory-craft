//! The crit, damage, DPS and crossbow stats of both hands combined, and a minion skill's summon
//! speed, `offence.combine_dps`.

// Behaviour reference: Modules/CalcOffence.lua calcs.offence § combine crit stats, average
// damage and DPS, crossbows (lines 4963-5014), summon speed (lines 5129-5131) @ 868135ae

use tc_core::calc::hands::Combine;
use tc_core::model::ModValue;
use tc_data::GameData;

use crate::stages::offence::mods::actor_number;
use crate::stages::offence::speed::{SkillInputs, combine_stats, has_type, skill_type};
use crate::stages::setup::tables::Tables;
use crate::{
    CalcError, HandStat, InvocationId, OffenceAt, OutFamily, OutStat, Stage, StageCtx, StageId,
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

/// The skill-level DPS section after loop B, `offence.combine_dps`.
#[derive(Debug)]
pub struct CombineDps<'d> {
    tables: Tables<'d>,
}

impl<'d> CombineDps<'d> {
    /// The stage reading the skill types of `data`.
    #[must_use]
    pub fn new(data: &'d GameData) -> Self {
        Self {
            tables: Tables::new(data),
        }
    }
}

impl Stage for CombineDps<'_> {
    fn id(&self) -> StageId {
        ID
    }

    fn writes(&self) -> &'static [OutFamily] {
        &[OutFamily::Offence]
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
        if minion {
            summon_speed(ctx, &at)?;
        }
        Ok(())
    }
}

impl CombineDps<'_> {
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
