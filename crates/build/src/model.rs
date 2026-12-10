//! The typed build model, read from the element tree of [`parse`](crate::parse).
//!
//! The model keeps what a calculation reads: the character level, the active passive spec and the
//! active config set. Skills and items stay as raw elements until they are typed.
//!
//! Reading fails closed: a missing or unreadable field PoB2 always writes, an unsupported passive
//! tree version, or a feature the model does not cover yet (jewel sockets, mastery effects,
//! legacy config) is a [`BuildError`], never a guess. Where PoB2 is lenient (it reads any digit
//! runs as a node list, or any number text Lua accepts), the model is strict.

use std::collections::BTreeMap;
use std::str::FromStr;

pub use config::{ConfigSet, ConfigValue, CustomModBlock};

use crate::{BuildError, Element, Limits, Node, parse};

mod config;

/// A build: the character level, the active passive spec and the active config set.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct Build {
    /// The character level.
    pub level: Level,
    /// The active passive spec, the one PoB2 calculates with.
    pub passive_spec: PassiveSpec,
    /// The active config set.
    pub config: ConfigSet,
    /// The `Skills` element as saved, if any. Not yet typed.
    pub skills: Option<Element>,
    /// The `Items` element as saved, if any. Not yet typed.
    pub items: Option<Element>,
}

impl Build {
    /// Parses build XML with [`parse`](crate::parse) and reads the model from it.
    ///
    /// # Errors
    ///
    /// A [`BuildError`] if the XML is rejected or does not form a supported build.
    ///
    /// ```
    /// let xml = br#"<PathOfBuilding2>
    ///   <Build level="90"/>
    ///   <Tree><Spec treeVersion="0_5" classInternalId="1" ascendancyInternalId=""
    ///     nodes="54447,44871"/></Tree>
    /// </PathOfBuilding2>"#;
    /// let build = tc_build::Build::from_xml(xml, &Default::default())?;
    /// assert_eq!(build.level.get(), 90);
    /// assert_eq!(build.passive_spec.nodes, [tc_build::NodeId(54447), tc_build::NodeId(44871)]);
    /// # Ok::<(), tc_build::BuildError>(())
    /// ```
    pub fn from_xml(xml: &[u8], limits: &Limits) -> Result<Self, BuildError> {
        Self::try_from(parse(xml, limits)?)
    }
}

impl TryFrom<Element> for Build {
    type Error = BuildError;

    /// Reads the model from a parsed `PathOfBuilding2` root element.
    // Behaviour reference: src/Modules/Build.lua LoadDB, Load @ 0ed218c5
    fn try_from(root: Element) -> Result<Self, BuildError> {
        if root.name != "PathOfBuilding2" {
            return Err(BuildError::NotABuild);
        }
        // PoB2 reads the first `Build`; every other section's loader resets its state, so the
        // last of each wins.
        let build = elements(&root)
            .find(|e| e.name == "Build")
            .ok_or(BuildError::MissingElement { element: "Build" })?;
        let level = Level::read(required(build, "Build", "level")?)?;
        let tree = last(&root, "Tree").ok_or(BuildError::MissingElement { element: "Tree" })?;
        let passive_spec = active_spec(tree)?;
        let config = last(&root, "Config")
            .map(config::active_config_set)
            .transpose()?
            .unwrap_or_default();
        let (mut skills, mut items) = (None, None);
        for node in root.children {
            if let Node::Element(element) = node {
                match element.name.as_str() {
                    "Skills" => skills = Some(element),
                    "Items" => items = Some(element),
                    _ => {}
                }
            }
        }
        Ok(Self {
            level,
            passive_spec,
            config,
            skills,
            items,
        })
    }
}

/// A character level, from 1 to 100.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Level(u8);

impl Level {
    /// The level, or `None` outside 1 to 100.
    #[must_use]
    pub fn new(level: u8) -> Option<Self> {
        (1..=100).contains(&level).then_some(Self(level))
    }

    /// The level as a number.
    #[must_use]
    pub fn get(self) -> u8 {
        self.0
    }

    fn read(text: &str) -> Result<Self, BuildError> {
        integer(text)
            .and_then(|n| u8::try_from(n).ok())
            .and_then(Self::new)
            .ok_or(invalid("Build", "level"))
    }
}

/// A passive tree version the model supports.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum TreeVersion {
    /// Tree `0_5`.
    V0_5,
}

impl TreeVersion {
    /// The version as PoB2 writes it, such as `"0_5"`.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::V0_5 => "0_5",
        }
    }
}

impl FromStr for TreeVersion {
    type Err = BuildError;

    /// Reads a version as PoB2 writes it.
    ///
    /// # Errors
    ///
    /// [`BuildError::UnsupportedTreeVersion`] for any other text.
    fn from_str(text: &str) -> Result<Self, BuildError> {
        match text {
            "0_5" => Ok(Self::V0_5),
            _ => Err(BuildError::UnsupportedTreeVersion),
        }
    }
}

/// A passive tree node id (its hash in the tree data).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct NodeId(pub u32);

/// A class's integer id in the tree data.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ClassId(pub u32);

/// An ascendancy's internal id in the tree data.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct AscendancyId(pub String);

/// The attribute an attribute node is switched to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Attribute {
    /// Strength.
    Strength,
    /// Dexterity.
    Dexterity,
    /// Intelligence.
    Intelligence,
}

/// The weapon set a passive node is allocated for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum WeaponSet {
    /// Weapon set 1.
    First,
    /// Weapon set 2.
    Second,
}

