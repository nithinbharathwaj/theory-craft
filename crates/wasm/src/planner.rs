//! BuildPlanner `.build` import (design note 0037 §4): the file is read and resolved by
//! `tc-build`, its nodes allocated by `tc-engine`, and the result written as `planner-import.v1`
//! JSON.

use tc_build::planner::{self, AscendancyWarning, ImportedGroup, PlannerImport, Warnings};
use tc_build::{Attribute, BuildError, EffectId, Limits, NodeId, VariantOverride, WeaponSet};
use tc_core::RequestBudget;
use tc_core::budget::{BudgetExceeded, Counter, reserve_vec};
use tc_data::{GameData, NodeKind};
use tc_engine::setup::{ImportedTree, import_tree};

use crate::Error;
use crate::json::text;

const STAGE: &str = "import.planner";

/// A BuildPlanner file imported into a new build.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct ImportedPlanner<'d> {
    /// What the import gives.
    pub import: PlannerImport<'d>,
    /// The known passives in the file, first occurrences.
    pub file_passives: usize,
    /// The prune rules the allocation needed that the engine does not model.
    pub unsupported: Box<[&'static str]>,
}

/// Imports the BuildPlanner file `bytes` into a new build on `data`, as PoB2's tree and skill
/// import do, within `budget`.
///
/// # Errors
///
/// [`Error::Build`] when the file is rejected or the budget runs out while reading or resolving
/// it; [`Error::Calc`] when allocating its nodes stops.
pub fn import_planner<'d>(
    data: &'d GameData,
    bytes: &[u8],
    budget: &mut RequestBudget,
) -> Result<ImportedPlanner<'d>, Error> {
    let file = planner::read(bytes, &Limits::default(), budget)?;
    let draft = planner::draft(&file, data, budget)?;
    let file_passives = draft.spec().nodes.len();
    let tree = import_tree(data, draft.spec(), budget).map_err(Error::Calc)?;
    let outer = budget.enter_stage(STAGE);
    let inputs = finish_inputs(&tree, budget);
    budget.enter_stage(outer);
    let (allocated, variants) = inputs.map_err(BuildError::from)?;
    let import = draft.finish(data, &allocated, variants, budget)?;
    Ok(ImportedPlanner {
        import,
        file_passives,
        unsupported: tree.unsupported().into(),
    })
}

fn finish_inputs(
    tree: &ImportedTree<'_>,
    budget: &mut RequestBudget,
) -> Result<(Vec<NodeId>, Vec<VariantOverride>), BudgetExceeded> {
    let (allocated, variants) = (tree.allocated(), tree.variants());
    budget.charge_iter(
        Counter::Iterations,
        allocated.len().saturating_add(variants.len()),
    )?;
    let mut ids = Vec::new();
    reserve_vec(&mut ids, allocated.len(), budget)?;
    ids.extend(allocated.iter().map(|node| NodeId(node.node.id.get())));
    let mut overrides = Vec::new();
    reserve_vec(&mut overrides, variants.len(), budget)?;
    overrides.extend(variants.iter().map(|(node, effect)| VariantOverride {
        node: NodeId(node.get()),
        effect: EffectId(effect.get()),
    }));
    Ok((ids, overrides))
}

/// `imported` as `planner-import.v1` JSON, with each disconnected node's name, kind and string
/// id from `data`, within `budget`.
///
/// # Errors
///
/// [`Error::Build`] when the budget runs out, or for a weapon set this crate does not know.
pub fn planner_import_json(
    imported: &ImportedPlanner<'_>,
    data: &GameData,
    budget: &mut RequestBudget,
) -> Result<String, Error> {
    let outer = budget.enter_stage(STAGE);
    let mut out = Out {
        json: String::new(),
        budget,
    };
    let written = write_import(&mut out, imported, data);
    let json = out.json;
    budget.enter_stage(outer);
    written?;
    Ok(json)
}

fn write_import(
    out: &mut Out<'_>,
    imported: &ImportedPlanner<'_>,
    data: &GameData,
) -> Result<(), BuildError> {
    let PlannerImport {
        name,
        spec,
        notes,
        groups,
        warnings,
        ..
    } = &imported.import;
    out.raw("{\"name\":")?;
    out.nullable(name.as_deref())?;
    out.raw(&format!(",\"class\":{},\"ascendancy\":", spec.class.0))?;
    out.nullable(spec.ascendancy.as_ref().map(|id| id.0.as_str()))?;
    out.raw(&format!(
        ",\"file_passives\":{},\"nodes\":",
        imported.file_passives
    ))?;
    out.list(spec.nodes.iter(), |out, id| out.raw(&id.0.to_string()))?;
    out.raw(",\"weapon_sets\":")?;
    out.list(spec.weapon_sets.iter(), |out, (id, &set)| {
        let set = match set {
            WeaponSet::First => 1,
            WeaponSet::Second => 2,
            WeaponSet::Third => 3,
            _ => {
                return Err(BuildError::Unsupported {
                    feature: "weapon set",
                });
            }
        };
        out.raw(&format!("{{\"node_id\":{},\"weapon_set\":{set}}}", id.0))
    })?;
    out.raw(",\"attribute_overrides\":")?;
    out.list(spec.attribute_overrides.iter(), |out, (id, attribute)| {
        let attribute = match attribute {
            Attribute::Strength => "Strength",
            Attribute::Dexterity => "Dexterity",
            Attribute::Intelligence => "Intelligence",
        };
        out.raw(&format!(
            "{{\"node_id\":{},\"attribute\":\"{attribute}\"}}",
            id.0
        ))
    })?;
    out.raw(",\"variant_overrides\":")?;
    out.list(spec.variant_overrides.iter(), |out, variant| {
        out.raw(&format!(
            "{{\"node_id\":{},\"effect_id\":{}}}",
            variant.node.0, variant.effect.0
        ))
    })?;
    out.raw(",\"notes\":")?;
    out.list(notes.iter(), |out, (id, note)| {
        out.raw(&format!("{{\"node_id\":{},\"text\":", id.0))?;
        out.text(note)?;
        out.raw("}")
    })?;
    out.raw(",\"groups\":")?;
    write_groups(out, groups)?;
    out.raw(",\"warnings\":")?;
    write_warnings(out, warnings, &imported.unsupported, data)?;
    out.raw("}")
}

