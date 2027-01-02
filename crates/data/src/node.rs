//! Passive tree nodes, with the mods PoB parsed from their stat lines.

use std::fmt;

use tc_core::canon::CanonKey;
use tc_core::model::Modifier;

use crate::error::RecordProblem;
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
    /// The node's stat lines, PoB's `node.sd`, in order; a multiple-choice variant node's own
    /// `stats`, without the variants' lines PoB appends to its `sd` after parsing.
    pub stats: Box<[Box<str>]>,
    /// The mods of the fully parsed stat lines, PoB's `node.modList`, in PoB's insertion order.
    pub mods: Box<[Modifier]>,
    /// A multiple-choice variant node's `sd` after the tree loads: its own stats, then each
    /// variant's name and the lines it adds to them. Empty for any other node.
    pub variant_listing: Box<[Box<str>]>,
    /// A keystone's own mod, PoB's `node.keystoneMod`.
    pub keystone_mod: Option<Modifier>,
    /// The alternative stats the node can take instead of its own.
    pub options: NodeOptions,
    /// The nodes connected to this one, ascending by id.
    pub linked: Box<[NodeId]>,
    /// Whether the node counts as connected without a path to a start node, the tree's
    /// `isFreeAllocate`.
    pub free_allocate: bool,
    /// Whether the node is an option of a multiple-choice node, the tree's
    /// `isMultipleChoiceOption`: allocating it deallocates the other allocated options.
    /// Build ops therefore refuse it (design note 0019 §3).
    pub multiple_choice_option: bool,
    /// Whether the node is the parent of multiple-choice options, the tree's `isMultipleChoice`.
    pub multiple_choice: bool,
    /// Whether PoB draws no connector to or from the node, the tree's `isHideConnection`.
    pub hides_connections: bool,
    /// Whether the node is a quest reward, the tree's `isQuestReward`.
    pub is_quest_reward: bool,
    /// The nodes whose deallocation deallocates this one, the tree's `unlockConstraint.nodes`,
    /// in the tree's order.
    pub unlock_constraint: Box<[NodeId]>,
    /// The variant choice the node is shown for, the tree's `variantRequirement`; `None` for a
    /// node that is always shown.
    pub variant_requirement: Option<VariantRequirement>,
    /// The art the tree draws for the node.
    pub art: NodeArt,
    /// The classes that start at the node, the tree's `classesStart`, in the tree's order.
    pub starting_classes: Box<[Box<str>]>,
}

/// The art of a node, as the tree names it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct NodeArt {
    /// The node's icon, the tree's `icon`; `None` when the tree's is empty.
    pub icon: Option<Box<str>>,
    /// The node's own frames, the tree's `nodeOverlay`; `None` for the tree's frames of its kind.
    pub overlay: Option<NodeOverlay>,
    /// The pattern drawn under the node, the tree's `activeEffectImage`; `None` when the tree's is
    /// empty.
    pub effect_image: Option<Box<str>>,
}

/// A node's frames by allocation state, the tree's `nodeOverlay`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NodeOverlay {
    /// When the node is allocated, `alloc`.
    pub allocated: Box<str>,
    /// When the node can be allocated, `path`.
    pub path: Box<str>,
    /// When the node is not allocated, `unalloc`.
    pub unallocated: Box<str>,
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
    /// The option's name in the tree, if it has one: an attribute choice's `dn`.
    pub name: Option<Box<str>>,
    /// The nodes of which one must be allocated for the option to be chosen, the tree's
    /// `unlockedBy`; empty for an option that is always available.
    pub unlocked_by: Box<[NodeId]>,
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
        let tree = at.field("tree")?;
        let variant = match tree.opt_field("isMultipleChoiceVariant")? {
            Some(flag) => flag.bool()?,
            None => false,
        };
        let (mut stats, mods) = stat_fields(at)?;
        let mut variant_listing = Box::default();
        if variant {
            let own = match tree.opt_field("stats")? {
                Some(own) => own.list(At::text)?,
                None => Box::default(),
            };
            variant_listing = std::mem::replace(&mut stats, own);
        }
        let ascendancy = match tree.opt_field("ascendancyName")? {
            Some(name) => Some(name.text()?),
            None => None,
        };
        let flag = |name| -> Result<bool, Problem> {
            tree.opt_field(name)?.map_or(Ok(false), |flag| flag.bool())
        };
        Ok(Self {
            id: NodeId(at.field("id")?.u32()?),
            kind,
            name: tree.field("name")?.text()?,
            ascendancy,
            is_attribute: flag("isAttribute")?,
            apply_to_armour: flag("applyToArmour")?,
            stats,
            mods,
            variant_listing,
            keystone_mod,
            options: NodeOptions::read(at, &tree)?,
            linked: at.field("linkedId")?.list(|id| id.u32().map(NodeId))?,
            free_allocate: flag("isFreeAllocate")?,
            multiple_choice_option: flag("isMultipleChoiceOption")?,
            multiple_choice: flag("isMultipleChoice")?,
            hides_connections: flag("isHideConnection")?,
            is_quest_reward: flag("isQuestReward")?,
            unlock_constraint: match tree.opt_field("unlockConstraint")? {
                Some(constraint) => constraint.field("nodes")?.list(|id| id.u32().map(NodeId))?,
                None => Box::default(),
            },
            variant_requirement: match tree.opt_field("variantRequirement")? {
                Some(requirement) => Some(VariantRequirement::read(&requirement)?),
                None => None,
            },
            art: NodeArt::read(&tree)?,
            starting_classes: match tree.opt_field("classesStart")? {
                Some(classes) => classes.list(At::text)?,
                None => Box::default(),
            },
        })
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

