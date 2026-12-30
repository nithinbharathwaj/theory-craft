//! Passive tree nodes, with the mods PoB parsed from their stat lines.

use std::fmt;

use tc_core::canon::CanonKey;
use tc_core::model::Modifier;

use crate::error::RecordProblem;
use crate::jewel::RadiusIndex;
use crate::read::{At, Problem};

/// A passive tree node id, PoB's `node.id`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct NodeId(u32);

impl NodeId {
    /// The node with PoB id `id`.
    #[must_use]
    pub const fn new(id: u32) -> Self {
        Self(id)
    }

    /// PoB's id.
    #[must_use]
    pub const fn get(self) -> u32 {
        self.0
    }
}

impl fmt::Display for NodeId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

/// A variant's id within its multiple-choice variant node, PoB's `effectId`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct EffectId(u32);

impl EffectId {
    /// The variant with PoB effect id `id`.
    #[must_use]
    pub const fn new(id: u32) -> Self {
        Self(id)
    }

    /// PoB's effect id.
    #[must_use]
    pub const fn get(self) -> u32 {
        self.0
    }
}

impl fmt::Display for EffectId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

/// What a node is, PoB's `node.type`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum NodeKind {
    /// A small passive (`Normal`).
    Normal,
    /// A notable passive (`Notable`).
    Notable,
    /// A keystone (`Keystone`).
    Keystone,
    /// A jewel socket (`Socket`).
    JewelSocket,
    /// A class's starting node (`ClassStart`).
    ClassStart,
    /// An ascendancy's starting node (`AscendClassStart`).
    AscendancyStart,
    /// A node that is only art and cannot be allocated (`OnlyImage`).
    ImageOnly,
}

impl NodeKind {
    /// PoB's name of the kind, its `node.type`.
    #[must_use]
    pub fn pob_name(self) -> &'static str {
        match self {
            Self::Normal => "Normal",
            Self::Notable => "Notable",
            Self::Keystone => "Keystone",
            Self::JewelSocket => "Socket",
            Self::ClassStart => "ClassStart",
            Self::AscendancyStart => "AscendClassStart",
            Self::ImageOnly => "OnlyImage",
        }
    }

    /// The kind PoB names `name`, if any.
    #[must_use]
    pub fn from_pob(name: &str) -> Option<Self> {
        Some(match name {
            "Normal" => Self::Normal,
            "Notable" => Self::Notable,
            "Keystone" => Self::Keystone,
            "Socket" => Self::JewelSocket,
            "ClassStart" => Self::ClassStart,
            "AscendClassStart" => Self::AscendancyStart,
            "OnlyImage" => Self::ImageOnly,
            _ => return None,
        })
    }
}

/// The kind of jewel socket a node is, from the tree's socket flags; PoB's item sockets are the
/// nodes of type `Socket` and those with `containJewelSocket`.
// Behaviour reference: src/Classes/ItemsTab.lua ItemsTabClass:Init § socketOrder,
// IsItemValidForSlot § Jewel, src/Classes/PassiveTree.lua § charmSocket @ 868135ae
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum JewelSocket {
    /// A plain socket, which takes any jewel.
    Jewel,
    /// A socket the tree marks `sinister`, which takes no unique and applies no radius.
    Sinister,
    /// A socket named `Charm Socket`, which takes only charms.
    Charm,
    /// A node with `containJewelSocket`, which takes only plain non-unique jewels.
    Contained,
}

/// The typed paths, with `*` for any one key, at which [`Node`] reads mods from a node record.
/// Every one must be a mod path of the dump (`docs/design/crosscheck.md` §15), so that each mod
/// this crate loads was round-tripped when the data was generated.
pub const NODE_MOD_PATHS: [&str; 3] = ["/keystoneMod", "/modList/*", "/options/*/modList/*"];

