use std::collections::BTreeMap;

use tc_core::RequestBudget;
use tc_core::budget::{Counter, reserve_btree_entry};
use tc_core::calc::pob_math::lua::tostring;
use tc_data::{GameData, Gem, NodeKind, NodeOptions};

use super::read::{File, Value, WeaponSetChoice};
use crate::model::{owned, reserve_items};
use crate::{
    AscendancyId, Attribute, BuildError, ClassId, NodeId, PassiveSpec, PlannerFault,
    VariantOverride, WeaponSet,
};

// Behaviour reference: src/Modules/BuildExportPoE2.lua ImportTree, inferClassId,
// recommendedAttribute, stripMarkup, ImportSkills, importGem; src/Classes/ImportTab.lua
// ImportBuildPlannerTree; src/Classes/PassiveSpec.lua SwitchAttributeNode,
// GetAttributeIndexForNodeId @ 60e8e7c4

const STAGE: &str = "import.planner";

/// A BuildPlanner file resolved against the tree and gems, before its nodes are allocated.
#[derive(Clone, Debug, PartialEq)]
pub struct Draft<'d> {
    name: Option<String>,
    spec: PassiveSpec,
    notes: BTreeMap<NodeId, String>,
    colours: BTreeMap<NodeId, Attribute>,
    groups: Vec<ImportedGroup<'d>>,
    warnings: Warnings,
}

/// What importing a BuildPlanner file into a new build gives.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct PlannerImport<'d> {
    /// `name`, when it is a string.
    pub name: Option<String>,
    /// The spec as PoB2 saves it: the allocated nodes ascending, their weapon sets, the
    /// attribute choices of every noted or allocated node, and the variants of the allocation.
    pub spec: PassiveSpec,
    /// The node notes, stripped of markup, for every noted node, allocated or not.
    pub notes: BTreeMap<NodeId, String>,
    /// The socket groups of the new skill set, in file order.
    pub groups: Vec<ImportedGroup<'d>>,
    /// What PoB2 reports about the import.
    pub warnings: Warnings,
}

/// A socket group: the active gem, then its supports in file order.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct ImportedGroup<'d> {
    /// The gems.
    pub gems: Vec<ImportedGem<'d>>,
}

/// A gem with the skills tab's defaults for a new build.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct ImportedGem<'d> {
    /// The gem.
    pub gem: &'d Gem,
    /// The level: the gem's natural maximum.
    pub level: u32,
    /// The quality.
    pub quality: u32,
}

/// What PoB2 reports about an import.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct Warnings {
    /// The ids of the skipped passives, as Lua's `tostring` gives them (`table` for a table).
    pub unknown_passives: Vec<String>,
    /// The ids of the skipped gems, as for [`unknown_passives`](Self::unknown_passives).
    pub unknown_gems: Vec<String>,
    /// Why the class was inferred from the tree, if it was.
    pub ascendancy: Option<AscendancyWarning>,
    /// The known passives the import left unallocated, in file order.
    pub disconnected: Vec<NodeId>,
    /// Whether invalid UTF-8 in the name, a note or an id was replaced with U+FFFD.
    pub replaced_invalid_utf8: bool,
}

/// Why an import inferred the class.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum AscendancyWarning {
    /// The file has no ascendancy.
    Missing,
    /// The file's ascendancy is not one of the tree's.
    Unknown {
        /// The file's ascendancy, as for [`Warnings::unknown_passives`].
        id: String,
    },
}

/// Resolves `file` against `data` as PoB2's tree and skill import into a new build does, as
/// stage `import.planner` of `budget`.
///
/// # Errors
///
/// [`BuildError::InvalidPlanner`] with [`PlannerFault::WeaponSet`] for a known passive whose
/// last weapon set is not 0 to 3; [`BuildError::UnsupportedTreeVersion`] for data on a tree the
/// model does not know; [`BuildError::BudgetExceeded`] or [`BuildError::OutOfMemory`].
pub fn draft<'d>(
    file: &File,
    data: &'d GameData,
    budget: &mut RequestBudget,
) -> Result<Draft<'d>, BuildError> {
    let outer = budget.enter_stage(STAGE);
    let draft = draft_in(file, data, budget);
    budget.enter_stage(outer);
    draft
}

