//! The pool stage, `defence.pools`: an actor's life, mana and spirit, and what reservations
//! leave of them (design note 0004 §6).

// Behaviour reference: CalcDefence.lua calcs.doActorLifeManaSpirit (lines 74-125),
// calcs.doActorLifeManaSpiritReservation (lines 177-345) without skills @ 0ed218c5

use tc_core::calc::pob_math::lua;
use tc_core::calc::pool::{PoolMods, Reservation, positive_or};
use tc_core::model::{ModKind, ModName, VarId};
use tc_data::GameData;

use super::DEFAULT_MAIN_SKILL;
use super::db::Db;
use super::unmodelled;
use crate::stages::setup::tables::Tables;
use crate::{
    CalcError, DiagnosticKind, InvocationId, OutFamily, OutStat, Stage, StageCtx, StageId,
};

/// The stage's id, which `checkpoint_map.toml` names.
const ID: StageId = StageId::new("defence.pools");

/// The pool stage of one calculation, reading PoB's `data.misc` from the game data.
#[derive(Debug)]
pub struct Pools<'d> {
    tables: Tables<'d>,
}

impl<'d> Pools<'d> {
    /// The stage, reading the game data's tables.
    #[must_use]
    pub fn new(data: &'d GameData) -> Self {
        Self {
            tables: Tables::new(data),
        }
    }
}

impl Stage for Pools<'_> {
    fn id(&self) -> StageId {
        ID
    }

    fn writes(&self) -> &'static [OutFamily] {
        &[OutFamily::Pools]
    }

    fn run(&self, ctx: &mut StageCtx<'_>, invocation: &InvocationId) -> Result<(), CalcError> {
        let db = Db::of(ctx, invocation)?;
        report_skill_reservation(ctx, db)?;
        unmodelled::report_reads(ctx, db, &READS)?;
        let threshold = self.tables.constant("misc", "LowPoolThreshold")?;
        let low_life = db.sum(ctx, ModKind::Base, "LowLifePercentage")?;
        let full_life = db.sum(ctx, ModKind::Base, "FullLifePercentage")?;
        ctx.set_stat(
            db.actor,
            OutStat::LowLifePercentage,
            100.0 * positive_or(low_life, threshold),
        )?;
        ctx.set_stat(
            db.actor,
            OutStat::FullLifePercentage,
            100.0 * positive_or(full_life, 1.0),
        )?;
        let maxima = maxima(ctx, db)?;
        let extra_life_reserved = db.sum(ctx, ModKind::Base, "ExtraLifeReserved")?;
        for (pool, maximum) in POOLS.iter().zip(maxima) {
            let uncancellable = db.sum(ctx, ModKind::Base, pool.extra_reserved)?;
            let reservation = Reservation {
                flat: 0.0,
                percent: if pool.reserves_extra_percent {
                    extra_life_reserved
                } else {
                    0.0
                },
                uncancellable,
            };
            reserve(ctx, db, pool, maximum, reservation, threshold)?;
        }
        Ok(())
    }
}

/// Every mod name the stage reads.
const READS: [&str; 29] = [
    "LowLifePercentage",
    "FullLifePercentage",
    "ChaosInoculation",
    "ExtraLifeReserved",
    "Life",
    "ExtraLife",
    "LifeTotal",
    "LifeConvertToEnergyShield",
    "LifeConvertToArmour",
    "LifeConvertToEvasion",
    "ExtraManaReserved",
    "LowManaPercentage",
    "GrantReservedLifeAsAura",
    "Mana",
    "ExtraMana",
    "ManaTotal",
    "ManaConvertToEnergyShield",
    "ManaConvertToArmour",
    "ManaConvertToEvasion",
    "GrantReservedManaAsAura",
    "Spirit",
    "ExtraSpirit",
    "SpiritTotal",
    "SpiritConvertToEnergyShield",
    "SpiritConvertToArmour",
    "SpiritConvertToEvasion",
    "ExtraSpiritReserved",
    "LowSpiritPercentage",
    "GrantReservedSpiritAsAura",
];

