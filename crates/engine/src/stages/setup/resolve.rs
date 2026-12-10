//! Resolving a build's passive spec against the game data, before any ModDb work (design note
//! 0003 §4).

// Behaviour reference: src/Classes/PassiveSpec.lua Load, SelectClass, SelectAscendClass,
// SwitchAttributeNode, BuildAllDependsAndPaths § switchable nodes @ 0ed218c5

use std::mem::size_of;

use tc_build::{Attribute, Build, InactiveSpecClass, LegacyId, NodeId as SavedNode, WeaponSet};
use tc_core::RequestBudget;
use tc_core::budget::Counter;
use tc_core::model::Modifier;
use tc_data::{Ascendancy, Class, GameData, Node, NodeId, NodeOptions};

use crate::{CalcError, InvalidBuild};

/// A build's passive spec, resolved against the game data.
#[derive(Clone, Debug)]
pub struct Setup<'d> {
    class: &'d Class,
    ascendancy: &'d Ascendancy,
    class_start: AllocatedNode<'d>,
    ascendancy_start: Option<AllocatedNode<'d>>,
    saved: Box<[AllocatedNode<'d>]>,
    unknown: Box<[u32]>,
}

/// An allocated tree node, with the stats it has for the build's class, ascendancy and
/// attribute choices.
#[derive(Clone, Copy, Debug)]
pub struct AllocatedNode<'d> {
    /// The tree node.
    pub node: &'d Node,
    /// Its stat lines: its own, a switchable node's option for the class, or the chosen
    /// attribute's.
    pub stats: &'d [Box<str>],
    /// The id its mods are sourced with, `Tree:<id>`.
    pub source: NodeId,
    /// Its keystone mod; a replaced node has none.
    pub keystone_mod: Option<&'d Modifier>,
    /// The weapon set it is allocated for, if any.
    pub weapon_set: Option<WeaponSet>,
}

impl<'d> Setup<'d> {
    /// The character's class.
    #[must_use]
    pub fn class(&self) -> &'d Class {
        self.class
    }

    /// The character's ascendancy; PoB's index 0, `None`, when it has none.
    #[must_use]
    pub fn ascendancy(&self) -> &'d Ascendancy {
        self.ascendancy
    }

    /// The class's start node, which `SelectClass` allocates.
    #[must_use]
    pub fn class_start(&self) -> &AllocatedNode<'d> {
        &self.class_start
    }

    /// The ascendancy's start node, which `SelectAscendClass` allocates, if it has one.
    #[must_use]
    pub fn ascendancy_start(&self) -> Option<&AllocatedNode<'d>> {
        self.ascendancy_start.as_ref()
    }

    /// The saved nodes the tree has, in saved order, repeats kept.
    #[must_use]
    pub fn saved(&self) -> &[AllocatedNode<'d>] {
        &self.saved
    }

    /// The saved ids that are no tree node, in saved order. PoB makes cluster jewel subgraph
    /// nodes of them, which the engine does not calculate.
    #[must_use]
    pub fn unknown(&self) -> &[u32] {
        &self.unknown
    }
}

