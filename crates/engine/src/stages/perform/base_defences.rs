//! The base-defence stage, `defence.base_defences`: armour, evasion, energy shield and ward,
//! after the conversions between them and life and mana (design note 0004 §7).

// Behaviour reference: CalcDefence.lua calcs.defence § the resistance-scaled defences
// (lines 1136-1198), § Primary defences (lines 1199-1490) @ 868135ae

pub(super) mod conversion;
mod gear;

use tc_core::calc::pob_math::{helpers, lua};
use tc_core::model::{ModKind, ModName};
use tc_moddb::QueryCfg;

use self::conversion::Resource;
use super::db::Db;
use super::unmodelled;
use crate::stages::setup::new_mod::NewMod;
use crate::{
    Armour, ArmourSlot, CalcError, Defence, DiagnosticKind, InvocationId, OutFamily, OutStat,
    Stage, StageCtx, StageId,
};

/// The stage's id, which `checkpoint_map.toml` names.
const ID: StageId = StageId::new("defence.base_defences");

/// Flags that turn other stats' increases into energy shield recharge or mana regeneration
/// increases, which the stage does not model (`defence.recharge_conversion`).
const RECHARGE_CONVERSIONS: [&str; 4] = [
    "ArmourAppliesToEnergyShieldRecharge",
    "MovementSpeedAppliesToEnergyShieldRecharge",
    "ManaRegenAppliesToEnergyShieldRecharge",
    "LifeRegenAppliesToManaRegen",
];

/// The flags that increase a stat by a resistance, in PoB's order: the flag, the increased
/// stat, and the resistance output whose value the increase is.
const RESIST_SCALED: [(&str, &str, OutStat); 9] = [
    (
        "EnergyShieldIncreasedByOvercappedColdRes",
        "EnergyShield",
        OutStat::ColdResistOverCap,
    ),
    (
        "EnergyShieldIncreasedByUncappedColdRes",
        "EnergyShield",
        OutStat::ColdResistTotal,
    ),
    (
        "ArmourIncreasedByUncappedFireRes",
        "Armour",
        OutStat::FireResistTotal,
    ),
    (
        "ArmourIncreasedByOvercappedFireRes",
        "Armour",
        OutStat::FireResistOverCap,
    ),
    (
        "EvasionRatingIncreasedByUncappedColdRes",
        "Evasion",
        OutStat::ColdResistTotal,
    ),
    (
        "EvasionRatingIncreasedByUncappedLightningRes",
        "Evasion",
        OutStat::LightningResistTotal,
    ),
    (
        "EvasionRatingIncreasedByOvercappedColdRes",
        "Evasion",
        OutStat::ColdResistOverCap,
    ),
    (
        "EvasionRatingIncreasedByOvercappedLightningRes",
        "Evasion",
        OutStat::LightningResistOverCap,
    ),
    (
        "AilmentThresholdIncreasedByUncappedChaosRes",
        "AilmentThreshold",
        OutStat::ChaosResistTotal,
    ),
];

/// The evasion ratings scaled from the evasion rating, each by its own modifier.
const EVASIONS: [(&str, OutStat); 4] = [
    ("MeleeEvasion", OutStat::MeleeEvasion),
    ("ProjectileEvasion", OutStat::ProjectileEvasion),
    ("SpellEvasion", OutStat::SpellEvasion),
    ("SpellProjectileEvasion", OutStat::SpellProjectileEvasion),
];

/// Every other mod name the stage reads, besides the conversion's.
const READS: [&str; 9] = [
    "EnergyShieldToWard",
    "CannotHaveES",
    "ArmourDefense",
    "ArmourESRecoveryCap",
    "EvasionESRecoveryCap",
    "MeleeEvasion",
    "ProjectileEvasion",
    "SpellEvasion",
    "SpellProjectileEvasion",
];

