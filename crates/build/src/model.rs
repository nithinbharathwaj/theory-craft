//! The typed build model, read from the element tree of [`parse`](crate::parse).
//!
//! The model keeps what a calculation reads: the character level, the active passive spec, the
//! active config set and the active skill set. Items stay a raw element until they are typed.
//!
//! Reading gives the result PoB2's loader gives, including where it is lenient: it clamps the
//! level and the active spec index, reads numbers with Lua's `tonumber`, reads any digit runs as
//! a node list, and skips config entries it cannot read. It fails closed, with a [`BuildError`]
//! and never a guess, where PoB2 itself fails or its result is not modelled: an unknown or
//! unsupported passive tree version, a missing field PoB2 cannot load without, a repeated
//! section, or a feature not covered yet (legacy tree URLs).

use std::collections::BTreeMap;
use std::mem::size_of;
use std::str::FromStr;

use tc_core::RequestBudget;
use tc_core::budget::reserve_btree_entry;
use tc_core::calc::pob_math::lua::{Scalar, tonumber};

pub use config::{ConfigSet, ConfigValue, CustomModBlock};
pub use inactive::{InactiveSpecClass, LegacyId};
pub use skills::{RemovedKey, SavedGem, Skills, SocketGroup};

use crate::{BuildError, Element, Limits, Node, parse};

mod config;
mod inactive;
mod skills;

/// The stage [`Build::from_xml`] names when reading the model exhausts the request budget.
const STAGE: &str = "import.model";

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
    /// The active skill set; empty without a `Skills` section.
    pub skills: Skills,
    /// The main socket group's index, from 1, as Lua reads it; the engine clamps it to the
    /// groups.
    pub main_socket_group: f64,
    /// The `Items` element as saved, if any. Not yet typed.
    pub items: Option<Element>,
    /// For each inactive spec PoB2 selects a class for, the ids it selects. Every class id must be
    /// checked against the tree data; see [`InactiveSpecClass`].
    pub inactive_spec_classes: Vec<InactiveSpecClass>,
    /// Whether the `Party` section imports buffs PoB applies: an `ImportedBuffs` element that
    /// PoB reads by its name, with text. Not yet typed.
    pub party_buffs: bool,
}

impl Build {
    /// Parses build XML with [`parse`](crate::parse) and reads the model from it, charging
    /// `budget`. Reading the model reserves, as stage `import.model`, every string it copies, list
    /// it builds and map entry it adds before allocating them.
    ///
    /// # Errors
    ///
    /// A [`BuildError`] if the XML is rejected, does not form a supported build or exhausts the
    /// budget.
    ///
    /// ```
    /// use tc_core::RequestBudget;
    ///
    /// let xml = br#"<PathOfBuilding2>
    ///   <Build level="90"/>
    ///   <Tree><Spec treeVersion="0_5" classInternalId="1" ascendancyInternalId=""
    ///     nodes="54447,44871"/></Tree>
    /// </PathOfBuilding2>"#;
    /// let build = tc_build::Build::from_xml(xml, &Default::default(), &mut RequestBudget::default())?;
    /// assert_eq!(build.level.get(), 90);
    /// assert_eq!(build.passive_spec.nodes, [tc_build::NodeId(54447), tc_build::NodeId(44871)]);
    /// # Ok::<(), tc_build::BuildError>(())
    /// ```
    pub fn from_xml(
        xml: &[u8],
        limits: &Limits,
        budget: &mut RequestBudget,
    ) -> Result<Self, BuildError> {
        let root = parse(xml, limits, budget)?;
        let outer = budget.enter_stage(STAGE);
        let build = Self::read(root, budget);
        budget.enter_stage(outer);
        build
    }

