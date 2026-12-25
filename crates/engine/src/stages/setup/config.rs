//! Stage 7: the config tab's mods for a new build (design note 0003 §5.3).

// Behaviour reference: src/Classes/ConfigTab.lua ConfigTabClass:BuildModList (lines 1225-1297),
// src/Modules/CalcSetup.lua calcs.initEnv (lines 1054-1055) @ 0ed218c5

use tc_build::{ConfigSet, ConfigValue};
use tc_data::{ConfigDefaults, ConfigInput};

use crate::{
    ActorRef, CalcError, DiagnosticKind, InvocationId, OutFamily, Stage, StageCtx, StageId,
};

/// The inputs the stages read (`setup.character`, offence), which the snapshot need not match.
const READ_INPUTS: [&str; 6] = [
    "resistancePenalty",
    "repeatMode",
    "ruthlessSupportMode",
    "EEIgnoreHitDamage",
    "ChanceToIgnoreEnemyPhysicalDamageReductionMode",
    "PvpScaling",
];

/// Adds the default config's mods to the actor, and reports `config.options` once, on the player,
/// when the saved config differs from the default the snapshot was taken with.
#[derive(Debug)]
pub(super) struct Config<'d> {
    pub(super) saved: &'d ConfigSet,
    pub(super) defaults: &'d ConfigDefaults,
}

impl Stage for Config<'_> {
    fn id(&self) -> StageId {
        StageId::new("setup.config")
    }

    fn writes(&self) -> &'static [OutFamily] {
        &[]
    }

    fn run(&self, ctx: &mut StageCtx<'_>, invocation: &InvocationId) -> Result<(), CalcError> {
        let actor = invocation.actor;
        let mods = match actor {
            ActorRef::Player => {
                if self.differs(ctx)? {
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

impl Config<'_> {
    /// Whether a saved input other than those setup reads differs from its default, or a saved
    /// placeholder from the snapshot's.
    fn differs(&self, ctx: &mut StageCtx<'_>) -> Result<bool, CalcError> {
        let saved = &self.saved;
        ctx.charge_iter(saved.inputs.len().saturating_add(saved.placeholders.len()))?;
        let input_differs = saved
            .inputs
            .iter()
            .filter(|(name, _)| !READ_INPUTS.contains(&name.as_str()))
            .any(|(name, value)| {
                let default = self.defaults.inputs.get(name.as_str());
                !default.is_some_and(|default| same(value, default))
            });
        let placeholder_differs = saved.placeholders.iter().any(|(name, value)| {
            let default = self.defaults.placeholders.get(name.as_str());
            !default.is_some_and(|default| default.total_cmp(value).is_eq())
        });
        Ok(input_differs || placeholder_differs)
    }
}

fn same(saved: &ConfigValue, default: &ConfigInput) -> bool {
    match (saved, default) {
        (ConfigValue::Number(saved), ConfigInput::Number(default)) => {
            saved.total_cmp(default).is_eq()
        }
        (ConfigValue::Text(saved), ConfigInput::Text(default)) => saved.as_str() == &**default,
        (ConfigValue::Boolean(saved), ConfigInput::Boolean(default)) => saved == default,
        _ => false,
    }
}
