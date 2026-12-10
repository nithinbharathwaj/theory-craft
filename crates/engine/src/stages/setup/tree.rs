//! Stage 9: the passive tree's allocated counts and the weapon set (design note 0003 §2).

// Behaviour reference: src/Modules/CalcSetup.lua calcs.initEnv (lines 1094-1095, 1166-1183),
// src/Classes/PassiveSpec.lua BuildAllDependsAndPaths (lines 1822-1866),
// src/Classes/SkillsTab.lua GetSocketGroupWeaponSet, src/Classes/ItemsTab.lua Load @ 0ed218c5

use std::collections::BTreeSet;

use tc_build::{Element, Node as XmlNode};
use tc_core::model::ModKind;
use tc_data::NodeKind;

use super::Setup;
use super::new_mod::NewMod;
use crate::{CalcError, InvocationId, OutFamily, Stage, StageCtx, StageId};

/// Adds `Multiplier:AllocatedNotable`, `Multiplier:AllocatedConnectedNotable` and
/// `Condition:WeaponSet<n>`.
#[derive(Debug)]
pub(super) struct Tree<'d> {
    pub(super) setup: &'d Setup<'d>,
    pub(super) items: Option<&'d Element>,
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
        ctx.add_mod(actor, condition.source("Weapon Set").build())
    }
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
