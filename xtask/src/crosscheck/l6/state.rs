//! The state of a build that L6 compares between the engines: what the engine reads from a build,
//! with each part in the form PoB's save and load leave unchanged. What PoB derives again on
//! every calculation is left out: the config placeholders, which the config options set from the
//! inputs and the level, and the socket groups the tree and items grant.

use std::collections::{BTreeMap, BTreeSet};

use tc_build::{Attribute, Build, ConfigValue, Element, Node, RemovedKey, SocketGroup, WeaponSet};
use tc_data::{ConfigDefaults, ConfigInput};

/// A build's state.
#[derive(Debug, PartialEq)]
pub(crate) struct State {
    level: u8,
    class: u32,
    ascendancy: Option<String>,
    nodes: BTreeSet<u32>,
    attribute_overrides: BTreeMap<u32, Attribute>,
    weapon_sets: BTreeMap<u32, WeaponSet>,
    variant_overrides: BTreeMap<u32, u32>,
    inputs: BTreeMap<String, ConfigValue>,
    custom_mods: Vec<(String, bool, Vec<String>)>,
    equipped: BTreeMap<String, String>,
    socket_groups: Vec<SocketGroup>,
    removed_groups: BTreeMap<RemovedKey, SocketGroup>,
    main_socket_group: f64,
}

impl State {
    /// The state of `build`, whose config inputs omit those equal to their default, as PoB saves
    /// them, with the config `placeholders` PoB holds.
    pub(crate) fn of(
        build: &Build,
        defaults: &ConfigDefaults,
        placeholders: &BTreeMap<String, f64>,
    ) -> Self {
        let spec = &build.passive_spec;
        let nodes: BTreeSet<u32> = spec.nodes.iter().map(|node| node.0).collect();
        let config = &build.config;
        Self {
            level: build.level.get(),
            class: spec.class.0,
            ascendancy: spec.ascendancy.as_ref().map(|id| id.0.clone()),
            attribute_overrides: (spec.attribute_overrides.iter())
                .map(|(node, attribute)| (node.0, attribute.clone()))
                .collect(),
            weapon_sets: (spec.weapon_sets.iter())
                .filter(|(node, _)| nodes.contains(&node.0))
                .map(|(node, set)| (node.0, *set))
                .collect(),
            variant_overrides: (spec.variant_overrides.iter())
                .map(|o| (o.node.0, o.effect.0))
                .collect(),
            nodes,
            inputs: (config.inputs.iter())
                .filter(|(key, value)| !is_default(key, value, placeholders, defaults))
                .map(|(key, value)| (key.clone(), value.clone()))
                .collect(),
            custom_mods: (config.custom_mods.iter())
                .map(|block| (block.title.clone(), block.enabled, block.lines().collect()))
                .collect(),
            equipped: equipped(build.items.as_ref()),
            socket_groups: (build.skills.groups.iter())
                .filter(|group| group.source.is_none())
                .cloned()
                .collect(),
            removed_groups: build.skills.removed.clone(),
            main_socket_group: build.main_socket_group,
        }
    }

    /// The names of the parts in which `self` and `other` differ.
    pub(crate) fn diff(&self, other: &Self) -> Vec<&'static str> {
        let parts = [
            ("level", self.level == other.level),
            ("class", self.class == other.class),
            ("ascendancy", self.ascendancy == other.ascendancy),
            ("nodes", self.nodes == other.nodes),
            (
                "attribute overrides",
                self.attribute_overrides == other.attribute_overrides,
            ),
            ("weapon sets", self.weapon_sets == other.weapon_sets),
            (
                "variant overrides",
                self.variant_overrides == other.variant_overrides,
            ),
            ("config inputs", self.inputs == other.inputs),
            ("custom mods", self.custom_mods == other.custom_mods),
            ("equipped items", self.equipped == other.equipped),
            ("socket groups", self.socket_groups == other.socket_groups),
            (
                "removed groups",
                self.removed_groups == other.removed_groups,
            ),
            (
                "main socket group",
                self.main_socket_group.to_bits() == other.main_socket_group.to_bits(),
            ),
        ];
        parts
            .into_iter()
            .filter(|(_, same)| !same)
            .map(|(name, _)| name)
            .collect()
    }
}

/// Whether PoB's save omits the input `key` with `value`: when it equals the set's placeholder,
/// else the option's default state, else the empty value of its type.
// Behaviour reference: src/Classes/ConfigTab.lua ConfigTabClass:GetDefaultState, Save @ 868135ae
#[expect(
    clippy::float_cmp,
    reason = "PoB's save compares the values with Lua's =="
)]
fn is_default(
    key: &str,
    value: &ConfigValue,
    placeholders: &BTreeMap<String, f64>,
    defaults: &ConfigDefaults,
) -> bool {
    if let Some(placeholder) = placeholders.get(key) {
        return matches!(value, ConfigValue::Number(n) if n == placeholder);
    }
    match (defaults.inputs.get(key), value) {
        (Some(ConfigInput::Number(d)), ConfigValue::Number(n)) => d == n,
        (Some(ConfigInput::Text(d)), ConfigValue::Text(t)) => **d == **t,
        (Some(ConfigInput::Boolean(d)), ConfigValue::Boolean(b)) => d == b,
        (Some(_), _) => false,
        (None, ConfigValue::Number(n)) => *n == 0.0,
        (None, ConfigValue::Text(t)) => t.is_empty(),
        (None, ConfigValue::Boolean(b)) => !b,
    }
}

/// The item id in each filled slot of the active item set: the `ItemSet` whose id is the
/// `activeItemSet`, else the first. A slot whose id Lua reads as nil or 0 is empty.
// Behaviour reference: src/Classes/ItemsTab.lua SetActiveItemSet, Save @ 868135ae
pub(crate) fn equipped(items: Option<&Element>) -> BTreeMap<String, String> {
    let Some(items) = items else {
        return BTreeMap::new();
    };
    let sets: Vec<&Element> = children(items, "ItemSet").collect();
    let active = attr(items, "activeItemSet").unwrap_or("1");
    let Some(set) = (sets.iter())
        .find(|set| attr(set, "id") == Some(active))
        .or(sets.first())
    else {
        return BTreeMap::new();
    };
    children(set, "Slot")
        .filter_map(|slot| {
            let id = attr(slot, "itemId")?;
            let filled = id.trim().parse::<f64>().is_ok_and(|n| n != 0.0);
            let name = attr(slot, "name").filter(|_| filled)?;
            Some((name.to_owned(), id.to_owned()))
        })
        .collect()
}

fn children<'a>(parent: &'a Element, name: &'a str) -> impl Iterator<Item = &'a Element> {
    parent.children.iter().filter_map(move |child| match child {
        Node::Element(element) if element.name == name => Some(element),
        _ => None,
    })
}

fn attr<'a>(element: &'a Element, name: &str) -> Option<&'a str> {
    (element.attributes.iter())
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.as_str())
}
