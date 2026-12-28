// Behaviour reference: CalcDefence.lua calcLifeHitPoolWithLossPrevention (lines 461-465),
// calcs.buildDefenceEstimations § life recoverable to the total pool (lines 2829-3213) @ 868135ae

use std::slice;

use tc_core::calc::damage::{DamageType, DamageTypeMap};
use tc_core::calc::pob_math::lua;
use tc_core::model::{ModKind, ModName};

use super::db::Db;
use super::unmodelled;
use crate::{
    CalcError, DiagnosticKind, InvocationId, OutFamily, OutStat, Stage, StageCtx, StageId,
};

const ID: StageId = StageId::new("defence.ehp_pools");

const READS: [&str; 31] = [
    "DamageInsteadReservesLife",
    "LifeLossPrevented",
    "LifeLossBelowHalfPrevented",
    "UnblockedDamageDoesBypassES",
    "DamageTakenFromManaBeforeLife",
    "EnergyShieldProtectsMana",
    "GuardAbsorbRate",
    "GuardAbsorbLimit",
    "GuardMaximumBasedOnEnergyShield",
    "AegisValue",
    "ElementalAegisValue",
    "FrostGlobeHealth",
    "FrostGlobeDamageMitigation",
    "TakenFromSpectresBeforeYou",
    "TotalSpectreLife",
    "TakenFromTotemsBeforeYou",
    "TotalTotemLife",
    "takenFromVaalRejuvenationTotemsBeforeYou",
    "TotalVaalRejuvenationTotemLife",
    "takenFromRadianceSentinelBeforeYou",
    "TotalRadianceSentinelLife",
    "TakenFromCompanionBeforeYou",
    "TakenFromCompanionBeforeYouFromDeflected",
    "TotalCompanionLife",
    "TakenFromParentESBeforeYou",
    "TakenFromPartyMemberESBeforeYou",
    "VaalArcticArmourMaxHits",
    "VaalArcticArmourMitigation",
    "WardBypass",
    "EternalLife",
    "ChaosNotDoubleESDamage",
];

#[derive(Clone, Copy, Debug)]
struct TypeStats {
    bypass: OutStat,
    mind_over_matter: OutStat,
    mana_life: OutStat,
    mana_hit_pool: OutStat,
    guard_rate: OutStat,
    guard_absorb: OutStat,
    aegis: OutStat,
    aegis_display: Option<OutStat>,
    total_pool: OutStat,
    total_hit_pool: OutStat,
}