/// One pool: its mod names, condition and outputs.
struct Pool {
    name: &'static str,
    extra: &'static str,
    total: &'static str,
    converted: [&'static str; 3],
    maximum: OutStat,
    has_override: OutStat,
    /// `Extra<pool>Reserved`: the uncancellable percentage, and also the percentage reserved for
    /// life (PoB counts it as reserved for life only).
    extra_reserved: &'static str,
    reserves_extra_percent: bool,
    low_percentage: &'static str,
    low: &'static str,
    aura: &'static str,
    reserved: OutStat,
    unreserved: OutStat,
    reserved_percent: OutStat,
    unreserved_percent: OutStat,
    cancellable: OutStat,
    uncancellable: OutStat,
}

/// Life, mana and spirit, in PoB's order.
const POOLS: [Pool; 3] = [
    Pool {
        name: "Life",
        extra: "ExtraLife",
        total: "LifeTotal",
        converted: [
            "LifeConvertToEnergyShield",
            "LifeConvertToArmour",
            "LifeConvertToEvasion",
        ],
        maximum: OutStat::Life,
        has_override: OutStat::LifeHasOverride,
        extra_reserved: "ExtraLifeReserved",
        reserves_extra_percent: true,
        low_percentage: "LowLifePercentage",
        low: "LowLife",
        aura: "GrantReservedLifeAsAura",
        reserved: OutStat::LifeReserved,
        unreserved: OutStat::LifeUnreserved,
        reserved_percent: OutStat::LifeReservedPercent,
        unreserved_percent: OutStat::LifeUnreservedPercent,
        cancellable: OutStat::LifeCancellableReservation,
        uncancellable: OutStat::LifeUncancellableReservation,
    },
    Pool {
        name: "Mana",
        extra: "ExtraMana",
        total: "ManaTotal",
        converted: [
            "ManaConvertToEnergyShield",
            "ManaConvertToArmour",
            "ManaConvertToEvasion",
        ],
        maximum: OutStat::Mana,
        has_override: OutStat::ManaHasOverride,
        extra_reserved: "ExtraManaReserved",
        reserves_extra_percent: false,
        low_percentage: "LowManaPercentage",
        low: "LowMana",
        aura: "GrantReservedManaAsAura",
        reserved: OutStat::ManaReserved,
        unreserved: OutStat::ManaUnreserved,
        reserved_percent: OutStat::ManaReservedPercent,
        unreserved_percent: OutStat::ManaUnreservedPercent,
        cancellable: OutStat::ManaCancellableReservation,
        uncancellable: OutStat::ManaUncancellableReservation,
    },
    Pool {
        name: "Spirit",
        extra: "ExtraSpirit",
        total: "SpiritTotal",
        converted: [
            "SpiritConvertToEnergyShield",
            "SpiritConvertToArmour",
            "SpiritConvertToEvasion",
        ],
        maximum: OutStat::Spirit,
        has_override: OutStat::SpiritHasOverride,
        extra_reserved: "ExtraSpiritReserved",
        reserves_extra_percent: false,
        low_percentage: "LowSpiritPercentage",
        low: "LowSpirit",
        aura: "GrantReservedSpiritAsAura",
        reserved: OutStat::SpiritReserved,
        unreserved: OutStat::SpiritUnreserved,
        reserved_percent: OutStat::SpiritReservedPercent,
        unreserved_percent: OutStat::SpiritUnreservedPercent,
        cancellable: OutStat::SpiritCancellableReservation,
        uncancellable: OutStat::SpiritUncancellableReservation,
    },
];

/// `doActorLifeManaSpirit`: each pool's maximum, its override replacing the arithmetic, written
/// before the next pool is read, so a `PerStat` tag of a later pool reads it; then Chaos
/// Inoculation's life of 1 and full life, and the lower of life and mana. Returns the maxima, in
/// [`POOLS`]' order.
fn maxima(ctx: &mut StageCtx<'_>, db: Db) -> Result<[f64; 3], CalcError> {
    let inoculation = db.flag(ctx, "ChaosInoculation")?;
    if inoculation {
        ctx.set_flag(db.actor, OutStat::ChaosInoculation, true)?;
    }
    let mut maxima = [0.0; 3];
    for (pool, slot) in POOLS.iter().zip(&mut maxima) {
        let mods = PoolMods {
            base: db.sum(ctx, ModKind::Base, pool.name)?,
            extra: db.sum(ctx, ModKind::Base, pool.extra)?,
            total: db.sum(ctx, ModKind::Base, pool.total)?,
            scaler: db.scaler(ctx, pool.name)?,
            converted: db.sum_names(ctx, ModKind::Base, &pool.converted.map(ModName::from_pob))?,
        };
        let overridden = db.override_output(ctx, pool.name)?;
        ctx.set_flag(db.actor, pool.has_override, overridden.is_some())?;
        *slot = overridden.unwrap_or_else(|| mods.maximum());
        ctx.set_stat(db.actor, pool.maximum, *slot)?;
    }
    let [life, mana, _] = &mut maxima;
    if inoculation {
        *life = 1.0;
        ctx.set_stat(db.actor, OutStat::Life, *life)?;
        ctx.set_condition(db.actor, VarId::FULL_LIFE, true)?;
    }
    let lowest = lua::min(*life, *mana);
    ctx.set_stat(db.actor, OutStat::LowestOfMaximumLifeAndMaximumMana, lowest)?;
    Ok(maxima)
}

/// The reservation outputs of `pool`, and its `Low<pool>` condition when what is left is at most
/// the pool's low percentage (`Low<pool>Percentage` when above 0, else `threshold`). A
/// `GrantReserved<pool>AsAura` mod is reported unsupported.
fn reserve(
    ctx: &mut StageCtx<'_>,
    db: Db,
    pool: &Pool,
    maximum: f64,
    reservation: Reservation,
    threshold: f64,
) -> Result<(), CalcError> {
    let reserved = reservation.of(maximum);
    ctx.set_stat(db.actor, pool.reserved, reserved.reserved())?;
    ctx.set_stat(db.actor, pool.unreserved, reserved.unreserved())?;
    ctx.set_stat(db.actor, pool.uncancellable, reserved.uncancellable())?;
    ctx.set_stat(db.actor, pool.cancellable, reserved.cancellable())?;
    let low = positive_or(db.sum(ctx, ModKind::Base, pool.low_percentage)?, threshold);
    if let Some(shares) = reserved.shares() {
        ctx.set_stat(db.actor, pool.reserved_percent, shares.reserved)?;
        ctx.set_stat(db.actor, pool.unreserved_percent, shares.unreserved)?;
        if reserved.is_low(low) {
            ctx.set_condition(db.actor, VarId::from_pob(pool.low), true)?;
        }
    }
    if db.has_mod(ctx, ModKind::List, pool.aura)? {
        let mechanic = "defence.reserved_pool_aura";
        ctx.diagnose(DiagnosticKind::Unsupported { mechanic })?;
    }
    Ok(())
}

/// Reports `defence.skill_reservation` unsupported when the actor has a skill other than PoB's
/// default unarmed attack, which reserves nothing: what any other skill reserves comes from its
/// skill data, which skill setup models.
fn report_skill_reservation(ctx: &mut StageCtx<'_>, db: Db) -> Result<(), CalcError> {
    ctx.charge_iter(ctx.state().skills().len())?;
    let reserving = ctx
        .state()
        .skills()
        .iter()
        .any(|skill| skill.actor() == db.actor && skill.id().as_str() != DEFAULT_MAIN_SKILL);
    if reserving {
        let mechanic = "defence.skill_reservation";
        ctx.diagnose(DiagnosticKind::Unsupported { mechanic })?;
    }
    Ok(())
}
