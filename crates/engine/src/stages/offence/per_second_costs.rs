//! The cost per second of each upfront cost, from the rate the skill is used at,
//! `offence.per_second_costs`.

// Behaviour reference: Modules/CalcOffence.lua calcs.offence § cost per second for skills that
// don't already have one (lines 6569-6610) @ 868135ae

use tc_core::calc::cost::Resource;
use tc_core::model::ModName;
use tc_core::stats::OutStat;

use super::mods::Mods;
use crate::{
    ActorRef, CalcError, CfgSel, DiagnosticKind, InvocationId, OffenceAt, OutFamily, Stage,
    StageCtx, StageId,
};

const ID: StageId = StageId::new("offence.per_second_costs");

/// The mechanic reported for a use rate that is not calculated yet.
const UNSUPPORTED_RATE: &str = "offence.per_second_cost_rate";

/// The `offence.per_second_costs` stage.
#[derive(Clone, Copy, Debug, Default)]
pub struct PerSecondCosts;

impl Stage for PerSecondCosts {
    fn id(&self) -> StageId {
        ID
    }

    fn writes(&self) -> &'static [OutFamily] {
        &[OutFamily::OffenceCosts, OutFamily::OffencePerSecondCosts]
    }

    fn run(&self, ctx: &mut StageCtx<'_>, invocation: &InvocationId) -> Result<(), CalcError> {
        let at = OffenceAt::of(invocation)?;
        let protects = [ModName::from_pob("EnergyShieldProtectsMana")];
        let battery = Mods::actor(ctx, ActorRef::Player)?.flag(ctx, CfgSel::Nil, &protects)?;
        let mut cached = None;
        for resource in Resource::ALL {
            let Some(stats) = CostStats::of(resource) else {
                continue;
            };
            let Some(cost) = upfront_cost(ctx, at.actor, stats, battery)? else {
                continue;
            };
            let rate = match cached {
                Some(rate) => rate,
                None => *cached.insert(use_rate(ctx, &at)?),
            };
            let UseRate::PerSecond(per_second) = rate else {
                return ctx.diagnose(DiagnosticKind::Unsupported {
                    mechanic: UNSUPPORTED_RATE,
                });
            };
            let paid = match resource {
                Resource::Mana if battery => CostStats::ES,
                _ => stats,
            };
            let so_far = ctx.state().stats(at.actor)?.get(paid.per_second);
            ctx.set_flag(at.actor, paid.per_second_has, true)?;
            ctx.set_stat(
                at.actor,
                paid.per_second,
                so_far.unwrap_or(0.0) + cost * per_second,
            )?;
        }
        Ok(())
    }
}

/// The output stats of an upfront cost and of its cost per second.
#[derive(Clone, Copy, Debug)]
struct CostStats {
    has: OutStat,
    cost: OutStat,
    per_second_has: OutStat,
    per_second: OutStat,
}

impl CostStats {
    const ES: Self = Self::new(
        OutStat::ESHasCost,
        OutStat::ESCost,
        OutStat::ESPerSecondHasCost,
        OutStat::ESPerSecondCost,
    );

    const fn new(
        has: OutStat,
        cost: OutStat,
        per_second_has: OutStat,
        per_second: OutStat,
    ) -> Self {
        Self {
            has,
            cost,
            per_second_has,
            per_second,
        }
    }

    /// The stats of `resource`, `None` for a cost that is already per second.
    const fn of(resource: Resource) -> Option<Self> {
        use OutStat as S;
        let stats = match resource {
            Resource::Mana => Self::new(
                S::ManaHasCost,
                S::ManaCost,
                S::ManaPerSecondHasCost,
                S::ManaPerSecondCost,
            ),
            Resource::Life => Self::new(
                S::LifeHasCost,
                S::LifeCost,
                S::LifePerSecondHasCost,
                S::LifePerSecondCost,
            ),
            Resource::Es => Self::ES,
            Resource::Ward => Self::new(
                S::WardHasCost,
                S::WardCost,
                S::WardPerSecondHasCost,
                S::WardPerSecondCost,
            ),
            Resource::Soul => Self::new(
                S::SoulHasCost,
                S::SoulCost,
                S::SoulPerSecondHasCost,
                S::SoulPerSecondCost,
            ),
            Resource::Rage => Self::new(
                S::RageHasCost,
                S::RageCost,
                S::RagePerSecondHasCost,
                S::RagePerSecondCost,
            ),
            Resource::ManaPercent => Self::new(
                S::ManaPercentHasCost,
                S::ManaPercentCost,
                S::ManaPercentPerSecondHasCost,
                S::ManaPercentPerSecondCost,
            ),
            Resource::LifePercent => Self::new(
                S::LifePercentHasCost,
                S::LifePercentCost,
                S::LifePercentPerSecondHasCost,
                S::LifePercentPerSecondCost,
            ),
            Resource::WardPercent => Self::new(
                S::WardPercentHasCost,
                S::WardPercentCost,
                S::WardPercentPerSecondHasCost,
                S::WardPercentPerSecondCost,
            ),
            Resource::ManaPerMinute
            | Resource::LifePerMinute
            | Resource::WardPerMinute
            | Resource::ManaPercentPerMinute
            | Resource::LifePercentPerMinute
            | Resource::EsPerMinute
            | Resource::EsPercentPerMinute => return None,
        };
        Some(stats)
    }
}

