//! Stage 7: the config tab's option mods (design note 0003 §5.3), from the declarative options.

// Behaviour reference: src/Classes/ConfigTab.lua ConfigTabClass:BuildModList (lines 1229-1255),
// src/Modules/ConfigOptions.lua questModsRewards (lines 41-55), src/Modules/CalcSetup.lua
// calcs.initEnv (lines 1054-1055) @ 868135ae

#[cfg(test)]
mod corpus;
mod options;
mod rules;
mod shapes;
mod state;
mod tab;

pub use state::{ConfigState, Coverage};
pub(in crate::stages) use tab::ConfigTab;

use tc_build::strip_escapes;
use tc_core::{ModSource, ParseResult};
use tc_data::{ConfigDefaults, ConfigInput};

use self::rules::Effect;
use self::tab::Applied;
use super::new_mod::set_source;
use super::tables::Tables;
use crate::{
    ActorRef, CalcError, DiagnosticKind, InvocationId, OutFamily, Stage, StageCtx, StageId,
};

/// Adds the mods of each applying option to the actor, in the options' order, and reports
/// `config.options` once, on the player, when the build sets an option or input the engine does
/// not model.
pub(super) struct Config<'d> {
    pub(super) tab: &'d ConfigTab<'d>,
    pub(super) snapshot: &'d ConfigDefaults,
    pub(super) source: &'d dyn ModSource,
    pub(super) tables: Tables<'d>,
}

impl std::fmt::Debug for Config<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Config")
            .field("tab", &self.tab)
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

    fn run(&self, ctx: &mut StageCtx<'_>, invocation: &InvocationId) -> Result<(), CalcError> {
        let actor = invocation.actor;
        if actor == ActorRef::Minion {
            return Ok(());
        }
        let applied = self.tab.applied();
        ctx.charge_iter(applied.len())?;
        let mut unsupported = self.tab.unread();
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
            (Some(Effect::QuestChoice), ConfigInput::Text(choice)) if player => {
                self.add_lines(ctx, choice, &source)
            }
            (Some(Effect::QuestChoice), ConfigInput::Text(_)) => Ok(true),
            _ => Ok(false),
        }
    }

    /// `questModsRewards` on each line of `text`: the mods of each line the source parses fully;
    /// `false` when the source does not know a line.
    fn add_lines(
        &self,
        ctx: &mut StageCtx<'_>,
        text: &str,
        source: &str,
    ) -> Result<bool, CalcError> {
        let lines = quest_lines(text);
        ctx.charge_iter(lines.len())?;
        let mut known = true;
        for line in lines {
            match ctx.parse(self.source, &line)? {
                Some(ParseResult {
                    mods: Some(mods),
                    extra: None,
                }) => {
                    for mut modifier in mods {
                        set_source(&mut modifier, source);
                        ctx.add_mod(ActorRef::Player, modifier)?;
                    }
                }
                Some(_) => {}
                None => known = false,
            }
        }
        Ok(known)
    }
}

/// The lines of a quest choice as `questModsRewards` reads them.
fn quest_lines(text: &str) -> Vec<String> {
    text.split(['\r', '\n'])
        .map(|line| strip_escapes(line).trim_matches(quest_trim).to_owned())
        .filter(|line| !line.is_empty())
        .collect()
}

/// What `questModsRewards` trims from a line: Lua's `%s` set and `?`.
fn quest_trim(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\x0b' | '\x0c' | '\r' | '?')
}
