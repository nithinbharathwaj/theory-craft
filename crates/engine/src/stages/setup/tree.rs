//! Stage 9: the passive tree's allocated counts, the weapon set and the allocated nodes' mods
//! (design note 0003 §2, §3.3).

// Behaviour reference: src/Modules/CalcSetup.lua calcs.initEnv (lines 1094-1095, 1150-1183, 1822),
// calcs.buildModListForNode (lines 203-414), src/Classes/PassiveSpec.lua Init, ImportFromNodeList,
// SelectClass, SelectAscendClass, ResetNodes, BuildAllDependsAndPaths (lines 1822-1866),
// src/Classes/PassiveTree.lua (lines 428-436), src/Classes/SkillsTab.lua GetSocketGroupWeaponSet,
// src/Classes/ItemsTab.lua Load @ 0ed218c5

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use tc_build::{Element, Node as XmlNode, WeaponSet};
use tc_core::ModSource;
use tc_core::calc::pob_math::lua_table::LuaTable;
use tc_core::model::{ModKind, ModName, Modifier, Tag, TagKind, VarId, VarSet};
use tc_data::{GameData, NodeId, NodeKind};

use super::new_mod::{NewMod, condition, set_source};
use super::tables::{TREE_CLASSES, Tables};
use super::walk::{Walk, walk};
use super::{AllocatedNode, Setup};
use crate::{
    CalcError, DiagnosticKind, InvocationId, LineOrigin, LineProblem, OutFamily, Stage, StageCtx,
    StageId,
};

/// The mods whose effect `buildModListForNode` or `perform` applies and the engine does not model
/// yet, with the mechanic they are reported as. The mods themselves are added.
const NODE_EFFECTS: [(&str, &str); 7] = [
    ("ExtraSkill", "tree.granted_skills"),
    ("CanExplode", "tree.explode"),
    ("SmallPassiveSkillEffect", "tree.small_passive_effect"),
    ("PassiveSkillHasNoEffect", "tree.node_effects"),
    ("AllocatedPassiveSkillHasNoEffect", "tree.node_effects"),
    ("PassiveSkillEffect", "tree.node_effects"),
    ("PassiveSkillHasOtherEffect", "tree.node_effects"),
];

/// The memory reserved per allocated node: the two table models, the node map and the order.
const BYTES_PER_NODE: usize = 96;

/// Adds `Multiplier:AllocatedNotable`, `Multiplier:AllocatedConnectedNotable`,
/// `Condition:WeaponSet<n>`, then every allocated node's mods in PoB's `pairs` order.
pub(super) struct Tree<'d> {
    pub(super) setup: &'d Setup<'d>,
    pub(super) data: &'d GameData,
    pub(super) tables: Tables<'d>,
    pub(super) items: Option<&'d Element>,
    pub(super) source: &'d dyn ModSource,
}

impl fmt::Debug for Tree<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Tree")
            .field("setup", &self.setup)
            .field("items", &self.items)
            .finish_non_exhaustive()
    }
}

impl Stage for Tree<'_> {
    fn id(&self) -> StageId {
        StageId::new("setup.tree")
    }

    fn writes(&self) -> &'static [OutFamily] {
        &[]
    }

    fn run(&self, ctx: &mut StageCtx<'_>, invocation: &InvocationId) -> Result<(), CalcError> {
        let actor = invocation.actor;
        let setup = self.setup;
        let starts = [Some(setup.class_start()), setup.ascendancy_start()];
        let nodes = starts.into_iter().flatten().chain(setup.saved());
        ctx.charge_iter(setup.saved().len().saturating_add(2))?;
        let notables: BTreeSet<_> = nodes
            .filter(|allocated| allocated.node.kind == NodeKind::Notable)
            .map(|allocated| (allocated.node.id, allocated.node.apply_to_armour))
            .collect();
        let armour = notables.iter().filter(|(_, armour)| *armour).count();
        for (name, count) in [
            ("Multiplier:AllocatedNotable", notables.len()),
            ("Multiplier:AllocatedConnectedNotable", armour),
        ] {
            if count > 0 {
                let count = u32::try_from(count).unwrap_or(u32::MAX);
                let modifier = NewMod::new(name, ModKind::Base, f64::from(count));
                ctx.add_mod(actor, modifier.build())?;
            }
        }
        let set = weapon_set(self.items);
        let condition = NewMod::new(&format!("Condition:WeaponSet{set}"), ModKind::Flag, true);
        ctx.add_mod(actor, condition.source("Weapon Set").build())?;
        if !setup.unknown().is_empty() {
            let mechanic = "tree.cluster_nodes";
            ctx.diagnose(DiagnosticKind::Unsupported { mechanic })?;
        }
        let mut reported = Vec::new();
        for allocated in self.order(ctx)? {
            let Some(mods) = self.node_mods(ctx, allocated)? else {
                continue;
            };
            let keystone = (allocated.node.kind == NodeKind::Keystone).then_some("tree.keystones");
            for mechanic in keystone.into_iter().chain(mods.iter().filter_map(effect)) {
                if !reported.contains(&mechanic) {
                    reported.push(mechanic);
                    ctx.diagnose(DiagnosticKind::Unsupported { mechanic })?;
                }
            }
            for modifier in mods {
                ctx.add_mod(actor, modifier)?;
            }
        }
        Ok(())
    }
}

