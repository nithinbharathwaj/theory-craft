// Behaviour reference: CalcDefence.lua numberOfHitsToDie § the pool table (lines 2036-2085),
// calcs.reducePoolsByDamage § the pools it reads (lines 472-541) @ 868135ae

use tc_core::calc::damage::{DamageType, DamageTypeMap};
use tc_core::calc::hit_pools::{Ally, Defender, Guard, LifeLoss};
use tc_core::model::ModKind;

use super::db::Db;
use crate::{CalcError, DiagnosticKind, OutStat, StageCtx};

pub(super) const ALLIES: [(OutStat, OutStat); 7] = [
    (
        OutStat::FrostShieldLife,
        OutStat::FrostShieldDamageMitigation,
    ),
    (
        OutStat::TotalSpectreLife,
        OutStat::SpectreAllyDamageMitigation,
    ),
    (OutStat::TotalTotemLife, OutStat::TotemAllyDamageMitigation),
    (
        OutStat::TotalVaalRejuvenationTotemLife,
        OutStat::VaalRejuvenationTotemAllyDamageMitigation,
    ),
    (
        OutStat::TotalRadianceSentinelLife,
        OutStat::RadianceSentinelAllyDamageMitigation,
    ),
    (
        OutStat::TotalCompanionLife,
        OutStat::CompanionAllyDamageMitigation,
    ),
    (OutStat::AlliedEnergyShield, OutStat::SoulLinkMitigation),
];

#[derive(Clone, Copy)]
struct TypeStats {
    aegis: OutStat,
    guard_rate: OutStat,
    guard_absorb: OutStat,
    bypass: OutStat,
    mind_over_matter: OutStat,
}

const fn type_stats(kind: DamageType) -> TypeStats {
    match kind {
        DamageType::Physical => TypeStats {
            aegis: OutStat::PhysicalAegis,
            guard_rate: OutStat::PhysicalGuardAbsorbRate,
            guard_absorb: OutStat::PhysicalGuardAbsorb,
            bypass: OutStat::PhysicalEnergyShieldBypass,
            mind_over_matter: OutStat::PhysicalMindOverMatter,
        },
        DamageType::Lightning => TypeStats {
            aegis: OutStat::LightningAegis,
            guard_rate: OutStat::LightningGuardAbsorbRate,
            guard_absorb: OutStat::LightningGuardAbsorb,
            bypass: OutStat::LightningEnergyShieldBypass,
            mind_over_matter: OutStat::LightningMindOverMatter,
        },
        DamageType::Cold => TypeStats {
            aegis: OutStat::ColdAegis,
            guard_rate: OutStat::ColdGuardAbsorbRate,
            guard_absorb: OutStat::ColdGuardAbsorb,
            bypass: OutStat::ColdEnergyShieldBypass,
            mind_over_matter: OutStat::ColdMindOverMatter,
        },
        DamageType::Fire => TypeStats {
            aegis: OutStat::FireAegis,
            guard_rate: OutStat::FireGuardAbsorbRate,
            guard_absorb: OutStat::FireGuardAbsorb,
            bypass: OutStat::FireEnergyShieldBypass,
            mind_over_matter: OutStat::FireMindOverMatter,
        },
        DamageType::Chaos => TypeStats {
            aegis: OutStat::ChaosAegis,
            guard_rate: OutStat::ChaosGuardAbsorbRate,
            guard_absorb: OutStat::ChaosGuardAbsorb,
            bypass: OutStat::ChaosEnergyShieldBypass,
            mind_over_matter: OutStat::ChaosMindOverMatter,
        },
    }
}

fn or_zero(ctx: &StageCtx<'_>, db: Db, stat: OutStat) -> Result<f64, CalcError> {
    Ok(ctx.state().stats(db.actor)?.get(stat).unwrap_or(0.0))
}

pub(super) fn read(ctx: &mut StageCtx<'_>, db: Db) -> Result<Defender, CalcError> {
    let mut allies = Vec::new();
    for (life, share) in ALLIES {
        if let Some(life) = ctx.state().stats(db.actor)?.get(life) {
            let share = db.written(ctx, share)? / 100.0;
            allies.push(Ally { life, share });
        }
    }
    if allies.iter().filter(|ally| ally.life > 0.0).count() > 1 {
        ctx.diagnose(DiagnosticKind::Unsupported {
            mechanic: "defence.ally_order",
        })?;
    }
    let shared_mind = db.written(ctx, OutStat::SharedMindOverMatter)?;
    let mut aegis = DamageTypeMap::default();
    let mut guard = DamageTypeMap::default();
    let mut bypass = DamageTypeMap::default();
    let mut mind_over_matter = DamageTypeMap::default();
    for kind in DamageType::ALL {
        let stats = type_stats(kind);
        aegis[kind] = or_zero(ctx, db, stats.aegis)?;
        guard[kind] = Guard {
            absorb: or_zero(ctx, db, stats.guard_absorb)?,
            rate: db.written(ctx, stats.guard_rate)?,
        };
        bypass[kind] = db.written(ctx, stats.bypass)?;
        mind_over_matter[kind] = shared_mind + db.written(ctx, stats.mind_over_matter)?;
    }
    Ok(Defender {
        allies,
        aegis,
        shared_aegis: or_zero(ctx, db, OutStat::SharedAegis)?,
        shared_elemental_aegis: or_zero(ctx, db, OutStat::SharedElementalAegis)?,
        guard,
        shared_guard: Guard {
            absorb: or_zero(ctx, db, OutStat::SharedGuardAbsorb)?,
            rate: db.written(ctx, OutStat::SharedGuardAbsorbRate)?,
        },
        ward: or_zero(ctx, db, OutStat::Ward)?,
        ward_applies: db.sum(ctx, ModKind::Base, "WardBypass")? == 0.0,
        energy_shield: db.written(ctx, OutStat::EnergyShieldRecoveryCap)?,
        mana: or_zero(ctx, db, OutStat::ManaUnreserved)?,
        life: db.written(ctx, OutStat::Life)?,
        life_recoverable: or_zero(ctx, db, OutStat::LifeRecoverable)?,
        life_loss: LifeLoss {
            prevented: db.written(ctx, OutStat::PreventedLifeLoss)?,
            prevented_below_half: db.written(ctx, OutStat::PreventedLifeLossBelowHalf)?,
            prevented_total: db.written(ctx, OutStat::PreventedLifeLossTotal)?,
            below_half_sum: db.sum(ctx, ModKind::Base, "LifeLossBelowHalfPrevented")?,
        },
        bypass,
        mind_over_matter,
        eternal_life: db.flag(ctx, "EternalLife")?,
        chaos_not_double: db.flag(ctx, "ChaosNotDoubleESDamage")?,
    })
}
