//! Stage 8: the config tab's custom modifier blocks (design note 0003 §5.1).

// Behaviour reference: src/Classes/ConfigTab.lua ConfigTabClass:BuildModList § custom modifier
// groups (lines 1256-1275) @ 0ed218c5

use tc_build::CustomModBlock;
use tc_core::{ModSource, ParseResult};

use crate::{
    CalcError, DbLayer, DiagnosticKind, InvocationId, LineOrigin, LineProblem, OutFamily, Stage,
    StageCtx, StageId,
};

/// Parses each line of each enabled block with the mod source, and adds the mods of every fully
/// parsed line, sourced `Custom:<title>`.
pub(super) struct CustomMods<'d> {
    pub(super) blocks: &'d [CustomModBlock],
    pub(super) source: &'d dyn ModSource,
}

impl std::fmt::Debug for CustomMods<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CustomMods")
            .field("blocks", &self.blocks)
            .finish_non_exhaustive()
    }
}

impl Stage for CustomMods<'_> {
    fn id(&self) -> StageId {
        StageId::new("setup.custom_mods")
    }

    fn writes(&self) -> &'static [OutFamily] {
        &[]
    }

    fn layer(&self) -> DbLayer {
        DbLayer::Cache
    }

    fn run(&self, ctx: &mut StageCtx<'_>, invocation: &InvocationId) -> Result<(), CalcError> {
        ctx.charge_iter(self.blocks.len())?;
        for (block, index) in self.blocks.iter().zip(0_u32..) {
            if !block.enabled || block.text.is_empty() {
                continue;
            }
            ctx.charge_iter(block.lines().count())?;
            let source = format!("Custom:{}", block.title);
            for line in block.lines() {
                let problem = match ctx.parse(self.source, &line)? {
                    Some(ParseResult {
                        mods: Some(mods),
                        extra: None,
                    }) => {
                        for mut modifier in mods {
                            modifier.set_source(&source);
                            ctx.add_mod(invocation.actor, modifier)?;
                        }
                        continue;
                    }
                    Some(ParseResult { mods: None, .. }) => LineProblem::NotParsed,
                    Some(ParseResult { extra: Some(_), .. }) => LineProblem::PartlyParsed,
                    None => LineProblem::NotInSource,
                };
                ctx.diagnose(DiagnosticKind::ModLine {
                    origin: LineOrigin::Custom { block: index },
                    line: line.into(),
                    problem,
                })?;
            }
        }
        Ok(())
    }
}
