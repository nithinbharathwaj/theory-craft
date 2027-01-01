//! The pool stage, `defence.pools`: an actor's life, mana and spirit, and what reservations
//! leave of them (design note 0004 §6).

// Behaviour reference: CalcDefence.lua calcs.doActorLifeManaSpirit (lines 74-125),
// calcs.doActorLifeManaSpiritReservation (lines 177-345) without skills @ 0ed218c5;
// CalcPerform.lua calcs.perform § the enemy's doActorMisc after the player's pools (line 3611)
// @ 868135ae

use tc_core::calc::pob_math::lua;
use tc_core::calc::pool::{PoolMods, Reservation, positive_or};
use tc_core::model::{ActorLink, ModKind, ModName, VarId};
use tc_data::GameData;

use super::DEFAULT_MAIN_SKILL;
use super::db::Db;
use super::enemy_modifiers;
use super::unmodelled::{self, Reads};
use crate::explain::{Term, TermNames};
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
        report_feedback(ctx, db)?;
        report_conversion(ctx, db)?;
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
        for (pool, maximum) in POOLS.iter().zip(maxima.values) {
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
            let inoculated_life = maxima.inoculated && pool.maximum == OutStat::Life;
            let low_threshold = (!inoculated_life).then_some(threshold);
            reserve(ctx, db, pool, maximum, reservation, low_threshold)?;
        }
        match ctx.state().resolve(db.actor, ActorLink::Enemy) {
            Some(enemy) => enemy_modifiers::apply_again(ctx, enemy),
            None => Ok(()),
        }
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
    minimum: f64,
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

