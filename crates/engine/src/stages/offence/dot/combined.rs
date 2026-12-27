// Behaviour reference: Modules/CalcOffence.lua calcs.offence § calculate combined DPS estimate
// (lines 6650-6675), TotalDotDPS, culling and reservation DPS (lines 6802-6819) @ 868135ae

use tc_core::calc::ailment::DamagingAilment;
use tc_core::calc::pob_math::lua;
use tc_core::stats::OutStat;
use tc_data::GameData;

use crate::stages::setup::tables::Tables;
use crate::{ActorRef, CalcError, InvocationId, OffenceAt, OutFamily, Stage, StageCtx, StageId};

const ID: StageId = StageId::new("offence.combined_dps");

struct AilmentDps {
    flag: &'static str,
    can_stack: &'static str,
    dps: OutStat,
    damage: OutStat,
    total_dps: OutStat,
    with: OutStat,
}

const fn ailment_dps(ailment: DamagingAilment) -> AilmentDps {
    match ailment {
        DamagingAilment::Bleed => AilmentDps {
            flag: "bleed",
            can_stack: "bleedCanStack",
            dps: OutStat::BleedDPS,
            damage: OutStat::BleedDamage,
            total_dps: OutStat::TotalBleedDPS,
            with: OutStat::WithBleedDPS,
        },
        DamagingAilment::Poison => AilmentDps {
            flag: "poison",
            can_stack: "poisonCanStack",
            dps: OutStat::PoisonDPS,
            damage: OutStat::PoisonDamage,
            total_dps: OutStat::TotalPoisonDPS,
            with: OutStat::WithPoisonDPS,
        },
        DamagingAilment::Ignite => AilmentDps {
            flag: "ignite",
            can_stack: "igniteCanStack",
            dps: OutStat::IgniteDPS,
            damage: OutStat::IgniteDamage,
            total_dps: OutStat::TotalIgniteDPS,
            with: OutStat::WithIgniteDPS,
        },
    }
}

const TOTAL_DOT_TERMS: [&[OutStat]; 8] = [
    &[OutStat::TotalDot],
    &[OutStat::TotalPoisonDPS, OutStat::PoisonDPS],
    &[OutStat::CausticGroundDPS],
    &[OutStat::TotalIgniteDPS, OutStat::IgniteDPS],
    &[OutStat::BurningGroundDPS],
    &[OutStat::TotalBleedDPS, OutStat::BleedDPS],
    &[OutStat::CorruptingBloodDPS],
    &[OutStat::DecayDPS],
];

/// The combined DPS stage of one calculation.
#[derive(Debug)]
pub struct CombinedDps {
    cap: f64,
}

impl CombinedDps {
    /// The stage reading the DoT cap of `data`.
    ///
    /// # Errors
    ///
    /// [`CalcError::MissingData`] when the data lacks the DoT cap.
    pub fn new(data: &GameData) -> Result<Self, CalcError> {
        Ok(Self {
            cap: Tables::new(data).constant("misc", "DotDpsCap")?,
        })
    }
}

impl Stage for CombinedDps {
    fn id(&self) -> StageId {
        ID
    }

    fn writes(&self) -> &'static [OutFamily] {
        &[OutFamily::CombinedDps]
    }

    fn run(&self, ctx: &mut StageCtx<'_>, invocation: &InvocationId) -> Result<(), CalcError> {
        let at = OffenceAt::of(invocation)?;
        let calc = ctx.skill_calc(&at.skill)?;
        let show_average = calc.data.truthy("showAverage");
        let dot = calc.flags.contains("dot");
        let inflicted = DamagingAilment::ALL.map(|ailment| {
            let stats = ailment_dps(ailment);
            let stacks = calc.flags.contains(stats.can_stack);
            let inflicts = calc.flags.contains(stats.flag);
            (stats, inflicts.then_some(stacks))
        });
        let base = if show_average {
            required(ctx, at.actor, OutStat::AverageDamage)?
        } else {
            required(ctx, at.actor, OutStat::TotalDPS)?
        };
        if dot {
            let dot = stat(ctx, at.actor, OutStat::TotalDot)?.unwrap_or(0.0);
            ctx.set_stat(at.actor, OutStat::WithDotDPS, base + dot)?;
        }
        let average = with_ailments(ctx, at.actor, &inflicted, base, show_average)?;
        ctx.set_stat(at.actor, OutStat::CombinedAvg, average)?;
        let total_dot = self.total_dot(ctx, at.actor)?;
        let combined = if show_average { base } else { base + total_dot };
        let cull = lua::max(1.0, required(ctx, at.actor, OutStat::CullMultiplier)?);
        let reservation = required(ctx, at.actor, OutStat::ReservationDpsMultiplier)?;
        ctx.set_stat(at.actor, OutStat::CullingDPS, combined * (cull - 1.0))?;
        ctx.set_stat(
            at.actor,
            OutStat::ReservationDPS,
            combined * (reservation - 1.0),
        )?;
        ctx.set_stat(
            at.actor,
            OutStat::CombinedDPS,
            combined * cull * reservation,
        )
    }
}

impl CombinedDps {
    #[expect(
        clippy::float_cmp,
        reason = "PoB flags the total when capping changed it, comparing exactly"
    )]
    fn total_dot(&self, ctx: &mut StageCtx<'_>, actor: ActorRef) -> Result<f64, CalcError> {
        let mut uncapped = 0.0;
        for (index, term) in TOTAL_DOT_TERMS.iter().enumerate() {
            let mut value = None;
            for &held in *term {
                value = value.or(stat(ctx, actor, held)?);
            }
            let value = value.unwrap_or(0.0);
            uncapped = if index == 0 { value } else { uncapped + value };
        }
        let total = lua::min(uncapped, self.cap);
        ctx.set_stat(actor, OutStat::TotalDotDPS, total)?;
        if total != uncapped {
            ctx.set_flag(actor, OutStat::ShowTotalDotDPS, true)?;
        }
        Ok(total)
    }
}

fn with_ailments(
    ctx: &mut StageCtx<'_>,
    actor: ActorRef,
    inflicted: &[(AilmentDps, Option<bool>); 3],
    base: f64,
    show_average: bool,
) -> Result<f64, CalcError> {
    let mut average = base;
    for (stats, stacks) in inflicted {
        let with = match (stacks, show_average) {
            (None, _) => Some(base),
            (Some(true), true) => {
                average = base + required(ctx, actor, stats.damage)?;
                None
            }
            (Some(true), false) => Some(base + required(ctx, actor, stats.total_dps)?),
            (Some(false), true) => {
                let damage = required(ctx, actor, stats.damage)?;
                average += damage;
                Some(base + damage)
            }
            (Some(false), false) => Some(base + required(ctx, actor, stats.dps)?),
        };
        if let Some(with) = with {
            ctx.set_stat(actor, stats.with, with)?;
        }
    }
    Ok(average)
}

fn stat(ctx: &StageCtx<'_>, actor: ActorRef, stat: OutStat) -> Result<Option<f64>, CalcError> {
    Ok(ctx.state().stats(actor)?.get(stat))
}

fn required(ctx: &StageCtx<'_>, actor: ActorRef, held: OutStat) -> Result<f64, CalcError> {
    stat(ctx, actor, held)?.ok_or(CalcError::NotANumber {
        stage: ID,
        stat: held.pob_name(),
    })
}