impl<'d> Tree<'d> {
    /// The allocated nodes in `pairs(env.allocNodes)` order. The spec's table starts with the
    /// default class's start node (`Init`); loading the build stores nil for every node but the
    /// start nodes, in ascending id (`ResetNodes`), swaps the start nodes (`SelectClass`,
    /// `SelectAscendClass`) and allocates the saved nodes in order. `initEnv` iterates a copy.
    fn order(&self, ctx: &mut StageCtx<'_>) -> Result<Vec<&'d AllocatedNode<'d>>, CalcError> {
        let setup = self.setup;
        let starts = [Some(setup.class_start()), setup.ascendancy_start()];
        let allocated = starts.into_iter().flatten().chain(setup.saved());
        let count = setup.saved().len().saturating_add(2);
        ctx.charge_iter(self.data.nodes().len().saturating_add(count))?;
        ctx.reserve_bytes(count.saturating_mul(BYTES_PER_NODE))?;
        let by_id: BTreeMap<u32, &AllocatedNode<'d>> = allocated
            .map(|allocated| (allocated.node.id.get(), allocated))
            .collect();
        let dex = self.tables.constant(TREE_CLASSES, "DexClass")?;
        let initial = self
            .data
            .classes()
            .iter()
            .find(|class| f64::from(class.id).total_cmp(&dex).is_eq())
            .ok_or(CalcError::MissingData {
                table: TREE_CLASSES,
                key: "DexClass",
            })?;
        let in_stage = |source| CalcError::LuaTable {
            stage: self.id(),
            source,
        };
        let key =
            |id: NodeId| i32::try_from(id.get()).map_err(|_| tc_core::Error::IntKeyOutOfRange);
        let mut table = LuaTable::new();
        let mut replay = || -> Result<LuaTable, tc_core::Error> {
            table.insert(key(initial.start_node)?)?;
            for node in self.data.nodes() {
                if !matches!(node.kind, NodeKind::ClassStart | NodeKind::AscendancyStart) {
                    table.store_nil(key(node.id)?)?;
                }
            }
            table.store_nil(key(initial.start_node)?)?;
            for allocated in starts.into_iter().flatten().chain(setup.saved()) {
                table.insert(key(allocated.node.id)?)?;
            }
            table.copied()
        };
        let copy = replay().map_err(in_stage)?;
        Ok(copy
            .keys()
            .filter_map(|id| by_id.get(&id.unsigned_abs()).copied())
            .collect())
    }

    /// The mods `buildModListForNode` gives `allocated`: a keystone's own mod, or the mods of
    /// its stat lines and its `ConnectedTo` flags, with the weapon set it is allocated for.
    /// `None` when the mod source has no answer for one of its lines, which is reported.
    fn node_mods(
        &self,
        ctx: &mut StageCtx<'_>,
        allocated: &AllocatedNode<'d>,
    ) -> Result<Option<Vec<Modifier>>, CalcError> {
        let node = allocated.node;
        let mut mods = if node.kind == NodeKind::Keystone {
            allocated.keystone_mod.into_iter().cloned().collect()
        } else {
            let mut mods = match walk(ctx, self.source, allocated.stats)? {
                Walk::Mods(mods) => mods,
                Walk::NotInSource(line) => {
                    ctx.diagnose(DiagnosticKind::ModLine {
                        origin: LineOrigin::TreeNode {
                            node: node.id.get(),
                        },
                        line,
                        problem: LineProblem::NotInSource,
                    })?;
                    return Ok(None);
                }
            };
            let source = format!("Tree:{}", allocated.source.get());
            for modifier in &mut mods {
                set_source(modifier, &source);
            }
            if std::ptr::eq(allocated.stats, &*node.stats) {
                mods.extend(node.mods.iter().filter(|m| is_connected_flag(m)).cloned());
            }
            mods
        };
        let mode = allocated.weapon_set.and_then(|set| match set {
            WeaponSet::First => Some(1),
            WeaponSet::Second => Some(2),
            _ => None,
        });
        for modifier in &mut mods {
            set_weapon_set(modifier, mode);
        }
        Ok(Some(mods))
    }
}