/// Resolves `build`'s passive spec against `data` as PoB loads it, charging `budget` for each
/// saved node before reading it.
///
/// # Errors
///
/// [`CalcError::InvalidBuild`] when PoB would refuse the build or the data has no tree for it;
/// [`CalcError::BudgetExceeded`].
pub fn resolve<'d>(
    build: &Build,
    data: &'d GameData,
    budget: &mut RequestBudget,
) -> Result<Setup<'d>, CalcError> {
    let spec = &build.passive_spec;
    let version = spec.tree_version.as_str();
    if data.manifest().tree_version != version {
        return Err(CalcError::InvalidBuild(InvalidBuild::TreeUnavailable {
            version,
        }));
    }
    let class = data
        .classes()
        .iter()
        .find(|class| class.id == spec.class.0)
        .ok_or(CalcError::InvalidBuild(InvalidBuild::UnknownClass {
            class: spec.class.0,
        }))?;
    let ascendancy = match &spec.ascendancy {
        None => class
            .ascendancies
            .iter()
            .find(|ascendancy| ascendancy.index == 0),
        Some(id) => class
            .ascendancies
            .iter()
            .find(|ascendancy| ascendancy.internal_id.as_deref() == Some(id.0.as_str())),
    }
    .ok_or(CalcError::InvalidBuild(InvalidBuild::UnknownAscendancy))?;
    budget.charge_iter(Counter::Iterations, build.inactive_spec_classes.len())?;
    for (index, inactive) in build.inactive_spec_classes.iter().enumerate() {
        check_inactive(inactive, data, version).map_err(|problem| {
            CalcError::InvalidBuild(match problem {
                Inactive::Tree => InvalidBuild::InactiveSpecTree { index },
                Inactive::Class => InvalidBuild::InactiveSpecClass { index },
            })
        })?;
    }

    let resolver = Resolver {
        build,
        data,
        class,
        ascendancy,
    };
    let class_start = resolver
        .node(class.start_node, None)
        .ok_or(CalcError::InvalidBuild(InvalidBuild::UnknownClass {
            class: class.id,
        }))?;
    let ascendancy_start = match ascendancy.start_node {
        Some(start) => Some(
            resolver
                .node(start, None)
                .ok_or(CalcError::InvalidBuild(InvalidBuild::UnknownAscendancy))?,
        ),
        None => None,
    };
    let count = spec.nodes.len();
    budget.charge_iter(Counter::Iterations, count)?;
    budget.reserve_bytes(count.saturating_mul(size_of::<AllocatedNode<'_>>()))?;
    let mut saved = Vec::with_capacity(count);
    let mut unknown = Vec::new();
    for &SavedNode(id) in &spec.nodes {
        let weapon_set = spec.weapon_sets.get(&SavedNode(id)).copied();
        match resolver.node(NodeId::new(id), weapon_set) {
            Some(node) => saved.push(node),
            None => unknown.push(id),
        }
    }
    Ok(Setup {
        class,
        ascendancy,
        class_start,
        ascendancy_start,
        saved: saved.into(),
        unknown: unknown.into(),
    })
}

/// Why an inactive spec makes PoB's load fail.
enum Inactive {
    Tree,
    Class,
}

/// Whether PoB loads `spec`'s class: it skips a spec whose class or ascendancy ends absent, and
/// aborts on a class the tree does not have.
fn check_inactive(
    spec: &InactiveSpecClass,
    data: &GameData,
    version: &str,
) -> Result<(), Inactive> {
    if spec.tree_version != version {
        return Err(Inactive::Tree);
    }
    let is_class = |id: f64| {
        data.classes()
            .iter()
            .any(|class| f64::from(class.id).total_cmp(&id).is_eq())
    };
    let class = match spec.class_internal_id {
        Some(id) if is_class(id) => LegacyId::Number(id),
        _ => spec.class_fallback,
    };
    let names_ascendancy = spec
        .ascendancy_internal_id
        .as_deref()
        .is_some_and(|wanted| {
            data.classes().iter().any(|class| {
                class
                    .ascendancies
                    .iter()
                    .any(|ascendancy| ascendancy.internal_id.as_deref() == Some(wanted))
            })
        });
    if class == LegacyId::Absent
        || (!names_ascendancy && spec.ascendancy_fallback == LegacyId::Absent)
    {
        return Ok(());
    }
    match class {
        LegacyId::Number(id) if is_class(id) => Ok(()),
        _ => Err(Inactive::Class),
    }
}

/// What resolving a node needs.
struct Resolver<'b, 'd> {
    build: &'b Build,
    data: &'d GameData,
    class: &'d Class,
    ascendancy: &'d Ascendancy,
}

impl<'d> Resolver<'_, 'd> {
    /// The tree node `id` with the stats the build gives it, or `None` when the tree has no such
    /// node.
    fn node(&self, id: NodeId, weapon_set: Option<WeaponSet>) -> Option<AllocatedNode<'d>> {
        let node = self.data.node(id)?;
        let own = AllocatedNode {
            node,
            stats: &node.stats,
            source: node.id,
            keystone_mod: node.keystone_mod.as_ref(),
            weapon_set,
        };
        let switched = node
            .switched_to(&self.class.name, Some(&self.ascendancy.name))
            .map_or(own, |option| AllocatedNode {
                stats: &option.stats,
                source: option.id.unwrap_or(node.id),
                keystone_mod: None,
                ..own
            });
        let chosen = self
            .build
            .passive_spec
            .attribute_overrides
            .get(&SavedNode(id.get()))
            .and_then(|attribute| {
                let NodeOptions::Choices(choices) = &node.options else {
                    return None;
                };
                choices.get(match attribute {
                    Attribute::Strength => 0,
                    Attribute::Dexterity => 1,
                    Attribute::Intelligence => 2,
                })
            });
        Some(chosen.map_or(switched, |option| AllocatedNode {
            stats: &option.stats,
            source: node.id,
            keystone_mod: None,
            ..own
        }))
    }
}