fn draft_in<'d>(
    file: &File,
    data: &'d GameData,
    budget: &mut RequestBudget,
) -> Result<Draft<'d>, BuildError> {
    let tree_version = data.manifest().tree_version.parse()?;
    let mut text = Text::default();
    let ids = StringIds::new(data, budget)?;
    let passives = Passives::read(file, &ids, &mut text, budget)?;
    let (class, ascendancy, ascendancy_warning) =
        class(&file.ascendancy, &passives.nodes, data, &mut text, budget)?;
    let (notes, colours) = notes(&passives.notes, &mut text, budget)?;
    let (groups, unknown_gems) = groups(file, data, &mut text, budget)?;
    Ok(Draft {
        name: file
            .name
            .as_deref()
            .map(|name| text.utf8(name, budget))
            .transpose()?,
        spec: PassiveSpec {
            tree_version,
            class,
            ascendancy,
            nodes: passives.nodes,
            attribute_overrides: BTreeMap::new(),
            weapon_sets: passives.weapon_sets,
            variant_overrides: Vec::new(),
        },
        notes,
        colours,
        groups,
        warnings: Warnings {
            unknown_passives: passives.unknown,
            unknown_gems,
            ascendancy: ascendancy_warning,
            disconnected: Vec::new(),
            replaced_invalid_utf8: text.replaced,
        },
    })
}

impl<'d> Draft<'d> {
    /// The spec to allocate: the known passives in file order, first occurrence, with their
    /// last weapon sets, and no overrides.
    #[must_use]
    pub fn spec(&self) -> &PassiveSpec {
        &self.spec
    }

    /// The import once [`spec`](Self::spec) has been allocated on `data`'s tree, leaving the
    /// nodes `allocated` (start nodes included) with the variants `variant_overrides`, as stage
    /// `import.planner` of `budget`.
    ///
    /// # Errors
    ///
    /// [`BuildError::BudgetExceeded`] or [`BuildError::OutOfMemory`].
    pub fn finish(
        self,
        data: &GameData,
        allocated: &[NodeId],
        variant_overrides: Vec<VariantOverride>,
        budget: &mut RequestBudget,
    ) -> Result<PlannerImport<'d>, BuildError> {
        let outer = budget.enter_stage(STAGE);
        let import = self.finish_in(data, allocated, variant_overrides, budget);
        budget.enter_stage(outer);
        import
    }

    fn finish_in(
        self,
        data: &GameData,
        allocated: &[NodeId],
        variant_overrides: Vec<VariantOverride>,
        budget: &mut RequestBudget,
    ) -> Result<PlannerImport<'d>, BuildError> {
        budget.charge_iter(Counter::Iterations, allocated.len())?;
        let mut nodes = Vec::new();
        reserve_items(&mut nodes, allocated.len(), budget)?;
        nodes.extend_from_slice(allocated);
        nodes.sort_unstable();
        nodes.dedup();
        let is_allocated = |id: &NodeId| nodes.binary_search(id).is_ok();
        let mut weapon_sets = BTreeMap::new();
        let mut overrides = BTreeMap::new();
        budget.charge_iter(Counter::Iterations, self.colours.len())?;
        for (&id, &attribute) in &self.colours {
            if switches(data, id, attribute) {
                reserve_btree_entry::<NodeId, Attribute>(budget)?;
                overrides.insert(id, attribute);
            }
        }
        let mut disconnected = Vec::new();
        budget.charge_iter(Counter::Iterations, self.spec.nodes.len())?;
        for &id in &self.spec.nodes {
            if !is_allocated(&id) {
                reserve_items(&mut disconnected, 1, budget)?;
                disconnected.push(id);
                continue;
            }
            if let Some(&set) = self.spec.weapon_sets.get(&id) {
                reserve_btree_entry::<NodeId, WeaponSet>(budget)?;
                weapon_sets.insert(id, set);
            }
            if !overrides.contains_key(&id) && switches(data, id, Attribute::Strength) {
                reserve_btree_entry::<NodeId, Attribute>(budget)?;
                overrides.insert(id, Attribute::Strength);
            }
        }
        Ok(PlannerImport {
            name: self.name,
            spec: PassiveSpec {
                nodes,
                attribute_overrides: overrides,
                weapon_sets,
                variant_overrides,
                ..self.spec
            },
            notes: self.notes,
            groups: self.groups,
            warnings: Warnings {
                disconnected,
                ..self.warnings
            },
        })
    }
}