const fn type_stats(kind: DamageType) -> TypeStats {
    match kind {
        DamageType::Physical => TypeStats {
            bypass: OutStat::PhysicalEnergyShieldBypass,
            mind_over_matter: OutStat::PhysicalMindOverMatter,
            mana_life: OutStat::PhysicalManaEffectiveLife,
            mana_hit_pool: OutStat::PhysicalMoMHitPool,
            guard_rate: OutStat::PhysicalGuardAbsorbRate,
            guard_absorb: OutStat::PhysicalGuardAbsorb,
            aegis: OutStat::PhysicalAegis,
            aegis_display: None,
            total_pool: OutStat::PhysicalTotalPool,
            total_hit_pool: OutStat::PhysicalTotalHitPool,
        },
        DamageType::Lightning => TypeStats {
            bypass: OutStat::LightningEnergyShieldBypass,
            mind_over_matter: OutStat::LightningMindOverMatter,
            mana_life: OutStat::LightningManaEffectiveLife,
            mana_hit_pool: OutStat::LightningMoMHitPool,
            guard_rate: OutStat::LightningGuardAbsorbRate,
            guard_absorb: OutStat::LightningGuardAbsorb,
            aegis: OutStat::LightningAegis,
            aegis_display: Some(OutStat::LightningAegisDisplay),
            total_pool: OutStat::LightningTotalPool,
            total_hit_pool: OutStat::LightningTotalHitPool,
        },
        DamageType::Cold => TypeStats {
            bypass: OutStat::ColdEnergyShieldBypass,
            mind_over_matter: OutStat::ColdMindOverMatter,
            mana_life: OutStat::ColdManaEffectiveLife,
            mana_hit_pool: OutStat::ColdMoMHitPool,
            guard_rate: OutStat::ColdGuardAbsorbRate,
            guard_absorb: OutStat::ColdGuardAbsorb,
            aegis: OutStat::ColdAegis,
            aegis_display: Some(OutStat::ColdAegisDisplay),
            total_pool: OutStat::ColdTotalPool,
            total_hit_pool: OutStat::ColdTotalHitPool,
        },
        DamageType::Fire => TypeStats {
            bypass: OutStat::FireEnergyShieldBypass,
            mind_over_matter: OutStat::FireMindOverMatter,
            mana_life: OutStat::FireManaEffectiveLife,
            mana_hit_pool: OutStat::FireMoMHitPool,
            guard_rate: OutStat::FireGuardAbsorbRate,
            guard_absorb: OutStat::FireGuardAbsorb,
            aegis: OutStat::FireAegis,
            aegis_display: Some(OutStat::FireAegisDisplay),
            total_pool: OutStat::FireTotalPool,
            total_hit_pool: OutStat::FireTotalHitPool,
        },
        DamageType::Chaos => TypeStats {
            bypass: OutStat::ChaosEnergyShieldBypass,
            mind_over_matter: OutStat::ChaosMindOverMatter,
            mana_life: OutStat::ChaosManaEffectiveLife,
            mana_hit_pool: OutStat::ChaosMoMHitPool,
            guard_rate: OutStat::ChaosGuardAbsorbRate,
            guard_absorb: OutStat::ChaosGuardAbsorb,
            aegis: OutStat::ChaosAegis,
            aegis_display: None,
            total_pool: OutStat::ChaosTotalPool,
            total_hit_pool: OutStat::ChaosTotalHitPool,
        },
    }
}

#[derive(Debug)]
struct TypeNames {
    mind_over_matter: ModName,
    guard_rate: ModName,
    guard_limit: Box<str>,
    aegis: ModName,
}

impl TypeNames {
    fn new(kind: DamageType) -> Self {
        let t = kind.name();
        Self {
            mind_over_matter: ModName::from_pob(&format!("{t}DamageTakenFromManaBeforeLife")),
            guard_rate: ModName::from_pob(&format!("{t}GuardAbsorbRate")),
            guard_limit: format!("{t}GuardAbsorbLimit").into(),
            aegis: ModName::from_pob(&format!("{t}AegisValue")),
        }
    }

    fn all(&self) -> impl Iterator<Item = &ModName> {
        [&self.mind_over_matter, &self.guard_rate, &self.aegis].into_iter()
    }
}

/// The EHP pools stage of one calculation.
#[derive(Debug)]
pub struct EhpPools {
    names: DamageTypeMap<TypeNames>,
    reads: Box<[&'static str]>,
}

impl EhpPools {
    /// The stage.
    #[must_use]
    pub fn new() -> Self {
        let names = DamageTypeMap::from_fn(TypeNames::new);
        let mut per_type =
            unmodelled::stat_names(names.iter().flat_map(|(_, names)| names.all())).into_vec();
        per_type.extend(names.iter().map(|(kind, _)| guard_limit_name(kind)));
        per_type.extend(names.iter().map(|(kind, _)| bypass_name(kind)));
        Self {
            reads: READS.into_iter().chain(per_type).collect(),
            names,
        }
    }
}

impl Default for EhpPools {
    fn default() -> Self {
        Self::new()
    }
}

const fn bypass_name(kind: DamageType) -> &'static str {
    match kind {
        DamageType::Physical => "PhysicalEnergyShieldBypass",
        DamageType::Lightning => "LightningEnergyShieldBypass",
        DamageType::Cold => "ColdEnergyShieldBypass",
        DamageType::Fire => "FireEnergyShieldBypass",
        DamageType::Chaos => "ChaosEnergyShieldBypass",
    }
}

