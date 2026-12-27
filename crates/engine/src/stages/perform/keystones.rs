//! The keystone merges of `perform`: each turns the `Keystone` mods in the player's ModDb into
//! the named keystones' mods (docs/design/notes/0018-keystones-weapon-sets.md).

// Behaviour reference: CalcPerform.lua mergeKeystones (lines 345-357), calcs.perform § merge
// keystone modifiers (lines 1409-1411, 2068-2069, 3474-3475); PassiveTree.lua keystoneMap
// (lines 251-254), ProcessStats § modList, keystoneMod (lines 532-544) @ 868135ae

use std::collections::BTreeMap;
use std::fmt;

use tc_core::ModSource;
use tc_core::model::{ModKind, ModName, ModValue, Source};
use tc_data::{GameData, Node, NodeKind};
use tc_moddb::{KindFilter, QueryCfg};

use super::db::Db;
use super::unmodelled;
use crate::stages::setup::new_mod::set_source;
use crate::stages::setup::tree::{node_effect, node_mod_list};
use crate::{CalcError, DiagnosticKind, InvocationId, OutFamily, Stage, StageCtx, StageId};

/// Which keystone merge a stage is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeystoneMerge {
    /// The first merge.
    Start,
    /// The merge after buffs.
    AfterBuffs,
}

/// A keystone merge.
pub struct Keystones<'d> {
    merge: KeystoneMerge,
    by_name: BTreeMap<Box<str>, &'d Node>,
    source: &'d dyn ModSource,
}

impl<'d> Keystones<'d> {
    /// The merge stage.
    #[must_use]
    pub fn new(data: &'d GameData, source: &'d dyn ModSource, merge: KeystoneMerge) -> Self {
        let mut by_name = BTreeMap::new();
        for node in data.nodes().iter().filter(|n| n.kind == NodeKind::Keystone) {
            by_name.insert(node.name.clone(), node);
            by_name.insert(node.name.to_ascii_lowercase().into(), node);
        }
        Self {
            merge,
            by_name,
            source,
        }
    }
}

impl fmt::Debug for Keystones<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Keystones")
            .field("merge", &self.merge)
            .field("keystones", &self.by_name.len())
            .finish_non_exhaustive()
    }
}

impl Stage for Keystones<'_> {
    fn id(&self) -> StageId {
        match self.merge {
            KeystoneMerge::Start => StageId::new("perform.keystones"),
            KeystoneMerge::AfterBuffs => StageId::new("perform.keystones_after_buffs"),
        }
    }

    fn writes(&self) -> &'static [OutFamily] {
        &[]
    }

    fn run(&self, ctx: &mut StageCtx<'_>, invocation: &InvocationId) -> Result<(), CalcError> {
        let db = Db::of(ctx, invocation)?;
        if self.merge == KeystoneMerge::AfterBuffs {
            // Only here: PoB has set the unmodelled state by this merge, not by the first.
            unmodelled::report_reads_before_charges(ctx, db, &["Keystone"])?;
        }
        for Listed { name, source } in listed(ctx, db)? {
            if ctx.state().keystones().contains(&name) {
                continue;
            }
            let Some(node) = self.by_name.get(&name) else {
                if !name.is_empty() {
                    report_once(ctx, "perform.keystones_legacy")?;
                }
                continue;
            };
            ctx.add_keystone(&name)?;
            let Some(mods) = node_mod_list(ctx, self.source, node)? else {
                continue;
            };
            let from_elsewhere = source.filter(|source| !is_tree(source));
            ctx.charge_iter(mods.len())?;
            for mechanic in mods.iter().filter_map(node_effect) {
                report_once(ctx, mechanic)?;
            }
            for mut modifier in mods {
                if let Some(source) = &from_elsewhere {
                    set_source(&mut modifier, source.as_str());
                }
                ctx.add_mod(db.actor, modifier)?;
            }
        }
        Ok(())
    }
}

fn report_once(ctx: &mut StageCtx<'_>, mechanic: &'static str) -> Result<(), CalcError> {
    let count = ctx.state().diagnostics().len();
    ctx.charge_iter(count)?;
    let reported = ctx.state().diagnostics().iter().any(|diagnostic| {
        matches!(diagnostic.kind, DiagnosticKind::Unsupported { mechanic: m } if m == mechanic)
    });
    if reported {
        return Ok(());
    }
    ctx.diagnose(DiagnosticKind::Unsupported { mechanic })
}

struct Listed {
    name: Box<str>,
    source: Option<Source>,
}

fn listed(ctx: &mut StageCtx<'_>, db: Db) -> Result<Vec<Listed>, CalcError> {
    let store = ctx.state().mod_db(db.actor)?;
    let names = [ModName::from_pob("Keystone")];
    let kinds = KindFilter::Only(ModKind::List);
    let rows = ctx.query(|world, budget| {
        let rows = world.tabulate(store, kinds, &QueryCfg::default(), &names, budget)?;
        Ok(rows
            .into_iter()
            .filter_map(|row| match &*row.value {
                ModValue::Str(name) => Some(Listed {
                    name: name.clone(),
                    source: row.modifier.source.clone(),
                }),
                _ => None,
            })
            .collect::<Vec<_>>())
    })?;
    ctx.charge_iter(rows.len())?;
    Ok(rows)
}

fn is_tree(source: &Source) -> bool {
    source.as_str().to_ascii_lowercase().contains("tree")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn is_tree_finds_tree_in_any_case_anywhere() {
        for (source, want) in [
            ("Tree42680", true),
            ("Tree:1", true),
            ("TREE", true),
            ("Item:3:Street Sign", true),
            ("Item:3:Astramentis", false),
            ("Custom:Mods", false),
            ("", false),
        ] {
            assert_eq!(is_tree(&Source::new(source)), want, "{source}");
        }
    }
}