    /// Reads the model from a parsed `PathOfBuilding2` root element.
    // Behaviour reference: src/Modules/Build.lua LoadDB, Init § savers and legacyLoaders @ 0ed218c5
    fn read(root: Element, budget: &mut RequestBudget) -> Result<Self, BuildError> {
        if root.name != "PathOfBuilding2" {
            return Err(BuildError::NotABuild);
        }
        // A root-level `Spec` is a legacy passive tree that replaces the `Tree` section.
        if elements(&root).any(|e| e.name == "Spec") {
            return Err(BuildError::Unsupported {
                feature: "root-level passive spec",
            });
        }
        reject_repeated_sections(&root)?;
        // PoB2 reads the first `Build`.
        let build = elements(&root)
            .find(|e| e.name == "Build")
            .ok_or(BuildError::MissingElement { element: "Build" })?;
        let level = read_level(build)?;
        let main_socket_group = main_socket_group(build);
        let tree = elements(&root)
            .find(|e| e.name == "Tree")
            .ok_or(BuildError::MissingElement { element: "Tree" })?;
        let (passive_spec, inactive_spec_classes) = active_spec(tree, budget)?;
        let config = elements(&root)
            .find(|e| e.name == "Config")
            .map(|config| config::active_config_set(config, budget))
            .transpose()?
            .unwrap_or_default();
        let party_buffs = elements(&root)
            .find(|e| e.name == "Party")
            .is_some_and(imports_buffs);
        let skills = elements(&root)
            .find(|e| e.name == "Skills")
            .map(|section| skills::active_skill_set(section, budget))
            .transpose()?
            .unwrap_or_default();
        let mut items = None;
        for node in root.children {
            if let Node::Element(element) = node
                && element.name == "Items"
            {
                items = Some(element);
            }
        }
        Ok(Self {
            level,
            passive_spec,
            config,
            inactive_spec_classes,
            skills,
            main_socket_group,
            items,
            party_buffs,
        })
    }
}

/// Whether `party` has an `ImportedBuffs` element PoB2 reads, one with a name it knows, whose
/// text is not empty.
// Behaviour reference: src/Classes/PartyTab.lua PartyTabClass:Load (lines 516-542) @ 0ed218c5
fn imports_buffs(party: &Element) -> bool {
    const NAMES: [&str; 7] = [
        "PartyMemberStats",
        "Aura",
        "Curse",
        "Warcry Skills",
        "Link Skills",
        "EnemyConditions",
        "EnemyMods",
    ];
    elements(party)
        .filter(|e| e.name == "ImportedBuffs")
        .filter(|e| attr(e, "name").is_some_and(|name| NAMES.contains(&name)))
        .any(|e| matches!(e.children.first(), Some(Node::Text(text)) if !text.is_empty()))
}

/// Fails on a repeated section PoB2 loads. Each loader runs once per section, and an earlier
/// section can abort the load (or, for items, merge into the later one), which is not modelled.
// Behaviour reference: src/Modules/Build.lua Init § savers; src/Classes/ConfigTab.lua Load; src/Classes/SkillsTab.lua LoadSkill; src/Classes/ItemsTab.lua Load @ 0ed218c5
fn reject_repeated_sections(root: &Element) -> Result<(), BuildError> {
    const SECTIONS: [(&str, &str); 9] = [
        ("Config", "repeated Config section"),
        ("Notes", "repeated Notes section"),
        ("Party", "repeated Party section"),
        ("Tree", "repeated Tree section"),
        ("TreeView", "repeated TreeView section"),
        ("Items", "repeated Items section"),
        ("Skills", "repeated Skills section"),
        ("Calcs", "repeated Calcs section"),
        ("Import", "repeated Import section"),
    ];
    for (name, feature) in SECTIONS {
        if elements(root).filter(|e| e.name == name).nth(1).is_some() {
            return Err(BuildError::Unsupported { feature });
        }
    }
    Ok(())
}

/// The main socket group: `mainSkillIndex`, else `mainSocketGroup`, else 1.
// Behaviour reference: src/Modules/Build.lua Load (line 1154) @ 868135ae
fn main_socket_group(build: &Element) -> f64 {
    lua_number(attr(build, "mainSkillIndex"))
        .or_else(|| lua_number(attr(build, "mainSocketGroup")))
        .unwrap_or(1.0)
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

    /// Reads a saved level as PoB2 does: a level Lua's `tonumber` reads as nil is 1, and others
    /// are clamped to 1 to 100. A level that is NaN, or still fractional after clamping, is not
    /// modelled.
    // Behaviour reference: src/Modules/Build.lua Load § characterLevel @ 0ed218c5
    fn read(text: Option<&str>) -> Result<Self, BuildError> {
        let level = lua_number(text).unwrap_or(1.0);
        position(level.clamp(1.0, 100.0), 100)
            .and_then(|level| u8::try_from(level).ok())
            .map(Self)
            .ok_or(invalid("Build", "level"))
    }
}

