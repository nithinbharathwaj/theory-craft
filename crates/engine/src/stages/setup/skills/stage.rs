//! Stage 10, `setup.skills`: the virtuous mote multipliers and the skill diagnostics.

// Behaviour reference: src/Modules/CalcSetup.lua calcs.initEnv (lines 2666-2669) @ 868135ae

use tc_core::model::VarId;

use crate::stages::setup::Setup;
use crate::{CalcError, DiagnosticKind, InvocationId, OutFamily, Stage, StageCtx, StageId};

/// Sets the actor's `StrengthMoteSkillCount`, `DexterityMoteSkillCount` and
/// `IntelligenceMoteSkillCount` multipliers, and reports each skill mechanic the build uses that
/// the engine does not model.
#[derive(Debug)]
pub(in crate::stages::setup) struct SkillsStage<'d> {
    /// The resolved setup, whose skill setup the stage reads.
    pub(in crate::stages::setup) setup: &'d Setup<'d>,
}

impl Stage for SkillsStage<'_> {
    fn id(&self) -> StageId {
        StageId::new("setup.skills")
    }

    fn writes(&self) -> &'static [OutFamily] {
        &[]
    }

    fn run(&self, ctx: &mut StageCtx<'_>, invocation: &InvocationId) -> Result<(), CalcError> {
        let skills = self.setup.skills();
        let motes = skills.motes();
        for (name, count) in [
            ("StrengthMoteSkillCount", motes.strength),
            ("DexterityMoteSkillCount", motes.dexterity),
            ("IntelligenceMoteSkillCount", motes.intelligence),
        ] {
            ctx.set_multiplier(invocation.actor, VarId::from_pob(name), count)?;
        }
        for &mechanic in skills.unsupported() {
            ctx.diagnose(DiagnosticKind::Unsupported { mechanic })?;
        }
        Ok(())
    }
}
