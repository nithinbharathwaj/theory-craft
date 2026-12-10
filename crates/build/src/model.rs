//! The typed build model, read from the element tree of [`parse`](crate::parse).
//!
//! The model keeps what a calculation reads: the character level, the active passive spec and the
//! active config set. Skills and items stay as raw elements until they are typed.
//!
//! Reading gives the result PoB2's loader gives, including where it is lenient: it clamps the
//! level and the active spec index, reads any digit runs as a node list, and skips config entries
//! it cannot read. It fails closed, with a [`BuildError`] and never a guess, where PoB2 itself
//! fails or its result is not modelled: an unknown or unsupported passive tree version, a missing
//! field PoB2 cannot load without, or a feature not covered yet (jewel sockets, mastery effects).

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
    // Behaviour reference: src/Modules/Build.lua LoadDB, Init § savers and legacyLoaders @ 0ed218c5
    fn try_from(root: Element) -> Result<Self, BuildError> {
        if root.name != "PathOfBuilding2" {
            return Err(BuildError::NotABuild);
        }
        // A root-level `Spec` is a legacy passive tree that replaces the `Tree` section.
        if elements(&root).any(|e| e.name == "Spec") {
            return Err(BuildError::Unsupported {
                feature: "root-level passive spec",
            });
        }
        // PoB2 reads the first `Build`. The config and skills loaders reset their state, so the
        // last of each wins. PoB2 loads every `Tree`, and any of them can abort the load, and it
        // merges repeated `Items`; neither is modelled.
        // Behaviour reference: src/Classes/SkillsTab.lua Load; src/Classes/ItemsTab.lua Load @ 0ed218c5
        let build = elements(&root)
            .find(|e| e.name == "Build")
            .ok_or(BuildError::MissingElement { element: "Build" })?;
        let level = read_level(build)?;
        let tree = elements(&root)
            .find(|e| e.name == "Tree")
            .ok_or(BuildError::MissingElement { element: "Tree" })?;
        if elements(&root)
            .filter(|e| e.name == "Tree")
            .nth(1)
            .is_some()
        {
            return Err(BuildError::Unsupported {
                feature: "repeated tree section",
            });
        }
        let passive_spec = active_spec(tree)?;
        let config = last(&root, "Config")
            .map(config::active_config_set)
            .transpose()?
            .unwrap_or_default();
        let (mut skills, mut items) = (None, None);
        for node in root.children {
            if let Node::Element(element) = node {
                if element.name == "Skills" {
                    skills = Some(element);
                } else if element.name == "Items" && items.replace(element).is_some() {
                    return Err(BuildError::Unsupported {
                        feature: "repeated items section",
                    });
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

/// The saved level, unless PoB2 derives the level itself (automatic level mode), which is not
/// modelled.
// Behaviour reference: src/Modules/Build.lua Load § characterLevelAutoMode, EstimatePlayerProgress @ 0ed218c5
fn read_level(build: &Element) -> Result<Level, BuildError> {
    if attr(build, "characterLevelAutoMode") == Some("true") {
        return Err(BuildError::Unsupported {
            feature: "automatic character level",
        });
    }
    Level::read(attr(build, "level"))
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

    /// Reads a saved level as PoB2 does: a missing or blank level is 1, and others are clamped to
    /// 1 to 100. A level still fractional after clamping is not modelled.
    // Behaviour reference: src/Modules/Build.lua Load § characterLevel @ 0ed218c5
    fn read(text: Option<&str>) -> Result<Self, BuildError> {
        let level = lua_number(text, "Build", "level")?.unwrap_or(1.0);
        position(level.clamp(1.0, 100.0), 100)
            .and_then(|level| u8::try_from(level).ok())
            .map(Self)
            .ok_or(invalid("Build", "level"))
    }
}

/// Every passive tree version PoB2 knows; others make it refuse the build.
const KNOWN_TREE_VERSIONS: [&str; 5] = ["0_1", "0_2", "0_3", "0_4", "0_5"];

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
#[non_exhaustive]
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
    /// The weapon set of each node saved with one. As saved, it may name nodes that are not in
    /// [`Self::nodes`]; PoB2 applies a weapon set only to allocated nodes, so intersect.
    pub weapon_sets: BTreeMap<NodeId, WeaponSet>,
}

/// Reads the active spec. PoB2 refuses a build with any spec on a tree version it does not
/// know, and clamps the requested spec index to the last spec.
// Behaviour reference: src/Classes/TreeTab.lua Load, SetActiveSpec @ 0ed218c5
fn active_spec(tree: &Element) -> Result<PassiveSpec, BuildError> {
    let specs: Vec<&Element> = elements(tree).filter(|e| e.name == "Spec").collect();
    if specs
        .iter()
        .filter_map(|spec| attr(spec, "treeVersion"))
        .any(|version| !KNOWN_TREE_VERSIONS.contains(&version))
    {
        return Err(BuildError::UnsupportedTreeVersion);
    }
    let last = u32::try_from(specs.len())
        .ok()
        .filter(|&n| n > 0)
        .ok_or(BuildError::MissingElement { element: "Spec" })?;
    let requested = lua_number(attr(tree, "activeSpec"), "Tree", "activeSpec")?.unwrap_or(1.0);
    let index = position(requested.min(f64::from(last)), specs.len())
        .ok_or(invalid("Tree", "activeSpec"))?;
    for (n, spec) in (1..).zip(&specs) {
        if n != index {
            check_inactive_spec(spec)?;
        }
    }
    specs
        .get(index - 1)
        .ok_or(invalid("Tree", "activeSpec"))
        .and_then(|active| passive_spec(active))
}

/// Fails where PoB2's load of an inactive spec would abort the build: with a node list, it reads
/// every attribute override list. Everything else in an inactive spec is skipped.
///
/// A class id the tree data does not know also aborts the load; that needs the tree data, so the
/// caller checks it.
// Behaviour reference: src/Classes/PassiveSpec.lua Load § Overrides @ 0ed218c5
fn check_inactive_spec(spec: &Element) -> Result<(), BuildError> {
    if attr(spec, "nodes").is_none() {
        return Ok(());
    }
    for overrides in elements(spec).filter(|e| e.name == "Overrides") {
        read_overrides(overrides, &mut BTreeMap::new())?;
    }
    Ok(())
}

// Behaviour reference: src/Classes/PassiveSpec.lua Load @ 0ed218c5
fn passive_spec(spec: &Element) -> Result<PassiveSpec, BuildError> {
    const SPEC: &str = "Spec";
    // PoB2 loads a spec with no version as tree 0_1.
    let tree_version = attr(spec, "treeVersion").unwrap_or("0_1").parse()?;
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
            name if let Some(suffix) = name.strip_prefix("WeaponSet") => {
                read_weapon_set(child, suffix, &mut out.weapon_sets)?;
            }
            _ => {}
        }
    }
    Ok(out)
}

/// Reads a `WeaponSet<suffix>` element. PoB2 takes the set number from the suffix's first
/// character; `0` (no weapon set) or no digit there clears the nodes' weapon set.
fn read_weapon_set(
    element: &Element,
    suffix: &str,
    out: &mut BTreeMap<NodeId, WeaponSet>,
) -> Result<(), BuildError> {
    let nodes = node_list(element, "WeaponSet", "nodes")?;
    let set = match suffix.bytes().next() {
        Some(b'1') => Some(WeaponSet::First),
        Some(b'2') => Some(WeaponSet::Second),
        Some(b'3'..=b'9') => {
            return Err(BuildError::Unsupported {
                feature: "weapon set",
            });
        }
        _ => None,
    };
    for node in nodes {
        match set {
            Some(set) => out.insert(node, set),
            None => out.remove(&node),
        };
    }
    Ok(())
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
    for child in &overrides.children {
        // PoB2 aborts on text here: it logs the child's element name, which text lacks.
        let Node::Element(element) = child else {
            return Err(invalid("Overrides", "text"));
        };
        if element.name != "AttributeOverride" {
            continue;
        }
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

/// A required node list, read as PoB2 does: every run of ASCII digits is a node id, whatever
/// separates them. An id beyond `u32` is not modelled.
// Behaviour reference: src/Classes/PassiveSpec.lua Load § gmatch("%d+") @ 0ed218c5
fn node_list(
    element: &Element,
    context: &'static str,
    field: &'static str,
) -> Result<Vec<NodeId>, BuildError> {
    required(element, context, field)?
        .split(|c: char| !c.is_ascii_digit())
        .filter(|run| !run.is_empty())
        .map(|run| run.parse().map(NodeId).map_err(|_| invalid(context, field)))
        .collect()
}

/// Lua's `tonumber` on an optional attribute: `None` where Lua gives nil (no attribute, or blank
/// text), else the number. Text outside the syntax read here is an error, not a guess.
// TODO(M0-15): use `tc_core::calc::pob_math::lua::tonumber` once it lands, so that hex and any
// other syntax Lua accepts read as Lua reads them instead of failing.
fn lua_number(
    text: Option<&str>,
    element: &'static str,
    field: &'static str,
) -> Result<Option<f64>, BuildError> {
    let Some(text) = text.filter(|t| !t.trim_matches(is_lua_space).is_empty()) else {
        return Ok(None);
    };
    match text.trim_matches(is_lua_space).parse::<f64>() {
        Ok(n) if n.is_finite() => Ok(Some(n)),
        _ => Err(invalid(element, field)),
    }
}

/// The integer `1..=len` equal to `value`, if any: Lua's lookup of a list item by a number key.
fn position(value: f64, len: usize) -> Option<usize> {
    (1..=len).find(|&n| u32::try_from(n).is_ok_and(|n| f64::from(n).total_cmp(&value).is_eq()))
}

/// Lua's `%s`: space, tab, line feed, vertical tab, form feed and carriage return.
fn is_lua_space(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\x0b' | '\x0c' | '\r')
}