fn write_groups(out: &mut Out<'_>, groups: &[ImportedGroup<'_>]) -> Result<(), BuildError> {
    out.list(groups.iter(), |out, group| {
        out.raw("{\"gems\":")?;
        out.list(group.gems.iter(), |out, imported| {
            let gem = imported.gem;
            out.raw("{\"gem_id\":")?;
            out.text(&gem.game_id)?;
            out.raw(",\"variant_id\":")?;
            out.text(&gem.variant_id)?;
            out.raw(",\"skill_id\":")?;
            out.text(&gem.granted_effect)?;
            out.raw(",\"name_spec\":")?;
            out.text(&gem.name)?;
            out.raw(&format!(
                ",\"level\":{},\"quality\":{}}}",
                imported.level, imported.quality
            ))
        })?;
        out.raw("}")
    })
}

fn write_warnings(
    out: &mut Out<'_>,
    warnings: &Warnings,
    unsupported: &[&str],
    data: &GameData,
) -> Result<(), BuildError> {
    out.raw("{\"unknown_passives\":")?;
    out.list(warnings.unknown_passives.iter(), |out, id| out.text(id))?;
    out.raw(",\"unknown_gems\":")?;
    out.list(warnings.unknown_gems.iter(), |out, id| out.text(id))?;
    out.raw(",\"ascendancy\":")?;
    match &warnings.ascendancy {
        None => out.raw("null")?,
        Some(AscendancyWarning::Unknown { id }) => {
            out.raw("{\"kind\":\"unknown\",\"id\":")?;
            out.text(id)?;
            out.raw("}")?;
        }
        Some(AscendancyWarning::Missing) => out.raw("{\"kind\":\"missing\"}")?,
        Some(_) => {
            return Err(BuildError::Unsupported {
                feature: "ascendancy warning",
            });
        }
    }
    out.raw(",\"disconnected\":")?;
    out.list(warnings.disconnected.iter(), |out, &id| {
        out.raw(&format!("{{\"node_id\":{},\"name\":", id.0))?;
        let node = data.node(tc_data::NodeId::new(id.0));
        out.nullable(node.map(|node| &*node.name))?;
        out.raw(",\"kind\":")?;
        out.nullable(node.and_then(node_kind))?;
        out.raw(",\"string_id\":")?;
        out.nullable(node.and_then(|node| node.string_id.as_deref()))?;
        out.raw("}")
    })?;
    out.raw(",\"unsupported\":")?;
    out.list(unsupported.iter(), |out, id| out.text(id))?;
    out.raw(&format!(
        ",\"replaced_invalid_utf8\":{}}}",
        warnings.replaced_invalid_utf8
    ))
}

// The tag the review shows: ascendancy and attribute nodes first, then PoB's node type.
fn node_kind(node: &tc_data::Node) -> Option<&'static str> {
    if node.ascendancy.is_some() {
        return Some("ascendancy");
    }
    if node.is_attribute {
        return Some("attribute");
    }
    Some(match node.kind {
        NodeKind::Normal => "small",
        NodeKind::Notable => "notable",
        NodeKind::Keystone => "keystone",
        NodeKind::JewelSocket => "jewel_socket",
        NodeKind::ClassStart => "class_start",
        NodeKind::AscendancyStart => "ascendancy_start",
        NodeKind::ImageOnly => "image_only",
        _ => return None,
    })
}

// JSON written into one string, every growth reserved from the budget first.
struct Out<'b> {
    json: String,
    budget: &'b mut RequestBudget,
}

impl Out<'_> {
    fn raw(&mut self, json: &str) -> Result<(), BuildError> {
        let needed = self.json.len().saturating_add(json.len());
        if needed > self.json.capacity() {
            let capacity = needed.max(self.json.capacity().saturating_mul(2));
            self.budget.reserve_bytes(capacity)?;
            self.json
                .try_reserve_exact(capacity - self.json.len())
                .map_err(|_| BuildError::OutOfMemory)?;
        }
        self.json.push_str(json);
        Ok(())
    }

    fn text(&mut self, value: &str) -> Result<(), BuildError> {
        self.budget
            .reserve_bytes(value.len().saturating_mul(6).saturating_add(2))?;
        self.raw(&text(value))
    }

    fn nullable(&mut self, value: Option<&str>) -> Result<(), BuildError> {
        match value {
            Some(value) => self.text(value),
            None => self.raw("null"),
        }
    }

    fn list<T>(
        &mut self,
        items: impl ExactSizeIterator<Item = T>,
        mut each: impl FnMut(&mut Self, T) -> Result<(), BuildError>,
    ) -> Result<(), BuildError> {
        self.budget.charge_iter(Counter::Iterations, items.len())?;
        self.raw("[")?;
        for (at, item) in items.enumerate() {
            if at > 0 {
                self.raw(",")?;
            }
            each(self, item)?;
        }
        self.raw("]")
    }
}
