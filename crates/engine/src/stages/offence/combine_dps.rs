//! The damage and DPS of both hands combined, `offence.combine_dps`.

// Behaviour reference: Modules/CalcOffence.lua calcs.offence § burst damage after the combine
// (lines 5185-5190) @ 60e8e7c4b

use crate::{CalcError, InvocationId, OffenceAt, OutFamily, OutStat, Stage, StageCtx, StageId};

const ID: StageId = StageId::new("offence.combine_dps");

/// The skill-level section after loop B, `offence.combine_dps`.
#[derive(Clone, Copy, Debug, Default)]
pub struct CombineDps;

impl Stage for CombineDps {
    fn id(&self) -> StageId {
        ID
    }

    fn writes(&self) -> &'static [OutFamily] {
        &[OutFamily::OffenceCombineDps]
    }

    fn run(&self, ctx: &mut StageCtx<'_>, invocation: &InvocationId) -> Result<(), CalcError> {
        let at = OffenceAt::of(invocation)?;
        let calc = ctx.skill_calc(&at.skill)?;
        let average = calc.data.number("averageBurstHits");
        let doubles = calc.flags.contains("bothWeaponAttack")
            && calc.data.truthy("doubleHitsWhenDualWielding");
        let stats = ctx.state().stats(at.actor)?;
        let repeats = stats.get(OutStat::Repeats).ok_or(CalcError::NotANumber {
            stage: ID,
            stat: "Repeats",
        })?;
        let held = stats.get(OutStat::AverageBurstHits);
        let hits = average
            .or((repeats > 1.0).then_some(repeats))
            .or(held)
            .unwrap_or(1.0);
        let hits = if doubles { hits * 2.0 } else { hits };
        ctx.set_stat(at.actor, OutStat::AverageBurstHits, hits)
    }
}

#[cfg(test)]
mod tests;