/// The upfront cost to convert to a cost per second: a positive cost of a skill that has no cost
/// per second in its resource, unless energy shield protects mana, and is used at a speed or has
/// a cooldown.
fn upfront_cost(
    ctx: &StageCtx<'_>,
    actor: ActorRef,
    stats: CostStats,
    battery: bool,
) -> Result<Option<f64>, CalcError> {
    let out = ctx.state().stats(actor)?;
    let cost = out.get(stats.cost).unwrap_or(0.0);
    if out.flag(stats.has) != Some(true) || cost <= 0.0 {
        return Ok(None);
    }
    if out.flag(stats.per_second_has) == Some(true) && !battery {
        return Ok(None);
    }
    let speed = out.get(OutStat::Speed).ok_or(missing("Speed"))?;
    let used = speed > 0.0 || out.get(OutStat::Cooldown).is_some();
    Ok(used.then_some(cost))
}

/// How often the skill pays its upfront costs.
#[derive(Clone, Copy, Debug, PartialEq)]
enum UseRate {
    /// Times per second.
    PerSecond(f64),
    /// A rate not calculated yet: traps, mines, totems and seals unleashed at full charge.
    Unsupported,
}

/// The rate the skill is used at: a trap's or mine's once per cooldown, else at its throwing or
/// laying speed; a totem's at its placement speed, divided among its repeats; once per reload
/// of a crossbow; else at its speed, or once per cooldown when it has no speed, divided among its
/// repeats.
fn use_rate(ctx: &mut StageCtx<'_>, at: &OffenceAt) -> Result<UseRate, CalcError> {
    let flags = &ctx.skill_calc(&at.skill)?.flags;
    if ["trap", "mine"]
        .into_iter()
        .any(|flag| flags.contains(flag))
    {
        let out = ctx.state().stats(at.actor)?;
        let speed = out.get(OutStat::TrapThrowingSpeed);
        let speed = speed.or_else(|| out.get(OutStat::MineLayingSpeed));
        let cooldown = out.get(OutStat::TrapCooldown);
        return Ok(UseRate::PerSecond(
            match cooldown.or_else(|| out.get(OutStat::Cooldown)) {
                Some(cooldown) if cooldown > 0.0 => 1.0 / cooldown,
                _ => speed.ok_or(missing("TrapThrowingSpeed"))?,
            },
        ));
    }
    if flags.contains("totem") {
        let out = ctx.state().stats(at.actor)?;
        let placement = out.get(OutStat::TotemPlacementSpeed);
        let placement = placement.ok_or(missing("TotemPlacementSpeed"))?;
        let repeats = out.get(OutStat::Repeats).unwrap_or(1.0);
        return Ok(UseRate::PerSecond(
            totem_rate(placement, out.get(OutStat::Cooldown)) / repeats,
        ));
    }
    let mods = Mods::skill(ctx, &at.skill)?;
    let mut full_unleash = true;
    for flag in ["HasSeals", "DamageSeal", "UseMaxUnleash"] {
        full_unleash &= mods.flag(ctx, CfgSel::Nil, &[ModName::from_pob(flag)])?;
        if !full_unleash {
            break;
        }
    }
    if full_unleash {
        return Ok(UseRate::Unsupported);
    }
    let out = ctx.state().stats(at.actor)?;
    if let Some(reload) = out.get(OutStat::EffectiveReloadTime) {
        if out.get(OutStat::EffectiveBoltCount).is_none() {
            return Ok(UseRate::PerSecond(0.0));
        }
        let firing = out.get(OutStat::TotalFiringTime);
        let firing = firing.ok_or(missing("TotalFiringTime"))?;
        return Ok(UseRate::PerSecond(1.0 / (firing + reload)));
    }
    let speed = out.get(OutStat::Speed).ok_or(missing("Speed"))?;
    let repeats = out.get(OutStat::Repeats).unwrap_or(1.0);
    Ok(UseRate::PerSecond(
        skill_rate(speed, out.get(OutStat::Cooldown)) / repeats,
    ))
}

/// The speed, or once per cooldown when the skill has a cooldown and no speed.
fn skill_rate(speed: f64, cooldown: Option<f64>) -> f64 {
    match cooldown {
        Some(cooldown) if cooldown > 0.0 && speed <= 0.0 => 1.0 / cooldown,
        _ => speed,
    }
}

/// The placement speed, or once per cooldown when the skill has a cooldown and no placement
/// speed.
fn totem_rate(placement: f64, cooldown: Option<f64>) -> f64 {
    match cooldown {
        Some(cooldown) if cooldown > 0.0 && placement <= 0.0 => 1.0 / cooldown,
        _ => placement,
    }
}

fn missing(stat: &'static str) -> CalcError {
    CalcError::NotANumber { stage: ID, stat }
}

#[cfg(test)]
mod tests;