// `SwitchAttributeNode` after `GetAttributeIndexForNodeId`: an attribute node with an option
// whose `dn` is the attribute. Assumes options 1 to 3 are Strength, Dexterity and Intelligence,
// as the engine does, and that none has `unlockedBy` nodes: tc-data reads neither `dn` nor
// `unlockedBy` (true at 868135ae and 60e8e7c4; pinned by a test on the committed tree).
fn switches(data: &GameData, id: NodeId, attribute: Attribute) -> bool {
    let Some(node) = data.node(tc_data::NodeId::new(id.0)) else {
        return false;
    };
    let NodeOptions::Choices(choices) = &node.options else {
        return false;
    };
    let index = match attribute {
        Attribute::Strength => 0,
        Attribute::Dexterity => 1,
        Attribute::Intelligence => 2,
    };
    node.is_attribute && index < choices.len()
}

// The tree's `nodeIdByStringId`: string ids only, so other Lua types never match.
struct StringIds<'d>(Vec<(&'d str, NodeId)>);

impl<'d> StringIds<'d> {
    fn new(data: &'d GameData, budget: &mut RequestBudget) -> Result<Self, BuildError> {
        let nodes = data.nodes();
        budget.charge_iter(Counter::Iterations, nodes.len())?;
        let mut ids = Vec::new();
        reserve_items(&mut ids, nodes.len(), budget)?;
        ids.extend(nodes.iter().filter_map(|node| {
            let id = node.string_id.as_deref()?;
            Some((id, NodeId(node.id.get())))
        }));
        ids.sort_unstable();
        Ok(Self(ids))
    }

    fn find(&self, id: &Value) -> Option<NodeId> {
        let Value::String(id) = id else {
            return None;
        };
        let id = std::str::from_utf8(id).ok()?;
        let at = self.0.binary_search_by(|(key, _)| (*key).cmp(id)).ok()?;
        self.0.get(at).map(|&(_, node)| node)
    }
}

// `ImportTree`'s `hashList` (first occurrence), last `weaponSets` and `notes`, and the unknown ids.
struct Passives<'f> {
    nodes: Vec<NodeId>,
    weapon_sets: BTreeMap<NodeId, WeaponSet>,
    notes: BTreeMap<NodeId, &'f [u8]>,
    unknown: Vec<String>,
}

impl<'f> Passives<'f> {
    fn read(
        file: &'f File,
        ids: &StringIds<'_>,
        text: &mut Text,
        budget: &mut RequestBudget,
    ) -> Result<Self, BuildError> {
        let mut nodes = Vec::new();
        let mut choices = BTreeMap::new();
        let mut notes = BTreeMap::new();
        let mut unknown = Vec::new();
        budget.charge_iter(Counter::Iterations, file.passives.len())?;
        for passive in &file.passives {
            let Some(id) = ids.find(&passive.id) else {
                reserve_items(&mut unknown, 1, budget)?;
                unknown.push(text.lua_tostring(&passive.id, budget)?);
                continue;
            };
            if !choices.contains_key(&id) {
                reserve_items(&mut nodes, 1, budget)?;
                nodes.push(id);
                reserve_btree_entry::<NodeId, WeaponSetChoice>(budget)?;
            }
            choices.insert(id, passive.weapon_set);
            match &passive.note {
                Some(note) => {
                    reserve_btree_entry::<NodeId, &[u8]>(budget)?;
                    notes.insert(id, note.as_slice());
                }
                None => {
                    notes.remove(&id);
                }
            }
        }
        let mut weapon_sets = BTreeMap::new();
        budget.charge_iter(Counter::Iterations, choices.len())?;
        for (id, choice) in choices {
            match choice {
                WeaponSetChoice::None => {}
                WeaponSetChoice::Set(set) => {
                    reserve_btree_entry::<NodeId, WeaponSet>(budget)?;
                    weapon_sets.insert(id, set);
                }
                WeaponSetChoice::Unsupported => {
                    return Err(BuildError::InvalidPlanner(PlannerFault::WeaponSet));
                }
            }
        }
        Ok(Self {
            nodes,
            weapon_sets,
            notes,
            unknown,
        })
    }
}

