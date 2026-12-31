//! Average hit, average damage, burst damage and DPS per pass, `offence.average_dps`, then the
//! hands combined, `offence.combine_dps` (M3-15; CalcOffence.lua lines 4800-5132).

// Behaviour reference: Modules/CalcOffence.lua calcs.offence § calculate average damage and
// final DPS (lines 4800-4817), the PvP flags (lines 4860-4874) @ 868135ae

mod combine;
#[cfg(test)]
mod tests;

use tc_core::calc::dps::{average_damage, burst_damage, total_dps};
use tc_core::model::ModName;

pub use combine::CombineDps;

use super::mods::Mods;
use super::speed::names;
use crate::{
    CalcError, CfgSel, DiagnosticKind, HandStat, InputValue, InvocationId, OffenceAt, OffenceCall,
    OutFamily, OutStat, Stage, StageCtx, StageId,
};

const ID: StageId = StageId::new("offence.average_dps");

const PVP: &str = "offence.pvp";

/// Each PvP skill flag PoB sets on every pass, with the skill flag it copies under PvP scaling;
/// `isPvP` copies none and `notAttackPvP` the negation of `attack`.
const PVP_FLAGS: [(&str, PvpFlag); 6] = [
    ("isPvP", PvpFlag::Set),
    ("notAttackPvP", PvpFlag::Not("attack")),
    ("attackPvP", PvpFlag::Copy("attack")),
    ("weapon1AttackPvP", PvpFlag::Copy("weapon1Attack")),
    ("weapon2AttackPvP", PvpFlag::Copy("weapon2Attack")),
    ("notAveragePvP", PvpFlag::Copy("notAverage")),
];

#[derive(Clone, Copy, Debug)]
enum PvpFlag {
    Set,
    Copy(&'static str),
    Not(&'static str),
}

/// The config's PvP scaling, PoB's `configInput.PvpScaling`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum PvpScaling {
    /// Unset or `false`.
    #[default]
    Off,
    /// Set to any other value.
    On,
}

impl PvpScaling {
    /// The scaling of the config input: on when Lua takes it as true.
    #[must_use]
    pub fn from_input(input: Option<InputValue<'_>>) -> Self {
        if input.is_some_and(InputValue::is_truthy) {
            Self::On
        } else {
            Self::Off
        }
    }
}

#[derive(Debug)]
struct Names {
    has_seals: [ModName; 1],
    damage_seal: [ModName; 1],
    no_repeat_bonuses: [ModName; 1],
    seal_repeat_penalty: [ModName; 1],
}

/// The average damage and DPS stage of one calculation.
#[derive(Debug)]
pub struct AverageDps {
    pvp: PvpScaling,
    names: Names,
}

impl AverageDps {
    /// The stage with the config's PvP scaling.
    #[must_use]
    pub fn new(pvp: PvpScaling) -> Self {
        Self {
            pvp,
            names: Names {
                has_seals: names(["HasSeals"]),
                damage_seal: names(["DamageSeal"]),
                no_repeat_bonuses: names(["NoRepeatBonuses"]),
                seal_repeat_penalty: names(["SealRepeatPenalty"]),
            },
        }
    }
}

impl Stage for AverageDps {
    fn id(&self) -> StageId {
        ID
    }

    fn writes(&self) -> &'static [OutFamily] {
        &[
            OutFamily::Offence,
            OutFamily::HandOffence,
            OutFamily::OffenceDps,
        ]
    }

    fn run(&self, ctx: &mut StageCtx<'_>, invocation: &InvocationId) -> Result<(), CalcError> {
        let at = OffenceAt::of(invocation)?;
        let flags = &ctx.skill_calc(&at.skill)?.flags;
        let (fake_hit, monster_explode) =
            (flags.contains("fakeHit"), flags.contains("monsterExplode"));
        let averages = ctx
            .offence_call(at.actor)?
            .and_then(OffenceCall::hit_averages);
        let averages = averages.ok_or(CalcError::NoHitAverages)?;
        let crit_chance = required(ctx, &at, HandStat::CritChance)?;
        let average_hit = if fake_hit {
            0.0
        } else {
            averages.average_hit(crit_chance)
        };
        ctx.set_pass_stat(&at, HandStat::AverageHit, average_hit)?;
        if monster_explode {
            let mechanic = "offence.corpse_explosion";
            ctx.diagnose(DiagnosticKind::Unsupported { mechanic })?;
        }
        let hit_chance = required(ctx, &at, HandStat::HitChance)?;
        let damage = average_damage(average_hit, hit_chance);
        ctx.set_pass_stat(&at, HandStat::AverageDamage, damage)?;
        let hits = ctx
            .pass_stat(&at, HandStat::AverageBurstHits)?
            .unwrap_or(1.0);
        ctx.set_stat(at.actor, OutStat::AverageBurstHits, hits)?;
        let penalty = self.repeat_penalty(ctx, &at)?;
        ctx.set_stat(
            at.actor,
            OutStat::AverageBurstDamage,
            burst_damage(damage, hits, penalty),
        )?;
        ctx.set_flag(at.actor, OutStat::ShowBurst, hits > 1.0)?;
        let stats = ctx.state().stats(at.actor)?;
        let rate = stats.get(OutStat::HitSpeed).or(stats.get(OutStat::Speed));
        let quantity = stats.get(OutStat::QuantityMultiplier).unwrap_or(1.0);
        let rate = rate.ok_or_else(|| not_a_number("Speed"))?;
        let dps_multiplier = required(ctx, &at, HandStat::DpsMultiplier)?;
        let dps = total_dps(damage, rate, dps_multiplier, quantity);
        ctx.set_pass_stat(&at, HandStat::TotalDPS, dps)?;
        self.pvp_flags(ctx, &at)
    }
}

impl AverageDps {
    /// Sets the PvP skill flags; PoB's PvP values under PvP scaling are reported as unsupported.
    fn pvp_flags(&self, ctx: &mut StageCtx<'_>, at: &OffenceAt) -> Result<(), CalcError> {
        let flags = &ctx.skill_calc(&at.skill)?.flags;
        let values = PVP_FLAGS.map(|(name, flag)| {
            let value = self.pvp == PvpScaling::On
                && match flag {
                    PvpFlag::Set => true,
                    PvpFlag::Copy(of) => flags.contains(of),
                    PvpFlag::Not(of) => !flags.contains(of),
                };
            (name, value)
        });
        for (name, value) in values {
            ctx.set_skill_flag(&at.skill, name, value)?;
        }
        if self.pvp == PvpScaling::On {
            ctx.diagnose(DiagnosticKind::Unsupported { mechanic: PVP })?;
        }
        Ok(())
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
}

/// A number of the pass output PoB does arithmetic on.
fn required(ctx: &StageCtx<'_>, at: &OffenceAt, stat: HandStat) -> Result<f64, CalcError> {
    ctx.pass_stat(at, stat)?
        .ok_or_else(|| not_a_number(stat.pob_name()))
}

/// The Lua error PoB raises doing arithmetic on `stat` when it is not a number.
const fn not_a_number(stat: &'static str) -> CalcError {
    CalcError::NotANumber { stage: ID, stat }
}