/// The base-defence stage of one calculation.
#[derive(Debug)]
pub struct BaseDefences {
    resources: [Resource; 6],
    /// Every mod name the stage reads, which [`unmodelled::report_reads`] checks.
    reads: Box<[&'static str]>,
}

impl BaseDefences {
    /// The stage.
    #[must_use]
    pub fn new() -> Self {
        let resources = Resource::all();
        let flags = RESIST_SCALED.iter().map(|&(flag, ..)| flag);
        let conversion = unmodelled::stat_names(resources.iter().flat_map(Resource::names));
        let reads = RECHARGE_CONVERSIONS
            .into_iter()
            .chain(flags)
            .chain(READS)
            .chain(gear::READS)
            .chain(conversion.iter().copied());
        Self {
            reads: reads.collect(),
            resources,
        }
    }
}

impl Default for BaseDefences {
    fn default() -> Self {
        Self::new()
    }
}

impl Stage for BaseDefences {
    fn id(&self) -> StageId {
        ID
    }

    fn writes(&self) -> &'static [OutFamily] {
        &[OutFamily::Defences]
    }

    fn run(&self, ctx: &mut StageCtx<'_>, invocation: &InvocationId) -> Result<(), CalcError> {
        ctx.charge_iter(RECHARGE_CONVERSIONS.len() + RESIST_SCALED.len())?;
        let db = Db::of(ctx, invocation)?;
        unmodelled::report_reads(ctx, db, &self.reads)?;
        for flag in RECHARGE_CONVERSIONS {
            if db.flag(ctx, flag)? {
                ctx.diagnose(DiagnosticKind::Unsupported {
                    mechanic: "defence.recharge_conversion",
                })?;
                break;
            }
        }
        for (flag, stat, by) in RESIST_SCALED {
            if db.flag(ctx, flag)? {
                increase_by_resistance(ctx, db, flag, stat, by)?;
            }
        }
        if db.flag(ctx, "EnergyShieldToWard")? {
            ctx.diagnose(DiagnosticKind::Unsupported {
                mechanic: "defence.energy_shield_to_ward",
            })?;
        }
        let armour = *ctx.state().armour(db.actor)?;
        let gear = gear::totals(ctx, db, &armour)?;
        let totals = conversion::convert(ctx, db, &self.resources, &armour)?;
        let defences = Defences::scale(ctx, db, &self.resources, &totals, &armour)?;
        if conversion::add_pool_mods(ctx, db, &self.resources, &totals)? {
            ctx.diagnose(DiagnosticKind::Unsupported {
                mechanic: "defence.pool_conversion",
            })?;
        }
        defences.finish(ctx, db, gear)
    }
}

/// An `INC` mod of `stat` by the resistance output `by`, from the source of the first `flag`
/// mod.
fn increase_by_resistance(
    ctx: &mut StageCtx<'_>,
    db: Db,
    flag: &str,
    stat: &str,
    by: OutStat,
) -> Result<(), CalcError> {
    let Some(source) = db.first_source(ctx, ModKind::Flag, flag)? else {
        return Ok(());
    };
    let value = ctx
        .state()
        .stats(db.actor)?
        .get(by)
        .ok_or(CalcError::NotANumber {
            stage: ID,
            stat: by.pob_name(),
        })?;
    let mut modifier = NewMod::new(stat, ModKind::Inc, value).build();
    modifier.source = source;
    ctx.add_mod(db.actor, modifier)
}

/// A value of each of the four defences: once scaled, before rounding, or the gear totals.
#[derive(Clone, Copy, Debug, Default)]
struct Defences {
    armour: f64,
    evasion: f64,
    energy_shield: f64,
    ward: f64,
}

impl Defences {
    /// Each defence's output: each equipped armour slot's base times the increases and more
    /// multipliers that apply to the slot, then its global base times its own, plus its
    /// `…Total` base, written in PoB's order so that a later defence's mods read the earlier.
    fn scale(
        ctx: &mut StageCtx<'_>,
        db: Db,
        resources: &[Resource; 6],
        totals: &conversion::Totals,
        armour: &Armour,
    ) -> Result<Self, CalcError> {
        let mut scaled = Self::default();
        for (resource, total) in resources.iter().zip(totals.iter()) {
            let Some(defence) = resource.defence() else {
                continue;
            };
            let mut value = 0.0;
            for (slot, base) in ArmourSlot::ALL.into_iter().zip(total.slots) {
                if armour.get(slot).is_some() {
                    let mut cfg = QueryCfg::table();
                    cfg.skill.slot_name = Some(slot.name().into());
                    let scaler = db.scaler_cfg(ctx, &cfg, resource.mods())?;
                    value += scaler.apply_left_to_right(base);
                }
            }
            let scaler = db.scaler_names(ctx, resource.mods())?;
            let value = value + scaler.apply_left_to_right(total.global) + total.total;
            ctx.set_stat(db.actor, defence.output(), value)?;
            *scaled.of_mut(defence) = value;
        }
        Ok(scaled)
    }