/// A passive tree node as PoB holds it after loading the tree.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct Node {
    /// The node's id.
    pub id: NodeId,
    /// What the node is.
    pub kind: NodeKind,
    /// The node's name.
    pub name: Box<str>,
    /// The ascendancy the node belongs to, PoB's `node.ascendancyName`; `None` for a node of the
    /// main tree.
    pub ascendancy: Option<Box<str>>,
    /// Whether the node is an attribute node, PoB's `node.isAttribute`, whose stats the player
    /// picks from [`NodeOptions::Choices`].
    pub is_attribute: bool,
    /// Whether the node counts towards `Multiplier:AllocatedConnectedNotable`, the tree's
    /// `applyToArmour`.
    pub apply_to_armour: bool,
    /// The node's stat lines, PoB's `node.sd`, in order.
    pub stats: Box<[Box<str>]>,
    /// The mods of the fully parsed stat lines, PoB's `node.modList`, in PoB's insertion order.
    pub mods: Box<[Modifier]>,
    /// A keystone's own mod, PoB's `node.keystoneMod`.
    pub keystone_mod: Option<Modifier>,
    /// The alternative stats the node can take instead of its own.
    pub options: NodeOptions,
    /// The nodes connected to this one, ascending by id.
    pub linked: Box<[NodeId]>,
    /// Whether the node counts as connected without a path to a start node, the tree's
    /// `isFreeAllocate`.
    pub free_allocate: bool,
    /// The nodes whose deallocation deallocates this one, the tree's `unlockConstraint.nodes`,
    /// in the tree's order.
    pub unlock_constraint: Box<[NodeId]>,
    /// The variant choice the node is shown for, the tree's `variantRequirement`; `None` for a
    /// node that is always shown.
    pub variant_requirement: Option<VariantRequirement>,
    /// For a socket or keystone, the nodes in each jewel radius around it, PoB's
    /// `nodesInRadius`, in radius index order and each ascending by id; empty for other nodes.
    pub nodes_in_radius: Box<[Box<[NodeId]>]>,
    /// The kind of jewel socket the node is, `None` for a node that holds no jewel.
    pub socket: Option<JewelSocket>,
}

/// The variant choice a node needs to be shown and stay allocated, the tree's
/// `variantRequirement`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct VariantRequirement {
    /// The multiple-choice variant node whose choice decides, the tree's `nodeId`.
    pub node: NodeId,
    /// The variant that node must have, the tree's `effectId`; `None` for a requirement no
    /// choice meets.
    pub effect: Option<EffectId>,
}

// Behaviour reference: Classes/PassiveSpec.lua PassiveSpec:IsNodeVariantVisible and its callers
// § variantRequirement (lines 974-979, 1004, 1051, 1572, 1612) @ 868135ae
impl VariantRequirement {
    /// Whether the requirement is met when its parent [`node`](Self::node) is allocated or not
    /// and has the chosen variant `parent_choice`: only when the requirement names an effect,
    /// the parent is allocated and its choice is that effect. A node whose requirement is not
    /// met is deallocated and is never a path target or step.
    #[must_use]
    pub fn is_met(self, parent_allocated: bool, parent_choice: Option<EffectId>) -> bool {
        parent_allocated && self.effect.is_some() && parent_choice == self.effect
    }
}

/// The alternatives a node offers in place of its own stats, PoB's `node.options`.
///
/// A node record whose `options` is the empty table is rejected: PoB gives no node an empty
/// options table at the pin, and no form has a meaning for one.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum NodeOptions {
    /// The node has no alternatives.
    None,
    /// The player picks one, such as an attribute node's Strength, Dexterity or Intelligence.
    Choices(Box<[NodeOption]>),
    /// A switchable node (PoB's `isSwitchable`): the stats it has for a character of the named
    /// class or ascendancy, in name order. [`Node::switched_to`] applies PoB's precedence.
    Switchable(Box<[(Box<str>, NodeOption)]>),
    /// A multiple-choice variant node (the tree's `isMultipleChoiceVariant`): the variants the
    /// player picks from, each with its effect id, in the tree's order. The first is the one PoB
    /// gives the node when it is allocated without a choice. [`Node::variant`] finds one.
    Variants(Box<[(EffectId, NodeOption)]>),
}

/// One alternative of [`NodeOptions`].
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct NodeOption {
    /// The option's own id in the tree, if it has one. PoB sources a switchable option's mods
    /// `Tree:<id>` with it.
    pub id: Option<NodeId>,
    /// The alternative's stat lines, in order.
    pub stats: Box<[Box<str>]>,
    /// The mods of its fully parsed stat lines, in PoB's insertion order.
    pub mods: Box<[Modifier]>,
}

