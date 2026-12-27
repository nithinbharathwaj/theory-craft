//! The chances loop C sets before the ailment chances, `offence.secondary_chances`: the legacy
//! effects' and knockback's.

// Behaviour reference: Modules/CalcOffence.lua calcs.offence § legacy PoE1 ailments (lines
// 5332-5338), knockback (lines 5875-5881) @ 868135ae

use tc_core::model::ModName;

use super::names;
use crate::stages::offence::mods::Mods;
use crate::{CalcError, HandStat, InvocationId, OffenceAt, OutFamily, Stage, StageCtx, StageId};

const ID: StageId = StageId::new("offence.secondary_chances");

/// The chances of the effects PoE1 had, which PoB sets to 0.
const LEGACY: [HandStat; 6] = [
    HandStat::ImpaleChance,
    HandStat::ImpaleChanceOnCrit,
    HandStat::ScorchChance,
    HandStat::BrittleChance,
    HandStat::SappedChance,
    HandStat::ChaosPoisonChance,
];

/// The step of each pass before the ailment chances. It queries knockback before the bleed and
/// poison chances set the pass cfg's `CriticalStrike`.
#[derive(Debug)]
pub struct SecondaryChances {
    knockback: [ModName; 1],
}

impl SecondaryChances {
    /// The stage.
    #[must_use]
    pub fn new() -> Self {
        Self {
            knockback: names(["Knockback"]),
        }
    }
}

impl Default for SecondaryChances {
    fn default() -> Self {
        Self::new()
    }
}

impl Stage for SecondaryChances {
    fn id(&self) -> StageId {
        ID
    }

    fn writes(&self) -> &'static [OutFamily] {
        &[OutFamily::Offence, OutFamily::HandOffence]
    }

    fn run(&self, ctx: &mut StageCtx<'_>, invocation: &InvocationId) -> Result<(), CalcError> {
        let at = OffenceAt::of(invocation)?;
        for stat in LEGACY {
            ctx.set_pass_stat(&at, stat, 0.0)?;
        }
        let mods = Mods::skill(ctx, &at.skill)?;
        let knockback = if mods.flag(ctx, at.cfg(), &self.knockback)? {
            100.0
        } else {
            0.0
        };
        ctx.set_pass_stat(&at, HandStat::KnockbackChanceOnHit, knockback)?;
        ctx.set_pass_stat(&at, HandStat::KnockbackChanceOnCrit, knockback)
    }
}
