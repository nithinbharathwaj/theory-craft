//! The armour-item stage, `defence.armour_items`: how much of each defence each equipped armour
//! piece and all of them have, which `PerStat` tags read ("per 100 Armour on Equipped Armour
//! Items", "per 10 Energy Shield on Equipped Helmet").

// Behaviour reference: CalcDefence.lua calcs.defence § Armour defence types for conditionals
// (lines 803-856) @ 868135ae

use tc_core::calc::pob_math::lua;

use super::db::Db;
use super::unmodelled;
use crate::{
    ArmourSlot, CalcError, Defence, InvocationId, OutFamily, OutStat, Stage, StageCtx, StageId,
};

/// The stage's id, which `checkpoint_map.toml` names.
const ID: StageId = StageId::new("defence.armour_items");

/// The flags that double a body armour's defences.
const READS: [&str; 3] = ["DoubleBodyArmourDefence", "Unbreakable", "IronReflexes"];

/// The defences in PoB's order, each with its total over the armour items.
const TOTALS: [(Defence, OutStat); 4] = [
    (Defence::Ward, OutStat::WardOnAllArmourItems),
    (Defence::EnergyShield, OutStat::EnergyShieldOnAllArmourItems),
    (Defence::Armour, OutStat::ArmourOnAllArmourItems),
    (Defence::Evasion, OutStat::EvasionOnAllArmourItems),
];

/// The armour-item stage of one calculation.
#[derive(Clone, Copy, Debug, Default)]
pub struct ArmourItems;

impl Stage for ArmourItems {
    fn id(&self) -> StageId {
        ID
    }

    fn writes(&self) -> &'static [OutFamily] {
        &[OutFamily::ArmourItems]
    }

    /// Per piece in slot order, each defence it has above 0 adds to its total and is written
    /// for the slot, a body armour's with [`body_doubled`]; then the lower of the slot's armour
    /// and evasion. A defence no piece has stays unwritten, as in PoB.
    fn run(&self, ctx: &mut StageCtx<'_>, invocation: &InvocationId) -> Result<(), CalcError> {
        ctx.charge_iter(ArmourSlot::ALL.len())?;
        let db = Db::of(ctx, invocation)?;
        unmodelled::report_reads(ctx, db, &READS)?;
        let armour = *ctx.state().armour(db.actor)?;
        let mut totals = [None::<f64>; 4];
        for (slot, piece) in armour.iter() {
            let mut slot_values = [0.0; 4];
            for (((defence, total_stat), total), slot_value) in
                TOTALS.into_iter().zip(&mut totals).zip(&mut slot_values)
            {
                let value = piece.defence(defence);
                *slot_value = value;
                if value > 0.0 {
                    let sum = total.unwrap_or(0.0) + value;
                    *total = Some(sum);
                    ctx.set_stat(db.actor, total_stat, sum)?;
                    *slot_value = body_doubled(ctx, db, slot, defence, value)?;
                    ctx.set_stat(db.actor, on_slot(defence, slot), *slot_value)?;
                }
            }
            let [_, _, armour, evasion] = slot_values;
            ctx.set_stat(db.actor, lowest_on(slot), lua::min(armour, evasion))?;
        }
        Ok(())
    }
}

/// A body armour's `value` of `defence`, doubled under `DoubleBodyArmourDefence`, its armour
/// doubled again under `Unbreakable` and its evasion under `Unbreakable` with `IronReflexes`;
/// any other slot's as it is.
pub(super) fn body_doubled(
    ctx: &mut StageCtx<'_>,
    db: Db,
    slot: ArmourSlot,
    defence: Defence,
    value: f64,
) -> Result<f64, CalcError> {
    if slot != ArmourSlot::BodyArmour {
        return Ok(value);
    }
    let mut value = value;
    if db.flag(ctx, "DoubleBodyArmourDefence")? {
        value *= 2.0;
    }
    let unbreakable = match defence {
        Defence::Ward | Defence::EnergyShield => false,
        Defence::Armour => db.flag(ctx, "Unbreakable")?,
        Defence::Evasion => db.flag(ctx, "Unbreakable")? && db.flag(ctx, "IronReflexes")?,
    };
    if unbreakable {
        value *= 2.0;
    }
    Ok(value)
}

/// `<defence>On<slot>`.
fn on_slot(defence: Defence, slot: ArmourSlot) -> OutStat {
    use ArmourSlot::{BodyArmour, Boots, Gloves, Helmet, OffHand};
    match (defence, slot) {
        (Defence::Ward, Helmet) => OutStat::WardOnHelmet,
        (Defence::Ward, Gloves) => OutStat::WardOnGloves,
        (Defence::Ward, Boots) => OutStat::WardOnBoots,
        (Defence::Ward, BodyArmour) => OutStat::WardOnBodyArmour,
        (Defence::Ward, OffHand) => OutStat::WardOnWeapon2,
        (Defence::EnergyShield, Helmet) => OutStat::EnergyShieldOnHelmet,
        (Defence::EnergyShield, Gloves) => OutStat::EnergyShieldOnGloves,
        (Defence::EnergyShield, Boots) => OutStat::EnergyShieldOnBoots,
        (Defence::EnergyShield, BodyArmour) => OutStat::EnergyShieldOnBodyArmour,
        (Defence::EnergyShield, OffHand) => OutStat::EnergyShieldOnWeapon2,
        (Defence::Armour, Helmet) => OutStat::ArmourOnHelmet,
        (Defence::Armour, Gloves) => OutStat::ArmourOnGloves,
        (Defence::Armour, Boots) => OutStat::ArmourOnBoots,
        (Defence::Armour, BodyArmour) => OutStat::ArmourOnBodyArmour,
        (Defence::Armour, OffHand) => OutStat::ArmourOnWeapon2,
        (Defence::Evasion, Helmet) => OutStat::EvasionOnHelmet,
        (Defence::Evasion, Gloves) => OutStat::EvasionOnGloves,
        (Defence::Evasion, Boots) => OutStat::EvasionOnBoots,
        (Defence::Evasion, BodyArmour) => OutStat::EvasionOnBodyArmour,
        (Defence::Evasion, OffHand) => OutStat::EvasionOnWeapon2,
    }
}

/// `LowestOfArmourAndEvasionOn<slot>`.
fn lowest_on(slot: ArmourSlot) -> OutStat {
    match slot {
        ArmourSlot::Helmet => OutStat::LowestOfArmourAndEvasionOnHelmet,
        ArmourSlot::Gloves => OutStat::LowestOfArmourAndEvasionOnGloves,
        ArmourSlot::Boots => OutStat::LowestOfArmourAndEvasionOnBoots,
        ArmourSlot::BodyArmour => OutStat::LowestOfArmourAndEvasionOnBodyArmour,
        ArmourSlot::OffHand => OutStat::LowestOfArmourAndEvasionOnWeapon2,
    }
}