impl Node {
    /// Reads a node record of the nodes file.
    pub(crate) fn read(at: &At<'_>) -> Result<Self, Problem> {
        let kind_at = at.field("type")?;
        let Some(kind) = NodeKind::from_pob(kind_at.str()?) else {
            return kind_at.fail(RecordProblem::UnknownNodeKind);
        };
        let keystone_mod = match at.opt_field("keystoneMod")? {
            Some(keystone) => Some(keystone.modifier()?),
            None => None,
        };
        let (stats, mods) = stat_fields(at)?;
        let tree = at.field("tree")?;
        let ascendancy = match tree.opt_field("ascendancyName")? {
            Some(name) => Some(name.text()?),
            None => None,
        };
        let flag = |name| -> Result<bool, Problem> {
            tree.opt_field(name)?.map_or(Ok(false), |flag| flag.bool())
        };
        let name = tree.field("name")?.text()?;
        let flags = (
            kind == NodeKind::JewelSocket,
            flag("sinister")?,
            flag("containJewelSocket")?,
        );
        let charm = &*name == "Charm Socket";
        let socket = match flags {
            (false, false, false) => None,
            (true, false, false) if charm => Some(JewelSocket::Charm),
            (true, false, false) => Some(JewelSocket::Jewel),
            (true, true, false) if !charm => Some(JewelSocket::Sinister),
            (false, false, true) => Some(JewelSocket::Contained),
            _ => return tree.fail(RecordProblem::SocketKind),
        };
        Ok(Self {
            id: NodeId(at.field("id")?.u32()?),
            kind,
            name,
            ascendancy,
            is_attribute: flag("isAttribute")?,
            apply_to_armour: flag("applyToArmour")?,
            stats,
            mods,
            keystone_mod,
            options: NodeOptions::read(at, &tree)?,
            linked: at.field("linkedId")?.list(|id| id.u32().map(NodeId))?,
            free_allocate: flag("isFreeAllocate")?,
            unlock_constraint: match tree.opt_field("unlockConstraint")? {
                Some(constraint) => constraint.field("nodes")?.list(|id| id.u32().map(NodeId))?,
                None => Box::default(),
            },
            variant_requirement: match tree.opt_field("variantRequirement")? {
                Some(requirement) => Some(VariantRequirement::read(&requirement)?),
                None => None,
            },
            nodes_in_radius: match at.opt_field("nodesInRadius")? {
                Some(radii) => radii.list(|ids| ids.list(|id| id.u32().map(NodeId)))?,
                None => Box::default(),
            },
            socket,
        })
    }

    /// The nodes in radius `index` around the node, ascending by id; `None` when PoB gives the
    /// node no such radius.
    #[must_use]
    pub fn in_radius(&self, index: RadiusIndex) -> Option<&[NodeId]> {
        let at = usize::try_from(index.get().checked_sub(1)?).ok()?;
        self.nodes_in_radius.get(at).map(|ids| &**ids)
    }

    /// The variant of effect `effect` of a multiple-choice variant node; `None` when the node
    /// has no such variant or is not a variant node.
    #[must_use]
    pub fn variant(&self, effect: EffectId) -> Option<&NodeOption> {
        let NodeOptions::Variants(variants) = &self.options else {
            return None;
        };
        variants
            .iter()
            .find(|(id, _)| *id == effect)
            .map(|(_, option)| option)
    }
}

impl VariantRequirement {
    fn read(at: &At<'_>) -> Result<Self, Problem> {
        Ok(Self {
            node: NodeId(at.field("nodeId")?.u32()?),
            effect: match at.opt_field("effectId")? {
                Some(effect) => Some(EffectId(effect.u32()?)),
                None => None,
            },
        })
    }
}

// Behaviour reference: Classes/PassiveSpec.lua PassiveSpec:BuildAllDependsAndPaths § switchable
// nodes @ 0ed218c5
impl Node {
    /// The option a switchable node takes for a character of `class` and `ascendancy`, as PoB
    /// replaces it: the option named by the class if there is one, else the one named by the
    /// ascendancy. `None` when neither is named, or the node is not switchable; the node then
    /// keeps its own stats.
    #[must_use]
    pub fn switched_to(&self, class: &str, ascendancy: Option<&str>) -> Option<&NodeOption> {
        let NodeOptions::Switchable(named) = &self.options else {
            return None;
        };
        let find = |wanted: &str| {
            named
                .iter()
                .find(|(name, _)| &**name == wanted)
                .map(|(_, option)| option)
        };
        find(class).or_else(|| ascendancy.and_then(find))
    }
}