    fn of_mut(&mut self, defence: Defence) -> &mut f64 {
        match defence {
            Defence::Armour => &mut self.armour,
            Defence::Evasion => &mut self.evasion,
            Defence::EnergyShield => &mut self.energy_shield,
            Defence::Ward => &mut self.ward,
        }
    }

    /// The rounded defences, the evasion ratings derived from evasion, armour's defence
    /// bonus, the `gear` totals and the energy shield recovery cap, in PoB's order.
    fn finish(self, ctx: &mut StageCtx<'_>, db: Db, gear: Self) -> Result<(), CalcError> {
        let actor = db.actor;
        let floored = |value: f64| lua::max(helpers::round(value), 0.0);
        let maximum = match db.override_output(ctx, "EnergyShield")? {
            Some(maximum) => maximum,
            None => floored(self.energy_shield),
        };
        ctx.set_stat(actor, OutStat::MaximumEnergyShield, maximum)?;
        let energy_shield = if db.flag(ctx, "CannotHaveES")? {
            0.0
        } else {
            maximum
        };
        ctx.set_stat(actor, OutStat::EnergyShield, energy_shield)?;
        let armour = floored(self.armour);
        ctx.set_stat(actor, OutStat::Armour, armour)?;
        let armour_defense = db.max(ctx, "ArmourDefense")?.unwrap_or(0.0) / 100.0;
        ctx.set_stat(actor, OutStat::ArmourDefense, armour_defense)?;
        if armour_defense > 0.0 {
            let raw = (1.0 + armour_defense) * 100.0;
            ctx.set_stat(actor, OutStat::RawArmourDefense, raw)?;
        }
        let evasion = floored(self.evasion);
        ctx.set_stat(actor, OutStat::Evasion, evasion)?;
        for (name, stat) in EVASIONS {
            let names = [ModName::from_pob(name)];
            let scaler = db.scaler_names(ctx, &names)?;
            ctx.set_stat(actor, stat, floored(scaler.apply(evasion)))?;
        }
        let lowest = lua::min(armour, evasion);
        ctx.set_stat(actor, OutStat::LowestOfArmourAndEvasion, lowest)?;
        ctx.set_stat(actor, OutStat::Ward, floored(self.ward))?;
        for (defence, value) in [
            (Defence::Ward, gear.ward),
            (Defence::EnergyShield, gear.energy_shield),
            (Defence::Armour, gear.armour),
            (Defence::Evasion, gear.evasion),
        ] {
            ctx.set_stat(actor, defence.gear_output(), value)?;
        }
        recovery_cap(ctx, db, armour, evasion, energy_shield)
    }
}

/// `CappingES` and the energy shield recovery cap: with `ArmourESRecoveryCap` or
/// `EvasionESRecoveryCap`, energy shield recovery stops at armour or evasion (the lower of the
/// two under both) when that is below energy shield; otherwise the cap is energy shield.
fn recovery_cap(
    ctx: &mut StageCtx<'_>,
    db: Db,
    armour: f64,
    evasion: f64,
    energy_shield: f64,
) -> Result<(), CalcError> {
    let by_armour = db.flag(ctx, "ArmourESRecoveryCap")?;
    let by_evasion = db.flag(ctx, "EvasionESRecoveryCap")?;
    // PoB (CalcDefence.lua:1480, :1484) also caps under the `conditionLowEnergyShield` config
    // input. Config options other than the defaults are reported as `config.options` by
    // `setup.config`, so that input is never set here and is not modelled.
    let capping = by_armour && armour < energy_shield || by_evasion && evasion < energy_shield;
    let cap = match (capping, by_armour, by_evasion) {
        (false, ..) => energy_shield,
        (true, true, true) => lua::min(armour, evasion),
        (true, true, false) => armour,
        (true, false, _) => evasion,
    };
    if capping {
        ctx.set_flag(db.actor, OutStat::CappingES, true)?;
    }
    ctx.set_stat(db.actor, OutStat::EnergyShieldRecoveryCap, cap)
}