/// Every passive tree version PoB2 knows; others make it refuse the build. PoB2 knows `1_0`
/// from 868135ae4 on; with game data of an older tree, a spec on `1_0` is still refused when
/// the engine resolves it against that data.
// Behaviour reference: src/GameVersions.lua treeVersionList @ 0ed218c5, @ 868135ae4
const KNOWN_TREE_VERSIONS: [&str; 6] = ["0_1", "0_2", "0_3", "0_4", "0_5", "1_0"];

/// A passive tree version the model parses. Whether a build on it can be calculated is decided
/// by the loaded game data, which has exactly one tree.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum TreeVersion {
    /// Tree `0_5`.
    V0_5,
    /// Tree `1_0`, the tree of PoE2 1.0.
    V1_0,
}

impl TreeVersion {
    /// The version as PoB2 writes it, such as `"0_5"`.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::V0_5 => "0_5",
            Self::V1_0 => "1_0",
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
            "1_0" => Ok(Self::V1_0),
            _ => Err(BuildError::UnsupportedTreeVersion),
        }
    }
}

/// A passive tree node id (its hash in the tree data).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct NodeId(pub u32);

/// The id of a multiple-choice variant node's option (PoB2's `effectId`), unique within its node.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct EffectId(pub u32);

/// A saved `VariantOverride`: the option picked for a multiple-choice variant node.
///
/// As saved, it may name a node that is not a variant node or an effect the node does not have;
/// PoB2 ignores such an override, so checking it against the tree data is the caller's job.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct VariantOverride {
    /// The variant node.
    pub node: NodeId,
    /// The option picked for it.
    pub effect: EffectId,
}

/// A saved `Socket`: the jewel a socket node holds, by the id of its saved `Item`.
///
/// As saved, it may name a node that is no socket or an item the build does not have; PoB2
/// drops a socket whose item is missing, so checking both is the caller's job.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SocketedJewel {
    /// The socket node.
    pub node: NodeId,
    /// The saved item's id.
    pub item: u32,
}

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
    /// Weapon set 3.
    Third,
}

/// A passive spec: the tree version, class, ascendancy and allocated nodes.
///
/// The ids are as saved; resolving them against the tree data (and dropping overrides on nodes
/// that are not attribute nodes, as PoB2 does) is the caller's job. A class or ascendancy id the
/// tree data does not resolve must reject the build, not fall back to a default.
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
    /// Every saved `VariantOverride`, in document order across all `Overrides` elements, repeats
    /// kept. PoB2 applies them in this order and ignores the invalid ones, so the last valid
    /// override of a node wins.
    pub variant_overrides: Vec<VariantOverride>,
    /// Every saved `Socket` with a positive item id, in document order across all `Sockets`
    /// elements, repeats kept: of those whose item exists, the last one of a node wins.
    pub jewels: Vec<SocketedJewel>,
}

/// Reads the active spec. PoB2 refuses a build with any spec on a tree version it does not
/// know, and clamps the requested spec index to the last spec.
// Behaviour reference: src/Classes/TreeTab.lua Load, SetActiveSpec @ 0ed218c5
fn active_spec(
    tree: &Element,
    budget: &mut RequestBudget,
) -> Result<(PassiveSpec, Vec<InactiveSpecClass>), BuildError> {
    let mut specs: Vec<&Element> = Vec::new();
    let count = elements(tree).filter(|e| e.name == "Spec").count();
    reserve_items(&mut specs, count, budget)?;
    specs.extend(elements(tree).filter(|e| e.name == "Spec"));
    if specs
        .iter()
        .filter_map(|spec| attr(spec, "treeVersion"))
        .any(|version| !KNOWN_TREE_VERSIONS.contains(&version))
    {
        return Err(BuildError::UnsupportedTreeVersion);
    }
    if specs.iter().any(|spec| uses_legacy_url(spec)) {
        return Err(BuildError::Unsupported {
            feature: "legacy tree URL",
        });
    }
    let last = u32::try_from(specs.len())
        .ok()
        .filter(|&n| n > 0)
        .ok_or(BuildError::MissingElement { element: "Spec" })?;
    let requested = lua_number(attr(tree, "activeSpec")).unwrap_or(1.0);
    // A NaN index is not modelled (and Rust's `min` would drop it).
    let index = (!requested.is_nan())
        .then(|| requested.min(f64::from(last)))
        .and_then(|requested| position(requested, specs.len()))
        .ok_or(invalid("Tree", "activeSpec"))?;
    let mut inactive = Vec::new();
    for (n, spec) in (1..).zip(&specs) {
        if n != index
            && let Some(class) = inactive::inactive_spec(spec, budget)?
        {
            reserve_items(&mut inactive, 1, budget)?;
            inactive.push(class);
        }
    }
    let active = specs.get(index - 1).ok_or(invalid("Tree", "activeSpec"))?;
    Ok((passive_spec(active, budget)?, inactive))
}