const fn guard_limit_name(kind: DamageType) -> &'static str {
    match kind {
        DamageType::Physical => "PhysicalGuardAbsorbLimit",
        DamageType::Lightning => "LightningGuardAbsorbLimit",
        DamageType::Cold => "ColdGuardAbsorbLimit",
        DamageType::Fire => "FireGuardAbsorbLimit",
        DamageType::Chaos => "ChaosGuardAbsorbLimit",
    }
}

impl Stage for EhpPools {
    fn id(&self) -> StageId {
        ID
    }

    fn writes(&self) -> &'static [OutFamily] {
        &[OutFamily::EhpPools]
    }

    fn run(&self, ctx: &mut StageCtx<'_>, invocation: &InvocationId) -> Result<(), CalcError> {
        ctx.charge_iter(DamageType::ALL.len().saturating_mul(4))?;
        let db = Db::of(ctx, invocation)?;
        unmodelled::report_reads(ctx, db, &self.reads)?;
        let life = life_pools(ctx, db)?;
        let bypass = bypass(ctx, db)?;
        let mana = self.mind_over_matter(ctx, db, life, &bypass)?;
        self.guard(ctx, db)?;
        self.aegis(ctx, db)?;
        allies(ctx, db)?;
        let arctic = db.sum(ctx, ModKind::Base, "VaalArcticArmourMaxHits")?;
        ctx.set_stat(db.actor, OutStat::VaalArcticArmourLife, arctic)?;
        let mitigation = -db.sum(ctx, ModKind::More, "VaalArcticArmourMitigation")? / 100.0;
        let mitigation = lua::min(mitigation, 1.0);
        ctx.set_stat(db.actor, OutStat::VaalArcticArmourMitigation, mitigation)?;
        total_pools(ctx, db, &bypass, &mana)
    }
}

#[derive(Clone, Copy)]
struct Life {
    recoverable: f64,
    hit_pool: f64,
}

/// A life pool and its hit pool behind another pool.
#[derive(Clone, Copy, Default)]
struct Pools {
    pool: f64,
    hit_pool: f64,
}

fn life_pools(ctx: &mut StageCtx<'_>, db: Db) -> Result<Life, CalcError> {
    let life = db.written(ctx, OutStat::Life)?;
    let mut recoverable = db.written(ctx, OutStat::LifeUnreserved)?;
    if db.flag(ctx, "DamageInsteadReservesLife")? {
        recoverable = db.written(ctx, OutStat::LifeCancellableReservation)? / 100.0 * life;
    }
    let recoverable = lua::max(recoverable, 1.0);
    ctx.set_stat(db.actor, OutStat::LifeRecoverable, recoverable)?;
    let prevented = lua::min(db.sum(ctx, ModKind::Base, "LifeLossPrevented")?, 100.0);
    let below_half = db.sum(ctx, ModKind::Base, "LifeLossBelowHalfPrevented")?;
    let prevented_below_half = (1.0 - prevented / 100.0) * below_half;
    let portion = lua::min(life * 0.5 / recoverable, 1.0);
    let half = life * 0.5;
    let above_low = lua::max(recoverable - half, 0.0);
    let hit_pool = above_low / (1.0 - prevented / 100.0)
        + lua::min(recoverable, half) / (1.0 - below_half / 100.0) / (1.0 - prevented / 100.0);
    let written = [
        (OutStat::PreventedLifeLoss, prevented),
        (OutStat::PreventedLifeLossBelowHalf, prevented_below_half),
        (
            OutStat::PreventedLifeLossTotal,
            prevented + prevented_below_half * portion,
        ),
        (OutStat::LifeHitPool, hit_pool),
    ];
    for (stat, value) in written {
        ctx.set_stat(db.actor, stat, value)?;
    }
    Ok(Life {
        recoverable,
        hit_pool,
    })
}

