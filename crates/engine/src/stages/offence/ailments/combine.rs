//! An attack's ailment chances and damage with both hands combined, `offence.combine_ailments`.

// Behaviour reference: Modules/CalcOffence.lua calcs.offence § combineStat CHANCE and
// CHANCE_AILMENT (lines 2772-2830), combine secondary effect stats (lines 6305-6315) @ 868135ae

use tc_core::calc::ailment::DamagingAilment;
use tc_core::calc::hands::{Combine, PerHand, Wielding, ailment_weighted, chance_weighted};
use tc_core::calc::pob_math::lua;

use super::stats::stats;
use crate::stages::offence::speed::{SkillInputs, combine_stats};
use crate::{
    ActorRef, CalcError, Hand, HandStat, InvocationId, OffenceAt, OutFamily, OutStat, Stage,
    StageCtx, StageId,
};

const ID: StageId = StageId::new("offence.combine_ailments");

/// The step that combines an attack's hands after the ailment loop.
#[derive(Debug)]
pub struct CombineAilments;

impl Stage for CombineAilments {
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
        for ailment in DamagingAilment::ALL {
            let stats = stats(ailment);
            combine_stats(
                ctx,
                at.actor,
                wielding,
                &[(stats.chance.0, stats.chance.1, Combine::Average)],
            )?;
            let stacks_max = ctx.state().stats(at.actor)?.get(stats.stacks_max.1);
            let max_share = lua::min(1.0, 1.0 / stacks_max.unwrap_or(1.0));
            let dps = |main, off, _: [f64; 2]| ailment_weighted(main, off, max_share);
            weighted(ctx, at.actor, wielding, stats.dps, stats.chance.0, dps)?;
            let flag = format!("{}CanStack", ailment.name().to_lowercase());
            if ctx.skill_calc(&at.skill)?.flags.contains(&flag) {
                weighted(
                    ctx,
                    at.actor,
                    wielding,
                    stats.damage,
                    stats.chance.0,
                    chance_weighted,
                )?;
                combine_stats(
                    ctx,
                    at.actor,
                    wielding,
                    &[
                        (stats.total_dps.0, stats.total_dps.1, Combine::Dps),
                        (stats.stacks_max.0, stats.stacks_max.1, Combine::Dps),
                    ],
                )?;
            }
        }
        Ok(())
    }
}

/// PoB's `CHANCE` and `CHANCE_AILMENT` modes: one hand's value when one hand attacks, and
/// `combine` of both hands' values, weighted by `weight` times hit chance, when both hold it.
fn weighted(
    ctx: &mut StageCtx<'_>,
    actor: ActorRef,
    wielding: Wielding,
    (hand_stat, stat): (HandStat, OutStat),
    weight: HandStat,
    combine: impl Fn(f64, f64, [f64; 2]) -> f64,
) -> Result<(), CalcError> {
    let stats = ctx.state().stats(actor)?;
    let hand = |hand, stat| stats.hand(hand, stat);
    let hands = PerHand {
        main_hand: hand(Hand::MainHand, hand_stat),
        off_hand: hand(Hand::OffHand, hand_stat),
    };
    let value = if wielding == Wielding::Single {
        hands.main_hand.or(hands.off_hand)
    } else if let (Some(main), Some(off)) = (hands.main_hand, hands.off_hand) {
        let weight = |side| {
            let chance = hand(side, weight).ok_or(not_a_number(weight.pob_name()))?;
            let hit = hand(side, HandStat::HitChance).ok_or(not_a_number("HitChance"))?;
            Ok::<_, CalcError>(chance * hit)
        };
        Some(combine(
            main,
            off,
            [weight(Hand::MainHand)?, weight(Hand::OffHand)?],
        ))
    } else {
        None
    };
    match value {
        Some(value) => ctx.set_stat(actor, stat, value),
        None => Ok(()),
    }
}

/// The Lua error PoB raises doing arithmetic on `stat` when it is not a number.
const fn not_a_number(stat: &'static str) -> CalcError {
    CalcError::NotANumber { stage: ID, stat }
}