/// Whether PoB2 would take a spec from its legacy `URL` element: with no node list it decodes the
/// URL, which can fail, and a `URL` without text makes it keep a default spec instead of the
/// saved one.
// Behaviour reference: src/Classes/PassiveSpec.lua Load § URL, DecodeURL @ 0ed218c5
fn uses_legacy_url(spec: &Element) -> bool {
    elements(spec).filter(|e| e.name == "URL").any(|url| {
        attr(spec, "nodes").is_none() || !matches!(url.children.first(), Some(Node::Text(_)))
    })
}

// Behaviour reference: src/Classes/PassiveSpec.lua Load @ 0ed218c5
fn passive_spec(spec: &Element, budget: &mut RequestBudget) -> Result<PassiveSpec, BuildError> {
    const SPEC: &str = "Spec";
    // PoB2 loads a spec with no version as tree 0_1.
    let tree_version = attr(spec, "treeVersion").unwrap_or("0_1").parse()?;
    let class = integer(required(spec, SPEC, "classInternalId")?)
        .map(ClassId)
        .ok_or(invalid(SPEC, "classInternalId"))?;
    let ascendancy = match required(spec, SPEC, "ascendancyInternalId")? {
        "" => None,
        id => Some(AscendancyId(owned(id, budget)?)),
    };
    let nodes = node_list(spec, SPEC, "nodes", budget)?;
    let mut out = PassiveSpec {
        tree_version,
        class,
        ascendancy,
        nodes,
        attribute_overrides: BTreeMap::new(),
        weapon_sets: BTreeMap::new(),
        variant_overrides: Vec::new(),
        jewels: Vec::new(),
    };
    for child in elements(spec) {
        match child.name.as_str() {
            "Overrides" => read_overrides(
                child,
                &mut out.attribute_overrides,
                &mut out.variant_overrides,
                budget,
            )?,
            "Sockets" => read_sockets(child, &mut out.jewels, budget)?,
            name if let Some(suffix) = name.strip_prefix("WeaponSet") => {
                read_weapon_set(child, suffix, &mut out.weapon_sets, budget)?;
            }
            _ => {}
        }
    }
    Ok(out)
}

/// Reads a `Sockets` element. PoB2 reads both ids with `tonumber` and skips a socket where either
/// is not a number or the item id is not positive; an id that is no `u32` integer is not
/// modelled.
// Behaviour reference: src/Classes/PassiveSpec.lua Load § Sockets @ 868135ae
fn read_sockets(
    element: &Element,
    jewels: &mut Vec<SocketedJewel>,
    budget: &mut RequestBudget,
) -> Result<(), BuildError> {
    const SOCKET: &str = "Socket";
    for socket in elements(element).filter(|e| e.name == SOCKET) {
        let node = lua_number(Some(required(socket, SOCKET, "nodeId")?));
        let item = lua_number(Some(required(socket, SOCKET, "itemId")?));
        let (Some(node), Some(item)) = (node, item) else {
            continue;
        };
        if item <= 0.0 {
            continue;
        }
        let (Some(node), Some(item)) = (lua_u32(node), lua_u32(item)) else {
            return Err(BuildError::Unsupported {
                feature: "jewel socket id",
            });
        };
        reserve_items(jewels, 1, budget)?;
        jewels.push(SocketedJewel {
            node: NodeId(node),
            item,
        });
    }
    Ok(())
}

/// Reads a `WeaponSet<suffix>` element. PoB2 takes the set number from the suffix's first
/// character; `0` (no weapon set) or no digit there clears the nodes' weapon set.
fn read_weapon_set(
    element: &Element,
    suffix: &str,
    out: &mut BTreeMap<NodeId, WeaponSet>,
    budget: &mut RequestBudget,
) -> Result<(), BuildError> {
    let nodes = node_list(element, "WeaponSet", "nodes", budget)?;
    let set = match suffix.bytes().next() {
        Some(b'1') => Some(WeaponSet::First),
        Some(b'2') => Some(WeaponSet::Second),
        Some(b'3') => Some(WeaponSet::Third),
        Some(b'4'..=b'9') => {
            return Err(BuildError::Unsupported {
                feature: "weapon set",
            });
        }
        _ => None,
    };
    for node in nodes {
        match set {
            Some(set) => {
                reserve_btree_entry::<NodeId, WeaponSet>(budget)?;
                out.insert(node, set);
            }
            None => {
                out.remove(&node);
            }
        }
    }
    Ok(())
}