impl NodeArt {
    fn read(tree: &At<'_>) -> Result<Self, Problem> {
        let text = |name| -> Result<Option<Box<str>>, Problem> {
            let value = tree
                .opt_field(name)?
                .map(|field| field.text())
                .transpose()?;
            Ok(value.filter(|text| !text.is_empty()))
        };
        Ok(Self {
            icon: text("icon")?,
            overlay: match tree.opt_field("nodeOverlay")? {
                Some(overlay) => Some(NodeOverlay {
                    allocated: overlay.field("alloc")?.text()?,
                    path: overlay.field("path")?.text()?,
                    unallocated: overlay.field("unalloc")?.text()?,
                }),
                None => None,
            },
            effect_image: text("activeEffectImage")?,
        })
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
            let tree_items: Vec<Option<At<'_>>> = match &tree_options {
                Some(list) => list.items()?.into_iter().map(Some).collect(),
                None => std::iter::repeat_with(|| None).take(items.len()).collect(),
            };
            if tree_items.len() != items.len() {
                return options.fail(RecordProblem::OptionCount);
            }
            let choices = items
                .iter()
                .zip(&tree_items)
                .map(|(option, tree_option)| NodeOption::read(option, tree_option.as_ref()))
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
                    let option = NodeOption::read(option, tree_option.as_ref())?;
                    Ok((Box::from(name.as_str()), option))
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
            variants.push((effect, NodeOption::read(option, Some(tree_option))?));
        }
        Ok(Self::Variants(variants.into()))
    }
}

impl NodeOption {
    /// Reads the computed option `at`, with the id, name and unlocking nodes of its tree option.
    fn read(at: &At<'_>, tree_option: Option<&At<'_>>) -> Result<Self, Problem> {
        let (stats, mods) = stat_fields(at)?;
        let field = |name| tree_option.map(|option| option.opt_field(name)).transpose();
        Ok(Self {
            id: field("id")?
                .flatten()
                .map(|id| id.u32().map(NodeId::new))
                .transpose()?,
            name: field("name")?
                .flatten()
                .map(|name| name.text())
                .transpose()?,
            unlocked_by: match field("unlockedBy")?.flatten() {
                Some(nodes) => nodes.list(|id| id.u32().map(NodeId::new))?,
                None => Box::default(),
            },
            stats,
            mods,
        })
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
            name: None,
            unlocked_by: Box::default(),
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
            variant_listing: Box::default(),
            keystone_mod: Some(modifier(KEYSTONE)),
            options: NodeOptions::None,
            linked: Box::new([NodeId::new(1), NodeId::new(2)]),
            free_allocate: false,
            multiple_choice_option: false,
            multiple_choice: false,
            hides_connections: false,
            is_quest_reward: false,
            unlock_constraint: Box::default(),
            variant_requirement: None,
            art: NodeArt::default(),
            starting_classes: Box::default(),
        };
        assert_eq!(node, want);
        let tree = r#"{"isFreeAllocate":true,"isHideConnection":true,"isMultipleChoiceOption":true,"isQuestReward":true,"name":"Iron Reflexes","unlockConstraint":{"ascendancy":"Oracle","nodes":[9,4]}}"#;
        let text = record("").replace(r#"{"name":"Iron Reflexes"}"#, tree);
        let node = read(&text).unwrap();
        assert!(node.free_allocate);
        assert!(node.multiple_choice_option);
        assert!(node.hides_connections);
        assert!(node.is_quest_reward);
        assert_eq!(*node.unlock_constraint, [NodeId::new(9), NodeId::new(4)]);
    }