/// A `Condition:ConnectedTo<Class>Start` flag, which the tree adds to a node next to a class
/// start after parsing its stats.
fn is_connected_flag(modifier: &Modifier) -> bool {
    matches!(&modifier.name, ModName::Condition(var) if var.pob_name().starts_with("ConnectedTo"))
}

/// The mechanic `modifier` needs, if the engine does not model it.
fn effect(modifier: &Modifier) -> Option<&'static str> {
    let ModName::Stat(stat) = &modifier.name else {
        return None;
    };
    NODE_EFFECTS
        .iter()
        .find(|(name, _)| *name == stat.pob_name())
        .map(|&(_, mechanic)| mechanic)
}

/// Points the mod's `WeaponSet` conditions at the node's weapon set `mode`, or drops them for a
/// node allocated for both; a node of one set adds the condition when the mod has none.
fn set_weapon_set(modifier: &mut Modifier, mode: Option<u8>) {
    let mut found = false;
    let mut tags = Vec::from(std::mem::take(&mut modifier.tags));
    tags.retain_mut(|tag| {
        let TagKind::Condition(condition) = &mut tag.kind else {
            return true;
        };
        let VarSet::One(var) = &mut condition.vars else {
            return true;
        };
        if !var.pob_name().starts_with("WeaponSet") {
            return true;
        }
        found = true;
        match mode {
            Some(mode) => {
                *var = VarId::from_pob(&format!("WeaponSet{mode}"));
                true
            }
            None => false,
        }
    });
    if !found && let Some(mode) = mode {
        tags.push(Tag {
            kind: condition(&format!("WeaponSet{mode}")),
            global_limit: None,
            unscalable: false,
        });
    }
    modifier.tags = tags.into();
}

/// The value of `element`'s attribute `name`.
fn attr<'e>(element: &'e Element, name: &str) -> Option<&'e str> {
    element
        .attributes
        .iter()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.as_str())
}

/// The weapon set setup applies with no socket group: 2 when the active item set uses the
/// second weapon set, else 1.
fn weapon_set(items: Option<&Element>) -> u8 {
    let Some(items) = items else {
        return 1;
    };
    let second = |element: &Element| attr(element, "useSecondWeaponSet") == Some("true");
    let id = |element: &Element| attr(element, "id").and_then(|id| id.trim().parse::<f64>().ok());
    let sets: Vec<&Element> = items
        .children
        .iter()
        .filter_map(|child| match child {
            XmlNode::Element(element) if element.name == "ItemSet" => Some(element),
            _ => None,
        })
        .collect();
    let active = attr(items, "activeItemSet")
        .and_then(|id| id.trim().parse::<f64>().ok())
        .unwrap_or(1.0);
    let by_id = |wanted: f64| {
        sets.iter()
            .rev()
            .find(|set| id(set).is_some_and(|id| id.total_cmp(&wanted).is_eq()))
    };
    let set = by_id(active).or_else(|| sets.first().and_then(|first| by_id(id(first)?)));
    let uses_second = set.map_or_else(|| second(items), |set| second(set));
    if uses_second { 2 } else { 1 }
}

#[cfg(test)]
mod tests {
    use tc_core::canon;

    use super::*;

    fn decode(tags: &[&str]) -> Modifier {
        let tags: String = tags
            .iter()
            .zip(1..)
            .map(|(tag, index)| format!(r##""#{index}":{tag},"##))
            .collect();
        let json = format!(
            r#"{{{tags}"flags":0,"keywordFlags":0,"name":"Life","type":"BASE","value":1}}"#
        );
        Modifier::try_from(&canon::decode(json.as_bytes()).unwrap()).unwrap()
    }

    #[test]
    fn set_weapon_set_rewrites_drops_or_adds_the_condition() {
        let set1 = r#"{"type":"Condition","var":"WeaponSet1"}"#;
        let set2 = r#"{"type":"Condition","var":"WeaponSet2"}"#;
        let other = r#"{"type":"Condition","var":"Other"}"#;
        let list = r#"{"type":"Condition","varList":["WeaponSet1"]}"#;
        let cases: [(&[&str], _, &[&str]); 4] = [
            (&[set1, other], Some(2), &[set2, other]),
            (&[set1, other, list], None, &[other, list]),
            (&[other], Some(1), &[other, set1]),
            (&[other], None, &[other]),
        ];
        for (tags, mode, want) in cases {
            let mut modifier = decode(tags);
            set_weapon_set(&mut modifier, mode);
            assert_eq!(modifier, decode(want), "{tags:?} {mode:?}");
        }
    }
}