// The class and ascendancy `internalAscendNameMap` gives a string `ascendancy`, else
// `inferClassId`'s class; `not buildTable.ascendancy` (nil or false) warns as missing.
fn class(
    ascendancy: &Value,
    nodes: &[NodeId],
    data: &GameData,
    text: &mut Text,
    budget: &mut RequestBudget,
) -> Result<(ClassId, Option<AscendancyId>, Option<AscendancyWarning>), BuildError> {
    if let Value::String(wanted) = ascendancy {
        let found = data.classes().iter().find_map(|class| {
            class.ascendancies.iter().find_map(|ascendancy| {
                let id = ascendancy.internal_id.as_deref()?;
                (id.as_bytes() == wanted.as_slice()).then_some((class.id, id))
            })
        });
        if let Some((class, id)) = found {
            return Ok((ClassId(class), Some(AscendancyId(owned(id, budget)?)), None));
        }
    }
    let warning = match ascendancy {
        Value::Nil | Value::Boolean(false) => AscendancyWarning::Missing,
        id => AscendancyWarning::Unknown {
            id: text.lua_tostring(id, budget)?,
        },
    };
    Ok((
        ClassId(infer_class(nodes, data, budget)?),
        None,
        Some(warning),
    ))
}

// `inferClassId` on a new build (current class DexClass): the current class if a linked start
// names it, else the first named class, skipping names with no class.
fn infer_class(
    nodes: &[NodeId],
    data: &GameData,
    budget: &mut RequestBudget,
) -> Result<u32, BuildError> {
    let current = data.default_class_id();
    let mut first = None;
    budget.charge_iter(Counter::Iterations, nodes.len())?;
    for &NodeId(id) in nodes {
        let Some(node) = data.node(tc_data::NodeId::new(id)) else {
            continue;
        };
        let starts = node
            .linked
            .iter()
            .filter_map(|&linked| data.node(linked))
            .filter(|linked| linked.kind == NodeKind::ClassStart);
        for name in starts.flat_map(|start| &start.classes_start) {
            let Some(class) = data.classes().iter().find(|class| class.name == *name) else {
                continue;
            };
            if class.id == current {
                return Ok(current);
            }
            first = first.or(Some(class.id));
        }
    }
    Ok(first.unwrap_or(current))
}

type Notes = (BTreeMap<NodeId, String>, BTreeMap<NodeId, Attribute>);

fn notes(
    raw: &BTreeMap<NodeId, &[u8]>,
    text: &mut Text,
    budget: &mut RequestBudget,
) -> Result<Notes, BuildError> {
    let mut notes = BTreeMap::new();
    let mut colours = BTreeMap::new();
    budget.charge_iter(Counter::Iterations, raw.len())?;
    for (&id, &note) in raw {
        budget.charge_iter(Counter::Iterations, note.len())?;
        let colour = colour(note);
        if let Some(attribute) = colour {
            reserve_btree_entry::<NodeId, Attribute>(budget)?;
            colours.insert(id, attribute);
        }
        let recommended = colour.map_or_else(|| word(note), attribute_name);
        if note.strip_prefix(b"Allocate ") == Some(recommended.as_bytes()) {
            continue;
        }
        let stripped = strip_markup(note, budget)?;
        reserve_btree_entry::<NodeId, String>(budget)?;
        notes.insert(id, text.utf8(&stripped, budget)?);
    }
    Ok((notes, colours))
}

// `recommendedAttribute`'s colour path: the first `<rgb(...)>` tag, if its colour is one of
// the three.
fn colour(note: &[u8]) -> Option<Attribute> {
    let rgb = (0..note.len()).find_map(|at| {
        let rest = note.get(at..)?.strip_prefix(b"<rgb(")?;
        let len = rest
            .iter()
            .take_while(|&&byte| byte.is_ascii_digit() || byte == b',' || byte == b' ')
            .count();
        let (rgb, after) = rest.split_at_checked(len)?;
        (len > 0 && after.starts_with(b")>")).then_some(rgb)
    })?;
    match rgb {
        b"200, 103, 110" => Some(Attribute::Strength),
        b"134, 189, 163" => Some(Attribute::Dexterity),
        b"162, 207, 251" => Some(Attribute::Intelligence),
        _ => None,
    }
}