/// Reads `AttributeOverride` children into `attributes`, where a node listed twice keeps the last
/// attribute, and appends each `VariantOverride` to `variants`. A variant override whose
/// `nodeId` or `effectId` Lua's `tonumber` does not read as an integer in `u32` range is dropped,
/// since no node or option can match it.
// Behaviour reference: src/Classes/PassiveSpec.lua Load § Overrides (lines 224-238, 262-276)
// @ 868135ae
fn read_overrides(
    overrides: &Element,
    attributes: &mut BTreeMap<NodeId, Attribute>,
    variants: &mut Vec<VariantOverride>,
    budget: &mut RequestBudget,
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
        match element.name.as_str() {
            "VariantOverride" => {
                let id = |field| lua_number(attr(element, field)).and_then(lua_u32);
                if let (Some(node), Some(effect)) = (id("nodeId"), id("effectId")) {
                    reserve_items(variants, 1, budget)?;
                    variants.push(VariantOverride {
                        node: NodeId(node),
                        effect: EffectId(effect),
                    });
                }
            }
            "AttributeOverride" => {
                for (field, attribute) in LISTS {
                    for node in node_list(element, "AttributeOverride", field, budget)? {
                        reserve_btree_entry::<NodeId, Attribute>(budget)?;
                        attributes.insert(node, attribute);
                    }
                }
            }
            _ => {}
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
    budget: &mut RequestBudget,
) -> Result<Vec<NodeId>, BuildError> {
    let runs = required(element, context, field)?
        .split(|c: char| !c.is_ascii_digit())
        .filter(|run| !run.is_empty());
    let mut nodes = Vec::new();
    reserve_items(&mut nodes, runs.clone().count(), budget)?;
    for run in runs {
        nodes.push(
            run.parse()
                .map(NodeId)
                .map_err(|_| invalid(context, field))?,
        );
    }
    Ok(nodes)
}

/// Makes room in `vec` for `additional` more items, growing it to at least twice its capacity
/// and reserving the whole new buffer from `budget` first, since the old one lives until it is
/// copied.
pub(crate) fn reserve_items<T>(
    vec: &mut Vec<T>,
    additional: usize,
    budget: &mut RequestBudget,
) -> Result<(), BuildError> {
    let needed = vec.len().saturating_add(additional);
    if needed <= vec.capacity() {
        return Ok(());
    }
    let capacity = needed.max(vec.capacity().saturating_mul(2)).max(4);
    budget.reserve_bytes(capacity.saturating_mul(size_of::<T>()))?;
    vec.try_reserve_exact(capacity - vec.len())
        .map_err(|_| BuildError::OutOfMemory)
}

/// Copies `text`, reserving its bytes from `budget` first.
pub(crate) fn owned(text: &str, budget: &mut RequestBudget) -> Result<String, BuildError> {
    budget.reserve_bytes(text.len())?;
    Ok(text.to_owned())
}

/// Lua's `tonumber` on an optional attribute: `None` where Lua gives nil, including for a
/// missing attribute.
pub(crate) fn lua_number(text: Option<&str>) -> Option<f64> {
    text.and_then(|text| tonumber(Scalar::String(text.as_bytes())))
}

/// `value` as a `u32`, if it is an integer in range: a Lua number that can equal a node or
/// effect id.
fn lua_u32(value: f64) -> Option<u32> {
    if value.fract() != 0.0 || !(0.0..=f64::from(u32::MAX)).contains(&value) {
        return None;
    }
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "value is an integer in the u32 range, checked above"
    )]
    Some(value as u32)
}

/// The integer `1..=len` equal to `value`, if any: Lua's lookup of a list item by a number key.
fn position(value: f64, len: usize) -> Option<usize> {
    (1..=len).find(|&n| u32::try_from(n).is_ok_and(|n| f64::from(n).total_cmp(&value).is_eq()))
}

/// Lua's `%s`: space, tab, line feed, vertical tab, form feed and carriage return.
pub(crate) fn is_lua_space(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\x0b' | '\x0c' | '\r')
}