/// `pool` once `protected` of it is behind a share `kept` that the other pool takes.
fn behind(pool: f64, protected: f64, kept: f64) -> f64 {
    lua::max(pool - protected, 0.0) + lua::min(pool, protected) / kept
}

/// The life pools behind `mana` (and its hit pool) when `share` percent is taken from it first.
fn behind_mana(life: Life, mana: Pools, share: f64) -> Pools {
    if share >= 100.0 {
        return Pools {
            pool: life.recoverable + mana.pool,
            hit_pool: life.hit_pool + mana.hit_pool,
        };
    }
    let kept = 1.0 - share / 100.0;
    let protected = mana.pool / (share / 100.0) * kept;
    let hit_protected = mana.hit_pool / (share / 100.0) * kept;
    Pools {
        pool: behind(life.recoverable, protected, kept),
        hit_pool: behind(life.hit_pool, hit_protected, kept),
    }
}

/// The mana that takes damage first, with the energy shield in front of it under
/// `EnergyShieldProtectsMana` when `bypass` (a fraction) is below 1; `mana_protected` is the mana
/// the energy shield covers.
fn mana_source(
    mana: f64,
    life: Life,
    bypass: f64,
    energy_shield: f64,
    mana_protected: f64,
) -> Pools {
    if bypass > 0.0 {
        Pools {
            pool: lua::max(mana - mana_protected, -life.recoverable)
                + lua::min(mana + life.recoverable, mana_protected) / bypass,
            hit_pool: lua::max(mana - mana_protected, -life.hit_pool)
                + lua::min(mana + life.hit_pool, mana_protected) / bypass,
        }
    } else {
        let pool = mana + energy_shield;
        Pools {
            pool,
            hit_pool: pool,
        }
    }
}

struct Bypass {
    by_type: DamageTypeMap<f64>,
    minimum: f64,
}

struct Mana {
    by_type: DamageTypeMap<Pools>,
}

fn bypass(ctx: &mut StageCtx<'_>, db: Db) -> Result<Bypass, CalcError> {
    let unblocked = db.flag(ctx, "UnblockedDamageDoesBypassES")?;
    let mut any = false;
    let mut minimum = 100.0;
    let mut by_type = DamageTypeMap::default();
    for kind in DamageType::ALL {
        let mut bypass = if unblocked {
            any = true;
            100.0
        } else {
            let bypass = override_or_sum(ctx, db, bypass_name(kind))?;
            any |= bypass != 0.0;
            bypass
        };
        bypass = lua::max(lua::min(bypass, 100.0), 0.0);
        ctx.set_stat(db.actor, type_stats(kind).bypass, bypass)?;
        minimum = lua::min(minimum, bypass);
        by_type[kind] = bypass;
    }
    ctx.set_flag(db.actor, OutStat::AnyBypass, any)?;
    ctx.set_stat(db.actor, OutStat::MinimumBypass, minimum)?;
    Ok(Bypass { by_type, minimum })
}

