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
    /// Whether the node takes part in the tree's variant choices: a node the player picks a
    /// variant of (the tree's `isMultipleChoiceVariant`) or one shown only for a variant (the
    /// tree's `variantRequirement`).
    pub is_variant: bool,
}

/// The alternatives a node offers in place of its own stats, PoB's `node.options`.
///
/// A node record whose `options` is the empty table is rejected: PoB gives no node an empty
/// options table at the pin, and neither form has a meaning for one.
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
        Ok(Self {
            id: NodeId(at.field("id")?.u32()?),
            kind,
            name: tree.field("name")?.text()?,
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
            is_variant: flag("isMultipleChoiceVariant")?
                || tree.opt_field("variantRequirement")?.is_some(),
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
    /// Reads the node's computed `options`, each with its id from the tree's own `options`.
    fn read(node: &At<'_>, tree: &At<'_>) -> Result<Self, Problem> {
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
            is_variant: false,
        };
        assert_eq!(node, want);
        let tree = r#"{"isFreeAllocate":true,"name":"Iron Reflexes","unlockConstraint":{"ascendancy":"Oracle","nodes":[9,4]}}"#;
        let text = record("").replace(r#"{"name":"Iron Reflexes"}"#, tree);
        let node = read(&text).unwrap();
        assert!(node.free_allocate);
        assert_eq!(*node.unlock_constraint, [NodeId::new(9), NodeId::new(4)]);
    }

    #[test]
    fn read_variant_node_from_either_tree_field() {
        let trees = [
            r#"{"isMultipleChoiceVariant":true,"name":"Iron Reflexes"}"#,
            r#"{"name":"Iron Reflexes","variantRequirement":{"nodeId":635}}"#,
        ];
        for tree in trees {
            let text = record("").replace(r#"{"name":"Iron Reflexes"}"#, tree);
            assert!(read(&text).unwrap().is_variant, "{tree}");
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
