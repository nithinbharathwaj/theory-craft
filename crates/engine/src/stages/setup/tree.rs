//! Stage 9: the passive tree's allocated counts, the weapon set and the allocated nodes' mods
//! (design note 0003 §2, §3.3).

// Behaviour reference: src/Modules/CalcSetup.lua calcs.initEnv (lines 1094-1095, 1150-1183, 1822),
// calcs.buildModListForNode (lines 203-414), src/Classes/PassiveSpec.lua Init, ImportFromNodeList,
// SelectClass, SelectAscendClass, ResetNodes, BuildAllDependsAndPaths (lines 1822-1866),
// src/Classes/PassiveTree.lua (lines 428-436), src/Classes/SkillsTab.lua GetSocketGroupWeaponSet,
// src/Classes/ItemsTab.lua Load @ 0ed218c5

use std::fmt;

use tc_build::{Element, Node as XmlNode};
use tc_core::ModSource;
use tc_core::calc::pob_math::lua::{Scalar, tonumber};
use tc_core::model::{ModKind, ModName, Modifier, Tag, TagKind, VarId, VarSet};
use tc_data::NodeKind;

use super::new_mod::{NewMod, condition, set_source};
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

/// Adds `Multiplier:AllocatedNotable`, `Multiplier:AllocatedConnectedNotable`,
/// `Condition:WeaponSet<n>`, then every allocated node's mods in PoB's `pairs` order.
pub(super) struct Tree<'d> {
    pub(super) setup: &'d Setup<'d>,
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
        let notables = setup.notables();
        for (name, count) in [
            ("Multiplier:AllocatedNotable", notables.all),
            ("Multiplier:AllocatedConnectedNotable", notables.armour),
        ] {
            if count > 0 {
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
        for &mechanic in setup.unsupported() {
            ctx.diagnose(DiagnosticKind::Unsupported { mechanic })?;
        }
        if !setup.pruned().is_empty() {
            ctx.diagnose(DiagnosticKind::PrunedNodes {
                nodes: setup.pruned().into(),
            })?;
        }
        ctx.charge_iter(setup.allocated().len())?;
        let mut reported = Vec::new();
        for allocated in setup.allocated() {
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
        let Some(mode) = allocated.alloc_mode() else {
            let mechanic = "tree.weapon_sets";
            ctx.diagnose(DiagnosticKind::Unsupported { mechanic })?;
            return Ok(Some(mods));
        };
        if mods.iter().any(Modifier::is_gapped) {
            let mechanic = "tree.gapped_tags";
            ctx.diagnose(DiagnosticKind::Unsupported { mechanic })?;
            return Ok(Some(mods));
        }
        let mode = (mode > 0).then_some(mode);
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

/// Lua's `tonumber` on an optional attribute: `None` where Lua gives nil.
fn lua_number(text: Option<&str>) -> Option<f64> {
    text.and_then(|text| tonumber(Scalar::String(text.as_bytes())))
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
    let id = |element: &Element| lua_number(attr(element, "id"));
    let sets: Vec<&Element> = items
        .children
        .iter()
        .filter_map(|child| match child {
            XmlNode::Element(element) if element.name == "ItemSet" => Some(element),
            _ => None,
        })
        .collect();
    let active = lua_number(attr(items, "activeItemSet")).unwrap_or(1.0);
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