/// A passive spec: the tree version, class, ascendancy and allocated nodes.
///
/// The ids are as saved; resolving them against the tree data (and dropping overrides on nodes
/// that are not attribute nodes, as PoB2 does) is the caller's job.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct PassiveSpec {
    /// The tree version.
    pub tree_version: TreeVersion,
    /// The class. PoB2 takes the class from here, not from the `Build` element.
    pub class: ClassId,
    /// The ascendancy, or `None` for none.
    pub ascendancy: Option<AscendancyId>,
    /// The allocated nodes, in saved order.
    pub nodes: Vec<NodeId>,
    /// The attribute chosen for each switched attribute node.
    pub attribute_overrides: BTreeMap<NodeId, Attribute>,
    /// The weapon set of each node allocated for one.
    pub weapon_sets: BTreeMap<NodeId, WeaponSet>,
}

// Behaviour reference: src/Classes/TreeTab.lua Load @ 0ed218c5
fn active_spec(tree: &Element) -> Result<PassiveSpec, BuildError> {
    let specs = elements(tree)
        .filter(|e| e.name == "Spec")
        .map(passive_spec)
        .collect::<Result<Vec<_>, _>>()?;
    if specs.is_empty() {
        return Err(BuildError::MissingElement { element: "Spec" });
    }
    let active = attr(tree, "activeSpec").map_or(Some(1), integer);
    active
        .and_then(|n| usize::try_from(n).ok()?.checked_sub(1))
        .and_then(|index| specs.into_iter().nth(index))
        .ok_or(invalid("Tree", "activeSpec"))
}

// Behaviour reference: src/Classes/PassiveSpec.lua Load @ 0ed218c5
fn passive_spec(spec: &Element) -> Result<PassiveSpec, BuildError> {
    const SPEC: &str = "Spec";
    let tree_version = required(spec, SPEC, "treeVersion")?.parse()?;
    let class = integer(required(spec, SPEC, "classInternalId")?)
        .map(ClassId)
        .ok_or(invalid(SPEC, "classInternalId"))?;
    let ascendancy = match required(spec, SPEC, "ascendancyInternalId")? {
        "" => None,
        id => Some(AscendancyId(id.to_owned())),
    };
    let nodes = node_list(spec, SPEC, "nodes")?;
    if attr(spec, "masteryEffects").is_some_and(|m| !m.is_empty()) {
        return Err(BuildError::Unsupported {
            feature: "mastery effects",
        });
    }
    let mut out = PassiveSpec {
        tree_version,
        class,
        ascendancy,
        nodes,
        attribute_overrides: BTreeMap::new(),
        weapon_sets: BTreeMap::new(),
    };
    for child in elements(spec) {
        match child.name.as_str() {
            "Overrides" => read_overrides(child, &mut out.attribute_overrides)?,
            "Sockets" if elements(child).any(|s| s.name == "Socket") => {
                return Err(BuildError::Unsupported {
                    feature: "jewel sockets",
                });
            }
            name if name.starts_with("WeaponSet") => {
                let set = match name {
                    "WeaponSet1" => WeaponSet::First,
                    "WeaponSet2" => WeaponSet::Second,
                    _ => {
                        return Err(BuildError::Unsupported {
                            feature: "weapon set",
                        });
                    }
                };
                for node in node_list(child, "WeaponSet", "nodes")? {
                    out.weapon_sets.insert(node, set);
                }
            }
            _ => {}
        }
    }
    Ok(out)
}

/// Reads `AttributeOverride` children; a node listed twice keeps the last attribute.
fn read_overrides(
    overrides: &Element,
    out: &mut BTreeMap<NodeId, Attribute>,
) -> Result<(), BuildError> {
    const LISTS: [(&str, Attribute); 3] = [
        ("strNodes", Attribute::Strength),
        ("dexNodes", Attribute::Dexterity),
        ("intNodes", Attribute::Intelligence),
    ];
    for element in elements(overrides).filter(|e| e.name == "AttributeOverride") {
        for (field, attribute) in LISTS {
            for node in node_list(element, "AttributeOverride", field)? {
                out.insert(node, attribute);
            }
        }
    }
    Ok(())
}

fn elements(parent: &Element) -> impl Iterator<Item = &Element> {
    parent.children.iter().filter_map(|node| match node {
        Node::Element(element) => Some(element),
        Node::Text(_) => None,
    })
}

fn last<'a>(parent: &'a Element, name: &str) -> Option<&'a Element> {
    elements(parent).filter(|e| e.name == name).last()
}

fn attr<'a>(element: &'a Element, name: &str) -> Option<&'a str> {
    element
        .attributes
        .iter()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.as_str())
}

fn required<'a>(
    element: &'a Element,
    context: &'static str,
    field: &'static str,
) -> Result<&'a str, BuildError> {
    attr(element, field).ok_or(missing(context, field))
}

fn missing(element: &'static str, field: &'static str) -> BuildError {
    BuildError::MissingField { element, field }
}

fn invalid(element: &'static str, field: &'static str) -> BuildError {
    BuildError::InvalidField { element, field }
}

/// A non-negative decimal integer with no sign or spaces.
fn integer(text: &str) -> Option<u32> {
    if text.is_empty() || !text.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    text.parse().ok()
}

/// A required comma-separated node list; empty text is an empty list.
fn node_list(
    element: &Element,
    context: &'static str,
    field: &'static str,
) -> Result<Vec<NodeId>, BuildError> {
    let text = required(element, context, field)?;
    if text.is_empty() {
        return Ok(Vec::new());
    }
    text.split(',')
        .map(|id| integer(id).map(NodeId).ok_or(invalid(context, field)))
        .collect()
}
