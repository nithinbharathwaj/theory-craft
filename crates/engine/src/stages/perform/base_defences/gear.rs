//! What the equipped armour pieces give of each defence: PoB's `Gear:<defence>` outputs.

// Behaviour reference: CalcDefence.lua calcs.defence § Primary defences, the slot loop
// (lines 1211-1305) @ 868135ae

use tc_core::model::ModKind;

use super::super::db::Db;
use super::Defences;
use crate::{Armour, ArmourSlot, CalcError, StageCtx};

/// Every mod name the totals read.
pub(super) const READS: [&str; 6] = [
    "DoubleBodyArmourDefence",
    "ConvertArmourESToLife",
    "Unbreakable",
    "IronReflexes",
    "ConvertBodyArmourArmourEvasionToWard",
    "BodyArmourArmourEvasionToWardPercent",
];

/// The sum, in slot order, of each defence the pieces have above 0. A body armour's defences
/// are doubled under `DoubleBodyArmourDefence`, its armour again under `Unbreakable` and its
/// evasion again under `Unbreakable` with `IronReflexes`; `ConvertBodyArmourArmourEvasionToWard`
/// takes its share off the body armour's armour and evasion. Energy shield counts only under
/// `EnergyShieldToWard` or without `ConvertArmourESToLife`. These change the totals only, not
/// the defences.
pub(super) fn totals(
    ctx: &mut StageCtx<'_>,
    db: Db,
    armour: &Armour,
) -> Result<Defences, CalcError> {
    let mut totals = Defences::default();
    ctx.charge_iter(ArmourSlot::ALL.len())?;
    for (slot, piece) in armour.iter() {
        let body = slot == ArmourSlot::BodyArmour;
        let doubled = |ctx: &mut StageCtx<'_>, value: f64| -> Result<f64, CalcError> {
            Ok(if body && db.flag(ctx, "DoubleBodyArmourDefence")? {
                value * 2.0
            } else {
                value
            })
        };
        if piece.ward > 0.0 {
            totals.ward += doubled(ctx, piece.ward)?;
        }
        if piece.energy_shield > 0.0 {
            let energy_shield = doubled(ctx, piece.energy_shield)?;
            if db.flag(ctx, "EnergyShieldToWard")? || !db.flag(ctx, "ConvertArmourESToLife")? {
                totals.energy_shield += energy_shield;
            }
        }
        if piece.armour > 0.0 {
            let mut armour = doubled(ctx, piece.armour)?;
            if body && db.flag(ctx, "Unbreakable")? {
                armour *= 2.0;
            }
            totals.armour += less_ward_share(ctx, db, slot, armour)?;
        }
        if piece.evasion > 0.0 {
            let mut evasion = doubled(ctx, piece.evasion)?;
            if body && db.flag(ctx, "Unbreakable")? && db.flag(ctx, "IronReflexes")? {
                evasion *= 2.0;
            }
            totals.evasion += less_ward_share(ctx, db, slot, evasion)?;
        }
    }
    Ok(totals)
}

/// A body armour's armour or evasion `value`, less the share
/// `ConvertBodyArmourArmourEvasionToWard` takes; any other slot's as it is.
fn less_ward_share(
    ctx: &mut StageCtx<'_>,
    db: Db,
    slot: ArmourSlot,
    value: f64,
) -> Result<f64, CalcError> {
    if slot != ArmourSlot::BodyArmour || !db.flag(ctx, "ConvertBodyArmourArmourEvasionToWard")? {
        return Ok(value);
    }
    let percent = db.sum(ctx, ModKind::Base, "BodyArmourArmourEvasionToWardPercent")?;
    Ok(value * (1.0 - percent / 100.0))
}