impl Pool {
    /// Whether the pool's maximum reads mods named `name`.
    fn reads_for_maximum(&self, name: &str) -> bool {
        [self.name, self.extra, self.total].contains(&name) || self.converted.contains(&name)
    }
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
        minimum: 1.0,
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
        minimum: 1.0,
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
        minimum: 0.0,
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

/// The mod names behind pool maximum `stat`, as [`maxima`] reads them.
pub(super) fn explained(stat: &str) -> Option<Vec<TermNames>> {
    let pool = POOLS.iter().find(|pool| pool.name == stat)?;
    let term = |term, names: &[&str]| {
        TermNames::new(
            term,
            names.iter().map(|name| ModName::from_pob(name)).collect(),
        )
    };
    Some(vec![
        term(Term::Value, &[pool.name]),
        term(Term::Conversion, &pool.converted),
        term(Term::Extra, &[pool.extra]),
        term(Term::Total, &[pool.total]),
    ])
}

struct Maxima {
    values: [f64; 3],
    inoculated: bool,
}

/// `doActorLifeManaSpirit`: each pool's maximum, its override replacing the arithmetic, written
/// before the next pool is read, so a `PerStat` tag of a later pool reads it; then life before
/// Chaos Inoculation, the keystone's life of 1 and full life, and the lower of life and mana.
/// Chaos Inoculation ignores a life override, though the override flag still records it.
fn maxima(ctx: &mut StageCtx<'_>, db: Db) -> Result<Maxima, CalcError> {
    let inoculated = db.flag(ctx, "ChaosInoculation")?;
    if inoculated {
        ctx.set_flag(db.actor, OutStat::ChaosInoculation, true)?;
    }
    let mut values = [0.0; 3];
    for (pool, slot) in POOLS.iter().zip(&mut values) {
        let mods = PoolMods {
            base: db.sum(ctx, ModKind::Base, pool.name)?,
            extra: db.sum(ctx, ModKind::Base, pool.extra)?,
            total: db.sum(ctx, ModKind::Base, pool.total)?,
            scaler: db.scaler(ctx, pool.name)?,
            converted: db.sum_names(ctx, ModKind::Base, &pool.converted.map(ModName::from_pob))?,
        };
        let overridden = db.override_output(ctx, pool.name)?;
        ctx.set_flag(db.actor, pool.has_override, overridden.is_some())?;
        let applied = overridden.filter(|_| !(inoculated && pool.maximum == OutStat::Life));
        *slot = applied.unwrap_or_else(|| mods.maximum(pool.minimum));
        ctx.set_stat(db.actor, pool.maximum, *slot)?;
    }
    let [life, mana, _] = &mut values;
    ctx.set_stat(db.actor, OutStat::LifeBeforeChaosInoculation, *life)?;
    if inoculated {
        *life = 1.0;
        ctx.set_stat(db.actor, OutStat::Life, *life)?;
        ctx.set_condition(db.actor, VarId::FULL_LIFE, true)?;
    }
    let lowest = lua::min(*life, *mana);
    ctx.set_stat(db.actor, OutStat::LowestOfMaximumLifeAndMaximumMana, lowest)?;
    Ok(Maxima { values, inoculated })
}

/// The reservation outputs of `pool`, and its `Low<pool>` condition when what is left is at most
/// the pool's low percentage (`Low<pool>Percentage` when above 0, else `threshold`); a pool
/// without a threshold is never low. A `GrantReserved<pool>AsAura` mod is reported unsupported.
fn reserve(
    ctx: &mut StageCtx<'_>,
    db: Db,
    pool: &Pool,
    maximum: f64,
    reservation: Reservation,
    threshold: Option<f64>,
) -> Result<(), CalcError> {
    let reserved = reservation.of(maximum);
    ctx.set_stat(db.actor, pool.reserved, reserved.reserved())?;
    ctx.set_stat(db.actor, pool.unreserved, reserved.unreserved())?;
    ctx.set_stat(db.actor, pool.uncancellable, reserved.uncancellable())?;
    ctx.set_stat(db.actor, pool.cancellable, reserved.cancellable())?;
    let low_percentage = db.sum(ctx, ModKind::Base, pool.low_percentage)?;
    if let Some(shares) = reserved.shares() {
        ctx.set_stat(db.actor, pool.reserved_percent, shares.reserved)?;
        ctx.set_stat(db.actor, pool.unreserved_percent, shares.unreserved)?;
        let low = threshold.is_some_and(|t| reserved.is_low(positive_or(low_percentage, t)));
        if low {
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

/// The conditions the stage itself sets.
const OWN_CONDITIONS: [&str; 4] = ["FullLife", "LowLife", "LowMana", "LowSpirit"];

/// Reports `defence.pool_feedback` unsupported when a mod the stage reads has a tag that reads a
/// condition the stage sets, or an output that no step before the stage writes: anything but the
/// attributes', the empty charm slots, the armour items', the unmodelled steps' (reported apart) and the maximum of a
/// pool before the mod's own (a Mana mod reading `Life`). PoB evaluates the
/// pools four times, interleaved with `calcs.defence`, so such a read sees an earlier call's or a
/// later stage's value, which one evaluation does not reproduce.
fn report_feedback(ctx: &mut StageCtx<'_>, db: Db) -> Result<(), CalcError> {
    let condition = |name: &str| OWN_CONDITIONS.contains(&name);
    let multiplier = |_: &str| false;
    let allowed = |earlier: usize| {
        move |name: &str| {
            let earlier_pool = POOLS
                .iter()
                .take(earlier)
                .any(|pool| pool.maximum.pob_name() == name);
            let before = OutStat::from_pob(name).is_some_and(|stat| {
                matches!(
                    stat.family(),
                    OutFamily::Attributes
                        | OutFamily::Charms
                        | OutFamily::Charges
                        | OutFamily::Warcry
                        | OutFamily::MiscBuffs
                        | OutFamily::ArmourItems
                )
            });
            !earlier_pool && !before && !unmodelled::is_output(name)
        }
    };
    let none_earlier = allowed(0);
    let by_pool = [allowed(0), allowed(1), allowed(2)];
    let reads = |name: &'static str| {
        let output: &dyn Fn(&str) -> bool = POOLS
            .iter()
            .zip(&by_pool)
            .find(|(pool, _)| pool.reads_for_maximum(name))
            .map_or(&none_earlier, |(_, output)| output);
        Reads {
            condition: &condition,
            multiplier: &multiplier,
            output,
        }
    };
    if unmodelled::any_read(ctx, db, &READS, reads)? {
        let mechanic = "defence.pool_feedback";
        ctx.diagnose(DiagnosticKind::Unsupported { mechanic })?;
    }
    Ok(())
}

/// The mods `calcs.defence` adds again before PoB's last pool evaluation: each pool total, and
/// what other resources convert to or gain as life or mana.
const READDED: [&str; 22] = [
    "LifeTotal",
    "ManaTotal",
    "ArmourConvertToLife",
    "ArmourGainAsLife",
    "EvasionConvertToLife",
    "EvasionGainAsLife",
    "EnergyShieldConvertToLife",
    "EnergyShieldGainAsLife",
    "ManaConvertToLife",
    "ManaGainAsLife",
    "WardConvertToLife",
    "WardGainAsLife",
    "ArmourConvertToMana",
    "ArmourGainAsMana",
    "EvasionConvertToMana",
    "EvasionGainAsMana",
    "EnergyShieldConvertToMana",
    "EnergyShieldGainAsMana",
    "LifeConvertToMana",
    "LifeGainAsMana",
    "WardConvertToMana",
    "WardGainAsMana",
];

/// Reports `defence.pool_conversion` unsupported when the actor has a `BASE` mod of [`READDED`]:
/// `calcs.defence`'s resource conversion adds `<pool>Total` again, and the converted bases as
/// `Extra<pool>`, before PoB's last pool evaluation.
fn report_conversion(ctx: &mut StageCtx<'_>, db: Db) -> Result<(), CalcError> {
    for name in READDED {
        if db.has_mod(ctx, ModKind::Base, name)? {
            let mechanic = "defence.pool_conversion";
            return ctx.diagnose(DiagnosticKind::Unsupported { mechanic });
        }
    }
    Ok(())
}