impl EhpPools {
    fn mind_over_matter(
        &self,
        ctx: &mut StageCtx<'_>,
        db: Db,
        life: Life,
        bypass: &Bypass,
    ) -> Result<Mana, CalcError> {
        let shared = lua::min(
            db.sum(ctx, ModKind::Base, "DamageTakenFromManaBeforeLife")?,
            100.0,
        );
        ctx.set_stat(db.actor, OutStat::SharedMindOverMatter, shared)?;
        let mana = lua::max(db.written(ctx, OutStat::ManaUnreserved)?, 0.0);
        let energy_shield = db.written(ctx, OutStat::EnergyShieldRecoveryCap)?;
        let protects = db.flag(ctx, "EnergyShieldProtectsMana")?;
        let shared_pools = if shared > 0.0 {
            let es_bypass = bypass.minimum / 100.0;
            let source = if protects && es_bypass < 1.0 {
                let protected = lua::min(mana / es_bypass - mana, energy_shield);
                mana_source(mana, life, es_bypass, energy_shield, protected)
            } else {
                Pools {
                    pool: mana,
                    hit_pool: mana,
                }
            };
            behind_mana(life, source, shared)
        } else {
            Pools {
                pool: life.recoverable,
                hit_pool: life.hit_pool,
            }
        };
        ctx.set_stat(
            db.actor,
            OutStat::SharedManaEffectiveLife,
            shared_pools.pool,
        )?;
        ctx.set_stat(db.actor, OutStat::SharedMoMHitPool, shared_pools.hit_pool)?;
        let mut specific_types = false;
        let mut by_type = DamageTypeMap::default();
        for (kind, names) in self.names.iter() {
            let stats = type_stats(kind);
            let typed =
                db.sum_names(ctx, ModKind::Base, slice::from_ref(&names.mind_over_matter))?;
            let typed = lua::min(typed, 100.0 - shared);
            ctx.set_stat(db.actor, stats.mind_over_matter, typed)?;
            let type_bypass = bypass.by_type[kind];
            let pools = if typed > 0.0 || (type_bypass > bypass.minimum && shared > 0.0) {
                specific_types = true;
                let es_bypass = type_bypass / 100.0;
                let source = if protects && type_bypass < 100.0 {
                    let protected = energy_shield / (1.0 - es_bypass) * es_bypass;
                    mana_source(mana, life, es_bypass, energy_shield, protected)
                } else {
                    Pools {
                        pool: mana,
                        hit_pool: mana,
                    }
                };
                behind_mana(life, source, typed + shared)
            } else {
                shared_pools
            };
            ctx.set_stat(db.actor, stats.mana_life, pools.pool)?;
            ctx.set_stat(db.actor, stats.mana_hit_pool, pools.hit_pool)?;
            by_type[kind] = pools;
        }
        ctx.set_flag(
            db.actor,
            OutStat::EhpSectionAnySpecificTypes,
            specific_types,
        )?;
        ctx.set_flag(db.actor, OutStat::AnySpecificMindOverMatter, specific_types)?;
        let only_shared = shared > 0.0 && !specific_types;
        ctx.set_flag(db.actor, OutStat::OnlySharedMindOverMatter, only_shared)?;
        Ok(Mana { by_type })
    }

    fn guard(&self, ctx: &mut StageCtx<'_>, db: Db) -> Result<(), CalcError> {
        let shared = lua::min(db.sum(ctx, ModKind::Base, "GuardAbsorbRate")?, 100.0);
        ctx.set_stat(db.actor, OutStat::SharedGuardAbsorbRate, shared)?;
        if shared > 0.0 {
            ctx.set_flag(db.actor, OutStat::OnlySharedGuard, true)?;
            let limit = db.max(ctx, "GuardAbsorbLimit")?.unwrap_or(0.0);
            let cap = if db.flag(ctx, "GuardMaximumBasedOnEnergyShield")? {
                db.written(ctx, OutStat::EnergyShield)?
            } else {
                db.written(ctx, OutStat::Life)?
            };
            ctx.set_stat(
                db.actor,
                OutStat::SharedGuardAbsorb,
                lua::min(limit, 2.0 * cap),
            )?;
        }
        let mut any = false;
        for (kind, names) in self.names.iter() {
            let stats = type_stats(kind);
            let rate = db.sum_names(ctx, ModKind::Base, slice::from_ref(&names.guard_rate))?;
            let rate = lua::min(rate, 100.0);
            ctx.set_stat(db.actor, stats.guard_rate, rate)?;
            if rate > 0.0 {
                any = true;
                ctx.set_flag(db.actor, OutStat::EhpSectionAnySpecificTypes, true)?;
                ctx.set_flag(db.actor, OutStat::OnlySharedGuard, false)?;
                let absorb = db.val(ctx, &names.guard_limit)?;
                ctx.set_stat(db.actor, stats.guard_absorb, absorb)?;
            }
        }
        ctx.set_flag(db.actor, OutStat::AnyGuard, any)
    }

