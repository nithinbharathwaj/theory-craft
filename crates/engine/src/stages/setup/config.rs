//! Stage 7: the config tab's mods for a new build (design note 0003 §5.3).

// Behaviour reference: src/Classes/ConfigTab.lua ConfigTabClass:BuildModList (lines 1225-1297),
// src/Modules/CalcSetup.lua calcs.initEnv (lines 1054-1055) @ 0ed218c5

mod tab;

pub(in crate::stages) use tab::ConfigTab;

use tc_data::ConfigDefaults;

use super::Setups;
use crate::{
    ActorRef, CalcError, DbLayer, DiagnosticKind, InvocationId, OutFamily, Stage, StageCtx, StageId,
};

/// Adds the default config's mods to the actor, and reports `config.options` once, on the player,
/// when the build's config tab differs from a new build's.
#[derive(Debug)]
pub(super) struct Config<'d> {
    pub(super) setups: &'d Setups<'d>,
    pub(super) defaults: &'d ConfigDefaults,
}

impl Stage for Config<'_> {
    fn id(&self) -> StageId {
        StageId::new("setup.config")
    }

    fn writes(&self) -> &'static [OutFamily] {
        &[]
    }

    fn layer(&self) -> DbLayer {
        DbLayer::Cache
    }

    fn run(&self, ctx: &mut StageCtx<'_>, invocation: &InvocationId) -> Result<(), CalcError> {
        let actor = invocation.actor;
        let mods = match actor {
            ActorRef::Player => {
                if ctx.setup(self.setups)?.config().unread() {
                    let mechanic = "config.options";
                    ctx.diagnose(DiagnosticKind::Unsupported { mechanic })?;
                }
                &self.defaults.player
            }
            ActorRef::Enemy => &self.defaults.enemy,
            ActorRef::Minion => return Ok(()),
        };
        ctx.charge_iter(mods.len())?;
        for modifier in mods {
            ctx.add_mod(actor, modifier.clone())?;
        }
        Ok(())
    }
}