impl NodeOptions {
    /// Every option, of whichever form, in its form's order.
    pub fn iter(&self) -> impl Iterator<Item = &NodeOption> {
        let (choices, named, variants): (&[_], &[_], &[_]) = match self {
            Self::None => (&[], &[], &[]),
            Self::Choices(choices) => (choices, &[], &[]),
            Self::Switchable(named) => (&[], named, &[]),
            Self::Variants(variants) => (&[], &[], variants),
        };
        choices
            .iter()
            .chain(named.iter().map(|(_, option)| option))
            .chain(variants.iter().map(|(_, option)| option))
    }

    /// Reads the node's computed `options`, each with its id from the tree's own `options`.
    fn read(node: &At<'_>, tree: &At<'_>) -> Result<Self, Problem> {
        if let Some(variant) = tree.opt_field("isMultipleChoiceVariant")?
            && variant.bool()?
        {
            return Self::read_variants(&node.field("options")?, &tree.field("options")?);
        }
        let Some(options) = node.opt_field("options")? else {
            return Ok(Self::None);
        };
        let tree_options = tree.opt_field("options")?;
        let Ok(named) = options.entries() else {
            let items = options.items()?;
            let ids = match &tree_options {
                Some(list) => list.list(|option| option_id(Some(option)))?,
                None => vec![None; items.len()].into(),
            };
            if ids.len() != items.len() {
                return options.fail(RecordProblem::OptionCount);
            }
            let choices = items
                .iter()
                .zip(ids)
                .map(|(option, id)| NodeOption::read(option, id))
                .collect::<Result<_, _>>()?;
            return Ok(Self::Choices(choices));
        };
        if named.is_empty() {
            return options.fail(RecordProblem::WrongType);
        }
        let named = named
            .iter()
            .map(|(key, option)| match key {
                CanonKey::Str(name) => {
                    let tree_option = match &tree_options {
                        Some(named) => named.opt_field(name.as_str())?,
                        None => None,
                    };
                    let id = option_id(tree_option.as_ref())?;
                    Ok((Box::from(name.as_str()), NodeOption::read(option, id)?))
                }
                CanonKey::Int(_) => option.fail(RecordProblem::WrongType),
            })
            .collect::<Result<_, _>>()?;
        Ok(Self::Switchable(named))
    }

    /// Reads a multiple-choice variant node's options, each with the `effectId` of the tree
    /// option at its position.
    fn read_variants(options: &At<'_>, tree_options: &At<'_>) -> Result<Self, Problem> {
        let items = options.items()?;
        if items.is_empty() {
            return options.fail(RecordProblem::WrongType);
        }
        let tree_items = tree_options.items()?;
        if tree_items.len() != items.len() {
            return options.fail(RecordProblem::OptionCount);
        }
        let mut variants: Vec<(EffectId, NodeOption)> = Vec::with_capacity(items.len());
        for (option, tree_option) in items.iter().zip(&tree_items) {
            let effect_at = tree_option.field("effectId")?;
            let effect = EffectId(effect_at.u32()?);
            if variants.iter().any(|(seen, _)| *seen == effect) {
                return effect_at.fail(RecordProblem::RepeatedEffect);
            }
            let id = option_id(Some(tree_option))?;
            variants.push((effect, NodeOption::read(option, id)?));
        }
        Ok(Self::Variants(variants.into()))
    }
}

impl NodeOption {
    fn read(at: &At<'_>, id: Option<NodeId>) -> Result<Self, Problem> {
        let (stats, mods) = stat_fields(at)?;
        Ok(Self { id, stats, mods })
    }
}

/// A node's or option's stat lines and the mods of its fully parsed lines.
type StatFields = (Box<[Box<str>]>, Box<[Modifier]>);

/// The stat lines and mods of a node or option table.
fn stat_fields(at: &At<'_>) -> Result<StatFields, Problem> {
    Ok((
        at.field("sd")?.list(At::text)?,
        at.field("modList")?.list(At::modifier)?,
    ))
}