    fn aegis(&self, ctx: &mut StageCtx<'_>, db: Db) -> Result<(), CalcError> {
        let shared = db.max(ctx, "AegisValue")?.unwrap_or(0.0);
        let elemental = db.max(ctx, "ElementalAegisValue")?.unwrap_or(0.0);
        ctx.set_stat(db.actor, OutStat::SharedAegis, shared)?;
        ctx.set_stat(db.actor, OutStat::SharedElementalAegis, elemental)?;
        let mut any = shared > 0.0;
        if elemental > 0.0 {
            ctx.set_flag(db.actor, OutStat::EhpSectionAnySpecificTypes, true)?;
            any = true;
        }
        for (kind, names) in self.names.iter() {
            let stats = type_stats(kind);
            let value = db.max_name(ctx, &names.aegis)?.unwrap_or(0.0);
            let aegis = if value > 0.0 {
                ctx.set_flag(db.actor, OutStat::EhpSectionAnySpecificTypes, true)?;
                any = true;
                value
            } else {
                0.0
            };
            ctx.set_stat(db.actor, stats.aegis, aegis)?;
            if let Some(display) = stats.aegis_display {
                ctx.set_stat(db.actor, display, aegis + elemental)?;
            }
        }
        ctx.set_flag(db.actor, OutStat::AnyAegis, any)
    }
}

fn allies(ctx: &mut StageCtx<'_>, db: Db) -> Result<(), CalcError> {
    let frost_life = db.sum(ctx, ModKind::Base, "FrostGlobeHealth")?;
    let frost_mitigation = db.sum(ctx, ModKind::Base, "FrostGlobeDamageMitigation")?;
    ctx.set_stat(db.actor, OutStat::FrostShieldLife, frost_life)?;
    ctx.set_stat(
        db.actor,
        OutStat::FrostShieldDamageMitigation,
        frost_mitigation,
    )?;
    let spectres = db.sum(ctx, ModKind::Base, "TakenFromSpectresBeforeYou")?;
    ctx.set_stat(db.actor, OutStat::SpectreAllyDamageMitigation, spectres)?;
    if spectres != 0.0 {
        let life = override_or_sum(ctx, db, "TotalSpectreLife")?;
        ctx.set_stat(db.actor, OutStat::TotalSpectreLife, life)?;
    }
    let totems = ally(
        ctx,
        db,
        0.0,
        (
            "TakenFromTotemsBeforeYou",
            OutStat::TotemAllyDamageMitigation,
        ),
        ("TotalTotemLife", OutStat::TotalTotemLife),
    )?;
    ally(
        ctx,
        db,
        totems,
        (
            "takenFromVaalRejuvenationTotemsBeforeYou",
            OutStat::VaalRejuvenationTotemAllyDamageMitigation,
        ),
        (
            "TotalVaalRejuvenationTotemLife",
            OutStat::TotalVaalRejuvenationTotemLife,
        ),
    )?;
    ally(
        ctx,
        db,
        0.0,
        (
            "takenFromRadianceSentinelBeforeYou",
            OutStat::RadianceSentinelAllyDamageMitigation,
        ),
        (
            "TotalRadianceSentinelLife",
            OutStat::TotalRadianceSentinelLife,
        ),
    )?;
    let companion = db.sum(ctx, ModKind::Base, "TakenFromCompanionBeforeYou")?;
    let deflected = db.sum(
        ctx,
        ModKind::Base,
        "TakenFromCompanionBeforeYouFromDeflected",
    )?;
    let deflect_chance = db.written(ctx, OutStat::DeflectChance)?;
    let companion = companion + deflected * deflect_chance / 100.0;
    ctx.set_stat(db.actor, OutStat::CompanionAllyDamageMitigation, companion)?;
    if companion != 0.0 {
        let life = override_or_sum(ctx, db, "TotalCompanionLife")?;
        ctx.set_stat(db.actor, OutStat::TotalCompanionLife, life)?;
    }
    let mut soul_link = db.sum(ctx, ModKind::Base, "TakenFromParentESBeforeYou")?;
    if soul_link == 0.0 {
        soul_link = db.sum(ctx, ModKind::Base, "TakenFromPartyMemberESBeforeYou")?;
        if soul_link != 0.0 {
            ctx.diagnose(DiagnosticKind::Unsupported { mechanic: "party" })?;
        }
    }
    ctx.set_stat(db.actor, OutStat::SoulLinkMitigation, soul_link)?;
    if soul_link != 0.0 {
        ctx.set_stat(db.actor, OutStat::AlliedEnergyShield, 0.0)?;
    }
    Ok(())
}

