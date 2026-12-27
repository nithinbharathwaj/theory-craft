//! An attack's non-damaging ailment stats with both hands combined, `offence.combine_nondamaging`.

// Behaviour reference: Modules/CalcOffence.lua calcs.offence § combine secondary effect stats
// (lines 6317-6326) @ 868135ae

use tc_core::calc::hands::Combine;

use crate::stages::offence::speed::{SkillInputs, combine_stats};
use crate::{
    CalcError, HandStat, InvocationId, OffenceAt, OutFamily, OutStat, Stage, StageCtx, StageId,
};

const ID: StageId = StageId::new("offence.combine_nondamaging");

/// The stats both hands' mean combines. PoB's `ImpaleModifier` is never written by a hand, so
/// combining it writes nothing.
const AVERAGED: [(HandStat, OutStat); 9] = [
    (HandStat::ChillEffectMod, OutStat::ChillEffectMod),
    (HandStat::ChillDuration, OutStat::ChillDuration),
    (HandStat::ShockChance, OutStat::ShockChance),
    (HandStat::ShockDuration, OutStat::ShockDuration),
    (HandStat::ShockEffectMod, OutStat::ShockEffectMod),
    (HandStat::FreezeChance, OutStat::FreezeChance),
    (HandStat::FreezeDurationMod, OutStat::FreezeDurationMod),
    (HandStat::ImpaleChance, OutStat::ImpaleChance),
    (HandStat::ImpaleStoredDamage, OutStat::ImpaleStoredDamage),
];

/// The step that combines an attack's hands after the non-damaging ailments.
#[derive(Debug)]
pub struct CombineNonDamaging;

impl Stage for CombineNonDamaging {
    fn id(&self) -> StageId {
        ID
    }

    fn writes(&self) -> &'static [OutFamily] {
        &[OutFamily::Offence]
    }

    fn run(&self, ctx: &mut StageCtx<'_>, invocation: &InvocationId) -> Result<(), CalcError> {
        let at = OffenceAt::of(invocation)?;
        if !ctx.skill_calc(&at.skill)?.flags.contains("attack") {
            return Ok(());
        }
        let wielding = SkillInputs::read(ctx, &at.skill)?.wielding();
        let combined = AVERAGED.map(|(hand, stat)| (hand, stat, Combine::Average));
        combine_stats(ctx, at.actor, wielding, &combined)
    }
}