/// The `id` of a tree option, if it has one.
fn option_id(option: Option<&At<'_>>) -> Result<Option<NodeId>, Problem> {
    match option {
        Some(option) => option
            .opt_field("id")?
            .map(|id| id.u32().map(NodeId::new))
            .transpose(),
        None => Ok(None),
    }
}

#[cfg(test)]
mod tests {
    use tc_core::canon;

    use super::*;

    const LIFE: &str = r#"{"flags":0,"keywordFlags":0,"name":"Life","type":"BASE","value":10}"#;
    const KEYSTONE: &str =
        r#"{"flags":0,"keywordFlags":0,"name":"Keystone","type":"LIST","value":"Iron Reflexes"}"#;
    const EMPTY: &str = r#"{"$t":"empty"}"#;

    fn record(fields: &str) -> String {
        format!(
            r#"{{"id":3,"linkedId":[1,2],"modList":[{LIFE}],"sd":["+10 to Life"],{fields}"tree":{{"name":"Iron Reflexes"}},"type":"Keystone"}}"#
        )
    }

    fn read(text: &str) -> Result<Node, Problem> {
        Node::read(&At::root(&canon::decode(text.as_bytes()).unwrap()))
    }

    fn modifier(text: &str) -> Modifier {
        Modifier::try_from(&canon::decode(text.as_bytes()).unwrap()).unwrap()
    }

    fn option(stats: &[&str], mods: &[&str]) -> NodeOption {
        NodeOption {
            id: None,
            stats: stats.iter().map(|&line| Box::from(line)).collect(),
            mods: mods.iter().map(|&text| modifier(text)).collect(),
        }
    }

