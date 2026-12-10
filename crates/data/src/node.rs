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
        let NodeOption { stats, mods } = NodeOption::read(at)?;
        let tree = at.field("tree")?;
        let ascendancy = match tree.opt_field("ascendancyName")? {
            Some(name) => Some(name.text()?),
            None => None,
        };
        let is_attribute = match tree.opt_field("isAttribute")? {
            Some(flag) => flag.bool()?,
            None => false,
        };
        Ok(Self {
            id: NodeId(at.field("id")?.u32()?),
            kind,
            name: tree.field("name")?.text()?,
            ascendancy,
            is_attribute,
            stats,
            mods,
            keystone_mod,
            options: NodeOptions::read(at)?,
            linked: at.field("linkedId")?.list(|id| id.u32().map(NodeId))?,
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
    fn read(node: &At<'_>) -> Result<Self, Problem> {
        let Some(options) = node.opt_field("options")? else {
            return Ok(Self::None);
        };
        let Ok(named) = options.entries() else {
            return Ok(Self::Choices(options.list(NodeOption::read)?));
        };
        if named.is_empty() {
            return options.fail(RecordProblem::WrongType);
        }
        let named = named
            .iter()
            .map(|(key, option)| match key {
                CanonKey::Str(name) => Ok((Box::from(name.as_str()), NodeOption::read(option)?)),
                CanonKey::Int(_) => option.fail(RecordProblem::WrongType),
            })
            .collect::<Result<_, _>>()?;
        Ok(Self::Switchable(named))
    }
}

impl NodeOption {
    /// Reads the stat lines and mods of a node or option table.
    fn read(at: &At<'_>) -> Result<Self, Problem> {
        Ok(Self {
            stats: at.field("sd")?.list(At::text)?,
            mods: at.field("modList")?.list(At::modifier)?,
        })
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
            stats: Box::new(["+10 to Life".into()]),
            mods: Box::new([modifier(LIFE)]),
            keystone_mod: Some(modifier(KEYSTONE)),
            options: NodeOptions::None,
            linked: Box::new([NodeId::new(1), NodeId::new(2)]),
        };
        assert_eq!(node, want);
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
