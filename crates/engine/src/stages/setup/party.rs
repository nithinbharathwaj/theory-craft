// Behaviour reference: src/Modules/CalcSetup.lua calcs.initEnv (lines 1052-1053);
// src/Modules/CalcPerform.lua calcs.perform (lines 1429-1430) @ 868135ae

use tc_build::Party;

use crate::party::{EnemyList, FlagNames, PartyMembers, UNREADABLE};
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
        let bytes = bytes.fold(0, usize::saturating_add);
        ctx.charge_iter(bytes)?;
        ctx.reserve_bytes(bytes.saturating_mul(2))?;
        let read = EnemyList::read(self.party, self.flags)
            .and_then(|list| Ok((list, PartyMembers::read(self.party)?)));
        let Ok((list, members)) = read else {
            return ctx.diagnose(UNREADABLE);
        };
        ctx.set_party(members);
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