const fn attribute_name(attribute: Attribute) -> &'static str {
    match attribute {
        Attribute::Strength => "Strength",
        Attribute::Dexterity => "Dexterity",
        Attribute::Intelligence => "Intelligence",
    }
}

// `recommendedAttribute`'s word path on the lower-cased note, or `nil` as `tostring` writes none.
fn word(note: &[u8]) -> &'static str {
    ["strength", "dexterity", "intelligence"]
        .into_iter()
        .find(|word| {
            note.windows(word.len())
                .any(|window| window.eq_ignore_ascii_case(word.as_bytes()))
        })
        .unwrap_or("nil")
}

// `stripMarkup`: `\r`, then every `<tag>{` with no `<>{}` in the tag, then every brace.
fn strip_markup(note: &[u8], budget: &mut RequestBudget) -> Result<Vec<u8>, BuildError> {
    budget.reserve_bytes(note.len().saturating_mul(2))?;
    let lines: Vec<u8> = note.iter().copied().filter(|&byte| byte != b'\r').collect();
    let mut out = Vec::with_capacity(lines.len());
    let mut at = 0;
    while let Some((&byte, rest)) = lines.get(at..).and_then(<[u8]>::split_first) {
        at += 1;
        if byte == b'<' {
            let tag = rest
                .iter()
                .take_while(|byte| !b"<>{}".contains(byte))
                .count();
            if rest
                .get(tag..)
                .is_some_and(|after| after.starts_with(b">{"))
            {
                at += tag + 2;
                continue;
            }
        }
        if byte != b'{' && byte != b'}' {
            out.push(byte);
        }
    }
    Ok(out)
}

// `ImportSkills`: one group per known active, with its known supports; unknown ids are listed.
fn groups<'d>(
    file: &File,
    data: &'d GameData,
    text: &mut Text,
    budget: &mut RequestBudget,
) -> Result<(Vec<ImportedGroup<'d>>, Vec<String>), BuildError> {
    let gem = |id: &Value| match id {
        Value::String(id) => std::str::from_utf8(id)
            .ok()
            .and_then(|id| data.gem_by_game_id(id))
            .map(|gem| ImportedGem {
                gem,
                level: gem.natural_max_level,
                quality: 0,
            }),
        _ => None,
    };
    let mut groups = Vec::new();
    let mut unknown = Vec::new();
    budget.charge_iter(Counter::Iterations, file.skills.len())?;
    for skill in &file.skills {
        let Some(active) = gem(&skill.id) else {
            reserve_items(&mut unknown, 1, budget)?;
            unknown.push(text.lua_tostring(&skill.id, budget)?);
            continue;
        };
        budget.charge_iter(Counter::Iterations, skill.supports.len())?;
        let mut gems = Vec::new();
        reserve_items(&mut gems, 1, budget)?;
        gems.push(active);
        for support in &skill.supports {
            if let Some(support) = gem(support) {
                reserve_items(&mut gems, 1, budget)?;
                gems.push(support);
            } else {
                reserve_items(&mut unknown, 1, budget)?;
                unknown.push(text.lua_tostring(support, budget)?);
            }
        }
        reserve_items(&mut groups, 1, budget)?;
        groups.push(ImportedGroup { gems });
    }
    Ok((groups, unknown))
}

// Lossy UTF-8 conversion of file text, remembering whether any byte was replaced.
#[derive(Default)]
struct Text {
    replaced: bool,
}

impl Text {
    fn utf8(&mut self, bytes: &[u8], budget: &mut RequestBudget) -> Result<String, BuildError> {
        if let Ok(text) = std::str::from_utf8(bytes) {
            return owned(text, budget);
        }
        self.replaced = true;
        budget.reserve_bytes(bytes.len().saturating_mul(3))?;
        Ok(String::from_utf8_lossy(bytes).into_owned())
    }

    // Lua's `tostring`, with `table` standing in for an address.
    fn lua_tostring(
        &mut self,
        value: &Value,
        budget: &mut RequestBudget,
    ) -> Result<String, BuildError> {
        match value {
            Value::Nil => owned("nil", budget),
            Value::Boolean(true) => owned("true", budget),
            Value::Boolean(false) => owned("false", budget),
            Value::Number(x) => {
                budget.reserve_bytes(32)?;
                Ok(tostring(*x))
            }
            Value::String(text) => self.utf8(text, budget),
            Value::Table => owned("table", budget),
        }
    }
}
