//! Stage 7: the config tab's option mods (design note 0003 §5.3), from the declarative options.

// Behaviour reference: src/Classes/ConfigTab.lua ConfigTabClass:BuildModList (lines 1229-1255),
// src/Modules/ConfigOptions.lua questModsRewards (lines 41-55), src/Modules/CalcSetup.lua
// calcs.initEnv (lines 1054-1055) @ 868135ae

mod options;
mod rules;
mod tab;

pub(in crate::stages) use tab::ConfigTab;

use tc_data::{ConfigDefaults, ConfigInput};

use self::rules::Effect;
use self::tab::Applied;
use super::Setups;
use super::tables::Tables;
use crate::{
    ActorRef, CalcError, DbLayer, DiagnosticKind, InvocationId, OutFamily, Stage, StageCtx, StageId,
};

/// Adds the mods of each applying option to the actor, in the options' order, and reports
/// `config.options` once, on the player, when the build sets an option or input the engine does
/// not model.
pub(super) struct Config<'d> {
    pub(super) setups: &'d Setups<'d>,
    pub(super) snapshot: &'d ConfigDefaults,
    pub(super) tables: Tables<'d>,
}

impl std::fmt::Debug for Config<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Config")
            .field("setups", &self.setups)
            .finish_non_exhaustive()
    }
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
        if actor == ActorRef::Minion {
            return Ok(());
        }
        let tab = ctx.setup(self.setups)?.config();
        let applied = tab.applied();
        ctx.charge_iter(applied.len())?;
        let mut unsupported = tab.unread();
        for applied in applied {
            unsupported |= !self.apply(ctx, actor, applied)?;
        }
        if unsupported && actor == ActorRef::Player {
            let mechanic = "config.options";
            ctx.diagnose(DiagnosticKind::Unsupported { mechanic })?;
        }
        Ok(())
    }
}

impl Config<'_> {
    /// Adds what `applied` adds to `actor`; `false` when the engine does not model it.
    fn apply(
        &self,
        ctx: &mut StageCtx<'_>,
        actor: ActorRef,
        applied: &Applied<'_>,
    ) -> Result<bool, CalcError> {
        let Applied { option, value } = applied;
        let source = format!("Quest:{}", option.label.as_deref().unwrap_or_default());
        let player = actor == ActorRef::Player;
        match (Effect::of(option), value) {
            (Some(Effect::Mods(rule)), value) if rule.covers(value) => {
                for modifier in rule.mods(actor, value, self.tables)? {
                    ctx.add_mod(actor, modifier)?;
                }
                Ok(true)
            }
            (Some(Effect::QuestStat), _) => {
                let rewards = self.snapshot.player.iter().filter(|modifier| {
                    modifier
                        .source
                        .as_ref()
                        .is_some_and(|from| from.as_str() == source)
                });
                let mut known = false;
                for modifier in rewards {
                    known = true;
                    if player {
                        ctx.add_mod(actor, modifier.clone())?;
                    }
                }
                Ok(known)
            }
            (Some(Effect::QuestChoice), ConfigInput::Text(choice)) if &**choice == "None" => {
                Ok(true)
            }
            _ => Ok(false),
        }
    }
}
