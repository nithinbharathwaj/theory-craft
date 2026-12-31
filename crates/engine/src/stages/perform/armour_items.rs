//! The armour-item stage, `defence.armour_items`: how much of each defence the equipped armour
//! pieces have, which `PerStat` tags read ("per 100 Armour on Equipped Armour Items").

// Behaviour reference: CalcDefence.lua calcs.defence § Armour defence types for conditionals
// (lines 803-856) @ 868135ae

use crate::{
    ArmourSlot, CalcError, Defence, InvocationId, OutFamily, OutStat, Stage, StageCtx, StageId,
};

/// The stage's id, which `checkpoint_map.toml` names.
const ID: StageId = StageId::new("defence.armour_items");

/// Each defence with its total over the armour items, in PoB's order.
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

    /// Writes each defence's sum over the pieces that have it above 0, in slot order; a defence
    /// no piece has stays unwritten, as in PoB.
    fn run(&self, ctx: &mut StageCtx<'_>, invocation: &InvocationId) -> Result<(), CalcError> {
        ctx.charge_iter(ArmourSlot::ALL.len())?;
        let actor = invocation.actor;
        let armour = *ctx.state().armour(actor)?;
        for (defence, stat) in TOTALS {
            let values = armour.iter().map(|(_, piece)| piece.defence(defence));
            let total = values
                .filter(|value| *value > 0.0)
                .fold(None, |total: Option<f64>, value| {
                    Some(total.unwrap_or(0.0) + value)
                });
            if let Some(total) = total {
                ctx.set_stat(actor, stat, total)?;
            }
        }
        Ok(())
    }
}