/// Writes an ally's share, its mod's sum plus `base`, and its life while the share is not
/// `base`; returns the share.
#[expect(
    clippy::float_cmp,
    reason = "PoB compares the share with its base exactly"
)]
fn ally(
    ctx: &mut StageCtx<'_>,
    db: Db,
    base: f64,
    (share, share_stat): (&str, OutStat),
    (life, life_stat): (&str, OutStat),
) -> Result<f64, CalcError> {
    let mitigation = db.sum(ctx, ModKind::Base, share)? + base;
    ctx.set_stat(db.actor, share_stat, mitigation)?;
    if mitigation != base {
        let life = db.sum(ctx, ModKind::Base, life)?;
        ctx.set_stat(db.actor, life_stat, life)?;
    }
    Ok(mitigation)
}

fn override_or_sum(ctx: &mut StageCtx<'_>, db: Db, name: &'static str) -> Result<f64, CalcError> {
    match db.override_number(ctx, name)? {
        Some(value) => Ok(value),
        None => db.sum(ctx, ModKind::Base, name),
    }
}

fn total_pools(
    ctx: &mut StageCtx<'_>,
    db: Db,
    bypass: &Bypass,
    mana: &Mana,
) -> Result<(), CalcError> {
    let ward = if db.sum(ctx, ModKind::Base, "WardBypass")? == 0.0 {
        db.written(ctx, OutStat::Ward)?
    } else {
        0.0
    };
    let energy_shield = db.written(ctx, OutStat::EnergyShieldRecoveryCap)?;
    let eternal = db.flag(ctx, "EternalLife")?;
    let chaos_not_double = db.flag(ctx, "ChaosNotDoubleESDamage")?;
    for (kind, pools) in mana.by_type.iter() {
        let stats = type_stats(kind);
        let es_bypass = bypass.by_type[kind] / 100.0;
        let multiplier = if kind == DamageType::Chaos && !chaos_not_double {
            2.0
        } else {
            1.0
        };
        let (mut pool, mut hit_pool) = (pools.pool, pools.hit_pool);
        if eternal {
            pool += energy_shield / (1.0 - es_bypass) / multiplier;
            hit_pool += energy_shield / (1.0 - es_bypass) / multiplier;
        } else if es_bypass < 1.0 {
            if es_bypass > 0.0 {
                let protected = energy_shield / (1.0 - es_bypass) * es_bypass / multiplier;
                pool = behind(pool, protected, es_bypass);
                hit_pool = behind(hit_pool, protected, es_bypass);
            } else {
                pool += energy_shield / multiplier;
                hit_pool += energy_shield / multiplier;
            }
        }
        ctx.set_stat(db.actor, stats.total_pool, pool + ward)?;
        ctx.set_stat(db.actor, stats.total_hit_pool, hit_pool)?;
    }
    Ok(())
}