    #[test]
    fn read_art_and_starting_classes_keeps_the_trees_names() {
        let tree = r#"{"activeEffectImage":"Art/fx.png","classesStart":["Shadow","Monk"],"icon":"Art/i.png","name":"Iron Reflexes","nodeOverlay":{"alloc":"A","path":"P","unalloc":"U"}}"#;
        let node = read(&with_tree("", tree)).unwrap();
        let want = NodeArt {
            icon: Some("Art/i.png".into()),
            overlay: Some(NodeOverlay {
                allocated: "A".into(),
                path: "P".into(),
                unallocated: "U".into(),
            }),
            effect_image: Some("Art/fx.png".into()),
        };
        assert_eq!(node.art, want);
        assert_eq!(*node.starting_classes, ["Shadow".into(), "Monk".into()]);
    }

    #[test]
    fn read_art_with_empty_names_has_none() {
        let tree = r#"{"activeEffectImage":"","icon":"","name":"Iron Reflexes"}"#;
        let node = read(&with_tree("", tree)).unwrap();
        assert_eq!(node.art, NodeArt::default());
    }

    #[test]
    fn read_overlay_without_a_state_is_a_problem() {
        let tree = r#"{"name":"Iron Reflexes","nodeOverlay":{"alloc":"A","path":"P"}}"#;
        let Problem { path, problem } = read(&with_tree("", tree)).unwrap_err();
        assert_eq!(
            format!("{path} {problem}"),
            "/tree/nodeOverlay/unalloc missing field"
        );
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
    fn read_variant_node_takes_its_own_stats_from_the_tree() {
        let options = format!(r#""options":[{{"modList":{EMPTY},"sd":["b"]}}],"#);
        let tree = r#"{"isMultipleChoiceVariant":true,"name":"Iron Reflexes","options":[{"effectId":9}],"stats":["a"]}"#;
        let node = read(&with_tree(&options, tree)).unwrap();
        assert_eq!(*node.stats, [Box::from("a")]);
        assert_eq!(*node.variant_listing, [Box::from("+10 to Life")]);
        assert!(read(&record("")).unwrap().variant_listing.is_empty());
        let without = tree.replace(r#","stats":["a"]"#, "");
        assert!(
            read(&with_tree(&options, &without))
                .unwrap()
                .stats
                .is_empty()
        );
    }

    #[test]
    fn read_multiple_choice_defaults_to_false() {
        let tree = r#"{"isMultipleChoice":true,"name":"Iron Reflexes"}"#;
        assert!(read(&with_tree("", tree)).unwrap().multiple_choice);
        assert!(!read(&record("")).unwrap().multiple_choice);
    }

    #[test]
    fn read_options_takes_their_names_and_unlocking_nodes_from_the_tree() {
        let choices = format!(
            r#""options":[{{"modList":{EMPTY},"sd":["a"]}},{{"modList":{EMPTY},"sd":["b"]}}],"#
        );
        let tree = r#"{"name":"Iron Reflexes","options":[{"name":"Damage","unlockedBy":[46454,7]},{"id":3}]}"#;
        let NodeOptions::Choices(options) = read(&with_tree(&choices, tree)).unwrap().options
        else {
            panic!("choices");
        };
        let got: Vec<_> = options
            .iter()
            .map(|option| (option.name.as_deref(), &*option.unlocked_by))
            .collect();
        let unlocked_by = [NodeId::new(46454), NodeId::new(7)];
        assert_eq!(got, [(Some("Damage"), &unlocked_by[..]), (None, &[][..])]);
        let bad = tree.replace("[46454,7]", "[1.5]");
        let Problem { path, problem } = read(&with_tree(&choices, &bad)).unwrap_err();
        assert_eq!(
            format!("{path} {problem}"),
            "/tree/options/#1/unlockedBy/#1 wrong value type"
        );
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