    #[test]
    fn read_keystone_gives_every_field() {
        let node = read(&record(&format!(r#""keystoneMod":{KEYSTONE},"#))).unwrap();
        let want = Node {
            id: NodeId::new(3),
            kind: NodeKind::Keystone,
            name: "Iron Reflexes".into(),
            ascendancy: None,
            is_attribute: false,
            apply_to_armour: false,
            stats: Box::new(["+10 to Life".into()]),
            mods: Box::new([modifier(LIFE)]),
            keystone_mod: Some(modifier(KEYSTONE)),
            options: NodeOptions::None,
            linked: Box::new([NodeId::new(1), NodeId::new(2)]),
            free_allocate: false,
            unlock_constraint: Box::default(),
            variant_requirement: None,
            nodes_in_radius: Box::default(),
            socket: None,
        };
        assert_eq!(node, want);
        let tree = r#"{"isFreeAllocate":true,"name":"Iron Reflexes","unlockConstraint":{"ascendancy":"Oracle","nodes":[9,4]}}"#;
        let text = record("").replace(r#"{"name":"Iron Reflexes"}"#, tree);
        let node = read(&text).unwrap();
        assert!(node.free_allocate);
        assert_eq!(*node.unlock_constraint, [NodeId::new(9), NodeId::new(4)]);
    }

    fn with_tree(fields: &str, tree: &str) -> String {
        record(fields).replace(r#"{"name":"Iron Reflexes"}"#, tree)
    }

    fn variant_record(tree_options: &str) -> String {
        let options = format!(
            r#""options":[{{"modList":[{LIFE}],"sd":["b"]}},{{"modList":{EMPTY},"sd":["a"]}}],"#
        );
        let tree = format!(
            r#"{{"isMultipleChoiceVariant":true,"name":"Iron Reflexes","options":{tree_options}}}"#
        );
        with_tree(&options, &tree)
    }

    #[test]
    fn read_variant_options_keeps_their_effects_in_tree_order() {
        let node = read(&variant_record(r#"[{"effectId":9},{"effectId":4}]"#)).unwrap();
        let want = [
            (EffectId::new(9), option(&["b"], &[LIFE])),
            (EffectId::new(4), option(&["a"], &[])),
        ];
        assert_eq!(node.options, NodeOptions::Variants(Box::new(want)));
        let stats = |effect| {
            node.variant(EffectId::new(effect))
                .map(|option| &*option.stats[0])
        };
        assert_eq!((stats(4), stats(9), stats(5)), (Some("a"), Some("b"), None));
        assert_eq!(node.variant_requirement, None);
    }

    #[test]
    fn read_variant_option_without_a_unique_integer_effect_is_a_problem() {
        let cases = [
            (
                r#"[{"effectId":9},{"name":"x"}]"#,
                "/tree/options/#2/effectId missing field",
            ),
            (
                r#"[{"effectId":9},{"effectId":9}]"#,
                "/tree/options/#2/effectId repeated effect id",
            ),
            (
                r#"[{"effectId":9},{"effectId":1.5}]"#,
                "/tree/options/#2/effectId wrong value type",
            ),
            (
                r#"[{"effectId":9}]"#,
                "/options option count differs from the tree's",
            ),
        ];
        for (tree_options, want) in cases {
            let Problem { path, problem } = read(&variant_record(tree_options)).unwrap_err();
            assert_eq!(format!("{path} {problem}"), want, "{tree_options}");
        }
        let tree =
            r#"{"isMultipleChoiceVariant":true,"name":"Iron Reflexes","options":[{"effectId":9}]}"#;
        let Problem { path, problem } = read(&with_tree("", tree)).unwrap_err();
        assert_eq!(format!("{path} {problem}"), "/options missing field");
        let tree = format!(
            r#"{{"isMultipleChoiceVariant":true,"name":"Iron Reflexes","options":{EMPTY}}}"#
        );
        let Problem { path, problem } =
            read(&with_tree(&format!(r#""options":{EMPTY},"#), &tree)).unwrap_err();
        assert_eq!(format!("{path} {problem}"), "/options wrong value type");
    }

    #[test]
    fn read_variant_requirement_with_and_without_an_effect() {
        let requirement = |tree: &str| read(&with_tree("", tree)).unwrap().variant_requirement;
        assert_eq!(
            requirement(
                r#"{"name":"Iron Reflexes","variantRequirement":{"effectId":7,"nodeId":635}}"#
            ),
            Some(VariantRequirement {
                node: NodeId::new(635),
                effect: Some(EffectId::new(7))
            })
        );
        assert_eq!(
            requirement(r#"{"name":"Iron Reflexes","variantRequirement":{"nodeId":635}}"#),
            Some(VariantRequirement {
                node: NodeId::new(635),
                effect: None
            })
        );
        let cases = [
            (
                r#"{"effectId":7}"#,
                "/tree/variantRequirement/nodeId missing field",
            ),
            (
                r#"{"effectId":1.5,"nodeId":635}"#,
                "/tree/variantRequirement/effectId wrong value type",
            ),
            (
                r#"{"effectId":"7","nodeId":635}"#,
                "/tree/variantRequirement/effectId wrong value type",
            ),
            (
                r#"{"effectId":-1,"nodeId":635}"#,
                "/tree/variantRequirement/effectId wrong value type",
            ),
        ];
        for (requirement, want) in cases {
            let tree = format!(r#"{{"name":"Iron Reflexes","variantRequirement":{requirement}}}"#);
            let Problem { path, problem } = read(&with_tree("", &tree)).unwrap_err();
            assert_eq!(format!("{path} {problem}"), want, "{requirement}");
        }
    }

    #[test]
    fn is_met_only_when_the_parent_is_allocated_with_the_required_effect() {
        let wanted = Some(EffectId::new(7));
        let other = Some(EffectId::new(8));
        let with_effect = VariantRequirement {
            node: NodeId::new(635),
            effect: wanted,
        };
        let without_effect = VariantRequirement {
            effect: None,
            ..with_effect
        };
        let cases = [
            (with_effect, true, wanted, true),
            (with_effect, true, other, false),
            (with_effect, true, None, false),
            (with_effect, false, wanted, false),
            (with_effect, false, other, false),
            (with_effect, false, None, false),
            (without_effect, true, None, false),
            (without_effect, true, wanted, false),
            (without_effect, false, None, false),
            (without_effect, false, wanted, false),
        ];
        for (requirement, allocated, choice, want) in cases {
            assert_eq!(
                requirement.is_met(allocated, choice),
                want,
                "{requirement:?} {allocated} {choice:?}"
            );
        }
    }

    #[test]
    fn options_iter_gives_every_option_of_each_form_in_order() {
        let (a, b) = (option(&["a"], &[]), option(&["b"], &[]));
        let forms = [
            NodeOptions::None,
            NodeOptions::Choices(Box::new([a.clone(), b.clone()])),
            NodeOptions::Switchable(Box::new([("x".into(), a.clone()), ("y".into(), b.clone())])),
            NodeOptions::Variants(Box::new([
                (EffectId::new(2), a.clone()),
                (EffectId::new(1), b.clone()),
            ])),
        ];
        for (options, want) in forms
            .iter()
            .zip([vec![], vec![&a, &b], vec![&a, &b], vec![&a, &b]])
        {
            assert_eq!(options.iter().collect::<Vec<_>>(), want, "{options:?}");
        }
    }

    #[test]
    fn read_options_keeps_their_form_and_order() {
        let choices = format!(
            r#""options":[{{"modList":[{LIFE}],"sd":["b"]}},{{"modList":{EMPTY},"sd":["a"]}}],"#
        );
        let want = [option(&["b"], &[LIFE]), option(&["a"], &[])];
        let node = read(&record(&choices)).unwrap();
        assert_eq!(node.options, NodeOptions::Choices(Box::new(want)));
        let named = format!(r#""options":{{"Lich":{{"modList":{EMPTY},"sd":{EMPTY}}}}},"#);
        let node = read(&record(&named)).unwrap();
        let want = NodeOptions::Switchable(Box::new([("Lich".into(), option(&[], &[]))]));
        assert_eq!(node.options, want);
    }

    #[test]
    fn read_options_takes_their_ids_from_the_tree() {
        let choices = format!(
            r#""options":[{{"modList":{EMPTY},"sd":["a"]}},{{"modList":{EMPTY},"sd":["b"]}}],"#
        );
        let tree = r#"{"name":"Iron Reflexes","options":[{"id":7},{"name":"no id"}]}"#;
        let text = record(&choices).replace(r#"{"name":"Iron Reflexes"}"#, tree);
        let NodeOptions::Choices(options) = read(&text).unwrap().options else {
            panic!("choices");
        };
        let ids: Vec<_> = options.iter().map(|option| option.id).collect();
        assert_eq!(ids, [Some(NodeId::new(7)), None]);
        let short = r#"{"name":"Iron Reflexes","options":[{"id":7}]}"#;
        let text = record(&choices).replace(r#"{"name":"Iron Reflexes"}"#, short);
        let Problem { path, problem } = read(&text).unwrap_err();
        assert_eq!(
            format!("{path} {problem}"),
            "/options option count differs from the tree's"
        );
        let named = format!(r#""options":{{"Lich":{{"modList":{EMPTY},"sd":{EMPTY}}}}},"#);
        let tree = r#"{"name":"Iron Reflexes","options":{"Lich":{"id":25740}}}"#;
        let text = record(&named).replace(r#"{"name":"Iron Reflexes"}"#, tree);
        let node = read(&text).unwrap();
        assert_eq!(
            node.switched_to("Lich", None).and_then(|option| option.id),
            Some(NodeId::new(25740))
        );
    }

    #[test]
    fn read_apply_to_armour_defaults_to_false() {
        let tree = r#"{"applyToArmour":true,"name":"Iron Reflexes"}"#;
        let text = record("").replace(r#"{"name":"Iron Reflexes"}"#, tree);
        assert!(read(&text).unwrap().apply_to_armour);
        assert!(!read(&record("")).unwrap().apply_to_armour);
    }

    #[test]
    fn read_ascendancy_attribute_node_keeps_both_fields() {
        let tree = r#"{"ascendancyName":"Titan","isAttribute":true,"name":"Iron Reflexes"}"#;
        let text = record("").replace(r#"{"name":"Iron Reflexes"}"#, tree);
        let node = read(&text).unwrap();
        assert_eq!(
            (node.ascendancy.as_deref(), node.is_attribute),
            (Some("Titan"), true)
        );
    }

    #[test]
    fn read_socket_kind_follows_the_tree_flags_and_name() {
        let node = |kind: &str, tree: &str| {
            let text = record("")
                .replace(r#""type":"Keystone""#, &format!(r#""type":"{kind}""#))
                .replace(r#"{"name":"Iron Reflexes"}"#, tree);
            read(&text).map(|node| node.socket)
        };
        let cases = [
            ("Keystone", r#"{"name":"Iron Reflexes"}"#, None),
            (
                "Socket",
                r#"{"name":"Jewel Socket"}"#,
                Some(JewelSocket::Jewel),
            ),
            (
                "Socket",
                r#"{"name":"Charm Socket"}"#,
                Some(JewelSocket::Charm),
            ),
            (
                "Socket",
                r#"{"name":"a","sinister":true}"#,
                Some(JewelSocket::Sinister),
            ),
            (
                "Notable",
                r#"{"containJewelSocket":true,"name":"a"}"#,
                Some(JewelSocket::Contained),
            ),
        ];
        for (kind, tree, want) in cases {
            assert_eq!(node(kind, tree).unwrap(), want, "{kind} {tree}");
        }
        for (kind, tree) in [
            ("Notable", r#"{"name":"a","sinister":true}"#),
            ("Socket", r#"{"containJewelSocket":true,"name":"a"}"#),
            ("Socket", r#"{"name":"Charm Socket","sinister":true}"#),
        ] {
            let Problem { path, problem } = node(kind, tree).unwrap_err();
            assert_eq!(format!("{path} {problem}"), "/tree socket flags conflict");
        }
    }

    #[test]
    fn switched_to_prefers_the_class_then_the_ascendancy() {
        let named = format!(
            r#""options":{{"Lich":{{"modList":{EMPTY},"sd":["lich"]}},"Witch":{{"modList":{EMPTY},"sd":["witch"]}}}},"#
        );
        let node = read(&record(&named)).unwrap();
        let stats = |option: Option<&NodeOption>| option.map(|option| option.stats[0].to_string());
        assert_eq!(
            stats(node.switched_to("Witch", Some("Lich"))).as_deref(),
            Some("witch")
        );
        assert_eq!(
            stats(node.switched_to("Sorceress", Some("Lich"))).as_deref(),
            Some("lich")
        );
        assert_eq!(stats(node.switched_to("Sorceress", None)), None);
        let choices = record(&format!(r#""options":[{{"modList":{EMPTY},"sd":["a"]}}],"#));
        assert_eq!(read(&choices).unwrap().switched_to("a", Some("a")), None);
    }

    #[test]
    fn read_node_that_breaks_its_shape_is_a_problem_at_its_path() {
        let options = r##""options":{"#2":{"modList":{"$t":"empty"},"sd":{"$t":"empty"}}},"##;
        let cases = [
            (record("").replace(r#""id":3,"#, ""), "/id missing field"),
            (
                record("").replace(r#""id":3"#, r#""id":-3"#),
                "/id wrong value type",
            ),
            (
                record("").replace("Keystone", "Mastery"),
                "/type unknown node type",
            ),
            (
                record("").replace("[1,2]", "[1.5]"),
                "/linkedId/#1 wrong value type",
            ),
            (
                record("").replace(r#"["+10 to Life"]"#, "[10]"),
                "/sd/#1 wrong value type",
            ),
            (
                record("").replace("BASE", "Base"),
                "/modList/#1 invalid mod",
            ),
            (record(r#""keystoneMod":1,"#), "/keystoneMod invalid mod"),
            (record(options), "/options/#2 wrong value type"),
            (
                record(&format!(r#""options":{EMPTY},"#)),
                "/options wrong value type",
            ),
            (
                record("").replace(r#"{"name":"Iron"#, r#"{"isAttribute":1,"name":"Iron"#),
                "/tree/isAttribute wrong value type",
            ),
        ];
        for (text, want) in cases {
            let Problem { path, problem } = read(&text).unwrap_err();
            assert_eq!(format!("{path} {problem}"), want, "{text}");
        }
    }

    #[test]
    fn node_kind_from_pob_knows_every_pob_type_only() {
        let names = [
            "Normal",
            "Notable",
            "Keystone",
            "Socket",
            "ClassStart",
            "AscendClassStart",
        ];
        for name in names.into_iter().chain(["OnlyImage"]) {
            assert!(NodeKind::from_pob(name).is_some(), "{name}");
        }
        assert_eq!(NodeKind::from_pob("Socket"), Some(NodeKind::JewelSocket));
        assert_eq!(NodeKind::from_pob("normal"), None);
    }
}
