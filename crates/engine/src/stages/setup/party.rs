// Behaviour reference: src/Modules/CalcSetup.lua calcs.initEnv (lines 1052-1053) @ 868135ae

use tc_build::Party;

use crate::party::{EnemyList, FlagNames};
use crate::{CalcError, DiagnosticKind, InvocationId, OutFamily, Stage, StageCtx, StageId};

#[derive(Debug)]
pub(super) struct PartyStage<'d> {
    pub(super) party: &'d Party,
    pub(super) flags: FlagNames<'d>,
}

impl Stage for PartyStage<'_> {
    fn id(&self) -> StageId {
        StageId::new("setup.party")
    }

    fn writes(&self) -> &'static [OutFamily] {
        &[]
    }

    fn run(&self, ctx: &mut StageCtx<'_>, invocation: &InvocationId) -> Result<(), CalcError> {
        let bytes = self.party.imports.iter().map(|i| i.text.len());
        ctx.charge_iter(bytes.fold(0, usize::saturating_add))?;
        let list = match EnemyList::read(self.party, self.flags) {
            Ok(list) => list,
            Err(_) => {
                let mechanic = "party.unreadable";
                return ctx.diagnose(DiagnosticKind::Unsupported { mechanic });
            }
        };
        if list.untyped {
            ctx.diagnose(DiagnosticKind::Unsupported {
                mechanic: "party.mod_text",
            })?;
        }
        ctx.charge_iter(list.mods.len())?;
        for modifier in list.mods {
            ctx.add_mod(invocation.actor, modifier)?;
        }
        Ok(())
    }
}
