//! Stage 9: the passive tree's allocated counts, the weapon set and the allocated nodes' mods
//! (design note 0003 §2, §3.3).

// Behaviour reference: src/Modules/CalcSetup.lua calcs.initEnv (lines 1094-1095, 1150-1183, 1822),
// calcs.buildModListForNode (lines 203-414), src/Classes/PassiveSpec.lua Init, ImportFromNodeList,
// SelectClass, SelectAscendClass, ResetNodes, BuildAllDependsAndPaths (lines 1822-1866),
// src/Classes/PassiveTree.lua (lines 428-436), src/Classes/SkillsTab.lua GetSocketGroupWeaponSet,
// src/Classes/ItemsTab.lua Load @ 0ed218c5; src/Classes/ItemsTab.lua loadWeaponSet (lines 85-87),
// Load (lines 1300-1349) @ 868135ae

use std::collections::BTreeMap;
use std::fmt;

use tc_build::{Element, Node as XmlNode};
use tc_core::calc::pob_math::lua::{Scalar, tonumber, tostring};
use tc_core::model::{
    JewelFunc, ModKind, ModName, ModValue, Modifier, Tag, TagKind, VarId, VarSet,
};
use tc_core::{ModSource, ParseResult};
use tc_data::{AltQuality, GameData, Node, NodeId, NodeKind};
use tc_item::Rarity;
use tc_moddb::{QueryCfg, Rounding};

use super::gear::{Gear, TreeJewel};
use super::new_mod::{NewMod, condition};
use super::radius::{
    RadiusJewel, RadiusJewels, Unmodelled, Visited, effect_scale, increase_of, jewel_effects,
    no_effect, radius_index, scales_small,
};
use super::walk::{Walk, walk};
use super::{AllocatedNode, Setup};
use crate::{
    CalcError, DiagnosticKind, InvocationId, LineOrigin, LineProblem, OutFamily, Stage, StageCtx,
    StageId,
};

/// The mods whose effect `buildModListForNode` or `perform` applies and the engine does not model
/// yet, with the mechanic they are reported as. The mods themselves are added.
const NODE_EFFECTS: [(&str, &str); 6] = [
    ("CanExplode", "tree.explode"),
    ("SmallPassiveSkillEffect", "tree.small_passive_effect"),
    ("PassiveSkillHasNoEffect", "tree.node_effects"),
    ("AllocatedPassiveSkillHasNoEffect", "tree.node_effects"),
    ("PassiveSkillEffect", "tree.node_effects"),
    ("PassiveSkillHasOtherEffect", "tree.node_effects"),
];

/// The mods of [`NODE_EFFECTS`] whose effect the tree pass applies.
const MODELLED_EFFECTS: [&str; 3] = [
    "PassiveSkillHasNoEffect",
    "AllocatedPassiveSkillHasNoEffect",
    "PassiveSkillEffect",
];

/// Whether the tree pass applies `modifier`'s effect on its node.
fn is_modelled(modifier: &Modifier) -> bool {
    matches!(&modifier.name, ModName::Stat(stat) if MODELLED_EFFECTS.contains(&stat.pob_name()))
}

/// The mods by which items and other sources allocate passive nodes before the tree's mods are
/// added (`CalcSetup.lua:1825-1852`), which the engine does not model yet.
const GRANTED_NODES: [&str; 2] = ["GrantedPassive", "GrantedAscendancyNode"];

/// Adds `Multiplier:AllocatedNotable`, `Multiplier:AllocatedConnectedNotable`,
/// `Condition:WeaponSet<n>`, then every allocated node's mods in PoB's `pairs` order.
pub(super) struct Tree<'d> {
    pub(super) setup: &'d Setup<'d>,
    pub(super) data: &'d GameData,
    pub(super) source: &'d dyn ModSource,
    pub(super) gear: Gear<'d>,
}

impl fmt::Debug for Tree<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Tree")
            .field("setup", &self.setup)
            .finish_non_exhaustive()
    }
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
        let store = ctx.state().mod_db(actor)?;
        let granted = GRANTED_NODES.map(ModName::from_pob);
        let cfg = QueryCfg::default();
        if ctx.query(|world, budget| world.has_mod(store, ModKind::List, &cfg, &granted, budget))? {
            ctx.diagnose(DiagnosticKind::Unsupported {
                mechanic: "tree.granted_nodes",
            })?;
        }
        let setup = self.setup;
        let notables = setup.notables();
        for (name, count) in [
            ("Multiplier:AllocatedNotable", notables.all),
            ("Multiplier:AllocatedConnectedNotable", notables.armour),
        ] {
            if count > 0 {
                let modifier = NewMod::new(name, ModKind::Base, f64::from(count));
                ctx.add_mod(actor, modifier.build())?;
            }
        }
        let set = tostring(setup.skills().weapon_set());
        let condition = NewMod::new(&format!("Condition:WeaponSet{set}"), ModKind::Flag, true);
        ctx.add_mod(actor, condition.source("Weapon Set").build())?;
        if !setup.unknown().is_empty() {
            let mechanic = "tree.cluster_nodes";
            ctx.diagnose(DiagnosticKind::Unsupported { mechanic })?;
        }
        for &mechanic in setup.unsupported() {
            ctx.diagnose(DiagnosticKind::Unsupported { mechanic })?;
        }
        if !setup.pruned().is_empty() {
            ctx.diagnose(DiagnosticKind::PrunedNodes {
                nodes: setup.pruned().into(),
            })?;
        }
        let jewels = self.gear.tree_jewels(ctx)?;
        let mut radius = self.radius_jewels(ctx, &jewels)?;
        ctx.charge_iter(setup.allocated().len())?;
        let mut reported = Vec::new();
        for allocated in setup.allocated() {
            let Some(mods) = self.node_mods(ctx, allocated, &mut radius, &mut reported)? else {
                continue;
            };
            for mechanic in mods
                .iter()
                .filter(|m| !is_modelled(m))
                .filter_map(node_effect)
            {
                report(ctx, &mut reported, mechanic)?;
            }
            if mods.iter().any(is_gemling_quality) {
                ctx.set_alt_quality(AltQuality::With);
            }
            for modifier in mods {
                ctx.add_mod(actor, modifier)?;
            }
        }
        self.visit_extra_nodes(ctx, &mut radius, &mut reported)?;
        for modifier in radius.finish() {
            ctx.add_mod(actor, modifier)?;
        }
        Ok(())
    }
}

/// Reports `mechanic` once per run.
fn report(
    ctx: &mut StageCtx<'_>,
    reported: &mut Vec<&'static str>,
    mechanic: &'static str,
) -> Result<(), CalcError> {
    if !reported.contains(&mechanic) {
        reported.push(mechanic);
        ctx.diagnose(DiagnosticKind::Unsupported { mechanic })?;
    }
    Ok(())
}

impl<'d> Tree<'d> {
    /// PoB's radius jewel list: one entry per function of each jewel with a radius in an
    /// allocated socket that is not sinister. A timeless jewel, a `Variable` radius and a
    /// function the engine does not bind are reported.
    fn radius_jewels(
        &self,
        ctx: &mut StageCtx<'_>,
        jewels: &[TreeJewel<'d>],
    ) -> Result<RadiusJewels<'d>, CalcError> {
        let mut radius = Vec::new();
        let mut increase = None;
        for jewel in jewels {
            if jewel.base.sub_type.as_deref() == Some("Timeless") {
                ctx.diagnose(DiagnosticKind::Unsupported {
                    mechanic: "tree.timeless_jewels",
                })?;
            }
            let Some(socket) = self.data.node(NodeId::new(jewel.socket)) else {
                continue;
            };
            let Some(label) = jewel.item.jewel_radius_label.as_deref() else {
                continue;
            };
            let Some(mut index) = radius_index(self.data, socket, label) else {
                continue;
            };
            let non_unique = !matches!(jewel.item.rarity, Rarity::Unique | Rarity::Relic);
            if jewel.base.sub_type.as_deref() == Some("Radius") && non_unique {
                let increase = match increase {
                    Some(increase) => increase,
                    None => *increase.insert(self.time_lost_radius_increase(ctx)?),
                };
                index = self.data.jewel_radii().time_lost(index, increase);
            }
            let jewel_func = ModName::from_pob("JewelFunc");
            let mut funcs: Vec<&JewelFunc> = Vec::new();
            for modifier in jewel.mods.iter().filter(|m| m.name == jewel_func) {
                match &modifier.value {
                    ModValue::JewelFunc(func) => funcs.push(func),
                    _ => ctx.diagnose(DiagnosticKind::Unsupported {
                        mechanic: "tree.radius_function",
                    })?,
                }
            }
            let weapon_set = (self.setup.allocated().iter())
                .find(|node| node.node.id == socket.id)
                .and_then(AllocatedNode::alloc_mode);
            if weapon_set != Some(0) && !funcs.is_empty() {
                ctx.diagnose(DiagnosticKind::Unsupported {
                    mechanic: "tree.radius_function",
                })?;
            }
            let base = &jewel.item.base_name;
            radius.push(RadiusJewel {
                socket,
                radius: index,
                funcs,
                time_lost: base.contains("Time-Lost") || base.contains("Timeless Jewel"),
            });
        }
        let (mut radius, unbound) = RadiusJewels::new(self.data, &radius);
        for mechanic in unbound.into_iter().take(1) {
            ctx.diagnose(DiagnosticKind::Unsupported { mechanic })?;
        }
        for inner in radius.inner_lines() {
            ctx.charge_iter(1)?;
            match ctx.parse(self.source, inner.line())? {
                Some(ParseResult { mods, extra }) => {
                    if inner.answer(mods, extra.is_some()).is_err() {
                        ctx.diagnose(DiagnosticKind::Unsupported {
                            mechanic: "tree.radius_function",
                        })?;
                    }
                }
                None => ctx.diagnose(DiagnosticKind::ModLine {
                    origin: LineOrigin::TreeNode {
                        node: inner.socket.get(),
                    },
                    line: inner.line().into(),
                    problem: LineProblem::NotInSource,
                })?,
            }
        }
        radius.refresh_caches();
        Ok(radius)
    }

    /// `NonUniqueTimeLostJewelRadius` over the mods of the allocated nodes before any radius
    /// jewel, of the nodes allocated for both weapon sets; a node it cannot sum is reported.
    fn time_lost_radius_increase(&self, ctx: &mut StageCtx<'_>) -> Result<f64, CalcError> {
        let name = ModName::from_pob("NonUniqueTimeLostJewelRadius");
        let mut increase = 0.0;
        for allocated in self.setup.allocated() {
            let node = allocated.node;
            let mods = if node.kind == NodeKind::Keystone {
                allocated.keystone_mod.into_iter().cloned().collect()
            } else {
                let stats = StatLines {
                    node,
                    stats: allocated.stats,
                    source: allocated.source,
                };
                let Some(mods) = stats.mods(ctx, self.source)? else {
                    continue;
                };
                mods
            };
            if !mods.iter().any(|modifier| modifier.name == name) {
                continue;
            }
            match (allocated.alloc_mode(), increase_of(&mods, &name)) {
                (Some(0), Ok(sum)) => increase += sum,
                (Some(_), Ok(_)) => {}
                (None, _) | (_, Err(Unmodelled)) => ctx.diagnose(DiagnosticKind::Unsupported {
                    mechanic: "tree.radius_function",
                })?,
            }
        }
        Ok(increase)
    }

    /// Runs the radius passes over the unallocated nodes `buildModListForNodeList` also visits,
    /// for what the functions gather from them.
    fn visit_extra_nodes(
        &self,
        ctx: &mut StageCtx<'_>,
        radius: &mut RadiusJewels<'d>,
        reported: &mut Vec<&'static str>,
    ) -> Result<(), CalcError> {
        let setup = self.setup;
        let allocated = |id: NodeId| setup.allocated().iter().any(|node| node.node.id == id);
        let extra = radius.extra_nodes(allocated);
        ctx.charge_iter(extra.len())?;
        for id in extra {
            let Some(node) = self.data.node(id) else {
                continue;
            };
            let mods = if node.kind == NodeKind::Keystone {
                node.keystone_mod.iter().cloned().collect()
            } else {
                let Some(mods) = node_mod_list(ctx, self.source, node)? else {
                    continue;
                };
                mods
            };
            let passes = Passes {
                node,
                allocated: false,
                shared: 0,
                radius,
                reported,
            };
            passes.run(ctx, mods)?;
        }
        Ok(())
    }

    /// The mods `buildModListForNode` gives `allocated`: a keystone's own mod, or the mods of
    /// its stat lines and its `ConnectedTo` flags, after the second radius pass, with the weapon
    /// set it is allocated for. `None` when the mod source has no answer for one of its lines,
    /// which is reported.
    fn node_mods(
        &self,
        ctx: &mut StageCtx<'_>,
        allocated: &AllocatedNode<'d>,
        radius: &mut RadiusJewels<'_>,
        reported: &mut Vec<&'static str>,
    ) -> Result<Option<Vec<Modifier>>, CalcError> {
        let node = allocated.node;
        let mods = if node.kind == NodeKind::Keystone {
            allocated.keystone_mod.into_iter().cloned().collect()
        } else {
            let stats = StatLines {
                node,
                stats: allocated.stats,
                source: allocated.source,
            };
            let Some(mut mods) = stats.mods(ctx, self.source)? else {
                return Ok(None);
            };
            if std::ptr::eq(allocated.stats, &*node.stats) {
                mods.extend(connected_flags(node));
            }
            mods
        };
        let shared = if allocated.alloc_mode() == Some(0) {
            0
        } else {
            mods.len()
        };
        let passes = Passes {
            node,
            allocated: true,
            shared,
            radius,
            reported,
        };
        let mut mods = passes.run(ctx, mods)?;
        let Some(mode) = allocated.alloc_mode() else {
            let mechanic = "tree.weapon_sets";
            ctx.diagnose(DiagnosticKind::Unsupported { mechanic })?;
            return Ok(Some(mods));
        };
        if mods.iter().any(Modifier::is_gapped) {
            let mechanic = "tree.gapped_tags";
            ctx.diagnose(DiagnosticKind::Unsupported { mechanic })?;
            return Ok(Some(mods));
        }
        let mode = (mode > 0).then_some(mode);
        for modifier in &mut mods {
            set_weapon_set(modifier, mode);
        }
        let effects = jewel_effects(&mods, self.setup.skills().weapon_set());
        let plain = !node.is_attribute && node.ascendancy.is_none();
        let increase = match node.kind {
            NodeKind::Normal if plain && scales_small(effects.small) => Some(effects.small),
            NodeKind::Notable if plain && effects.notable > 0.0 => Some(effects.notable),
            _ => None,
        };
        if let Some(increase) = increase {
            mods = scale_list(ctx, mods, 1.0 + increase / 100.0)?;
        }
        Ok(Some(mods))
    }
}

/// `buildModListForNode` up to its second radius pass: the first pass, the no-effect flags, the
/// `PassiveSkillEffect` scaling and the second pass, over one node's mods.
struct Passes<'p, 'd> {
    node: &'p Node,
    allocated: bool,
    shared: usize,
    radius: &'p mut RadiusJewels<'d>,
    reported: &'p mut Vec<&'static str>,
}

impl Passes<'_, '_> {
    fn run(
        self,
        ctx: &mut StageCtx<'_>,
        mut mods: Vec<Modifier>,
    ) -> Result<Vec<Modifier>, CalcError> {
        let node = Visited {
            id: self.node.id,
            kind: self.node.kind,
            is_attribute: self.node.is_attribute,
        };
        self.radius.first_pass(&node, &mut mods);
        let unmodelled = "tree.radius_function";
        let mut shared = self.shared;
        match no_effect(mods.get(shared..).unwrap_or_default(), self.allocated) {
            Ok(true) => {
                mods.clear();
                shared = 0;
            }
            Ok(false) => {}
            Err(Unmodelled) => report(ctx, self.reported, unmodelled)?,
        }
        match effect_scale(mods.get(shared..).unwrap_or_default()) {
            Ok(scale) => mods = scale_list(ctx, mods, scale)?,
            Err(Unmodelled) => report(ctx, self.reported, unmodelled)?,
        }
        let read = mods.get(shared..).unwrap_or_default();
        if self
            .radius
            .second_pass(node.id, self.allocated, read)
            .is_err()
        {
            report(ctx, self.reported, unmodelled)?;
        }
        Ok(mods)
    }
}

/// `ScaleAddList`: `mods` scaled by `scale`, each as `ScaleAddMod` scales it.
fn scale_list(
    ctx: &StageCtx<'_>,
    mods: Vec<Modifier>,
    scale: f64,
) -> Result<Vec<Modifier>, CalcError> {
    (mods.into_iter())
        .map(|modifier| ctx.scaled(modifier, scale, Rounding::Truncate))
        .collect()
}

pub(in crate::stages) fn node_mod_list(
    ctx: &mut StageCtx<'_>,
    source: &dyn ModSource,
    node: &Node,
) -> Result<Option<Vec<Modifier>>, CalcError> {
    let stats = StatLines {
        node,
        stats: &node.stats,
        source: node.id,
    };
    let Some(mut mods) = stats.mods(ctx, source)? else {
        return Ok(None);
    };
    mods.extend(connected_flags(node));
    Ok(Some(mods))
}

struct StatLines<'n> {
    node: &'n Node,
    stats: &'n [Box<str>],
    source: NodeId,
}

impl StatLines<'_> {
    fn mods(
        &self,
        ctx: &mut StageCtx<'_>,
        source: &dyn ModSource,
    ) -> Result<Option<Vec<Modifier>>, CalcError> {
        let mut mods = match walk(ctx, source, self.stats)? {
            Walk::Mods(mods) => mods,
            Walk::NotInSource(line) => {
                ctx.diagnose(DiagnosticKind::ModLine {
                    origin: LineOrigin::TreeNode {
                        node: self.node.id.get(),
                    },
                    line,
                    problem: LineProblem::NotInSource,
                })?;
                return Ok(None);
            }
        };
        let source = format!("Tree:{}", self.source.get());
        for modifier in &mut mods {
            modifier.set_source(&source);
        }
        Ok(Some(mods))
    }
}

/// A `Condition:ConnectedTo<Class>Start` flag, which the tree adds to a node next to a class
/// start after parsing its stats.
fn connected_flags(node: &Node) -> impl Iterator<Item = Modifier> {
    node.mods
        .iter()
        .filter(|modifier| {
            matches!(&modifier.name, ModName::Condition(var) if var.pob_name().starts_with("ConnectedTo"))
        })
        .cloned()
}

/// Whether `modifier` sets the `GemlingQuality` flag of PoB's `nodesModsList:Flag(nil, ...)`,
/// whose empty cfg and list match only an untagged mod with no flags or keyword flags.
fn is_gemling_quality(modifier: &Modifier) -> bool {
    matches!(&modifier.name, ModName::Stat(stat) if stat.pob_name() == "GemlingQuality")
        && modifier.kind == ModKind::Flag
        && !matches!(modifier.value, ModValue::Bool(false))
        && modifier.flags.is_empty()
        && modifier.keyword_flags.is_empty()
        && modifier.tags.is_empty()
}

/// The mechanic `modifier` needs, if the engine does not model it.
pub(in crate::stages) fn node_effect(modifier: &Modifier) -> Option<&'static str> {
    let ModName::Stat(stat) = &modifier.name else {
        return None;
    };
    NODE_EFFECTS
        .iter()
        .find(|(name, _)| *name == stat.pob_name())
        .map(|&(_, mechanic)| mechanic)
}

/// Points the mod's `WeaponSet` conditions at the node's weapon set `mode`, or drops them for a
/// node allocated for both; a node of one set adds the condition when the mod has none.
fn set_weapon_set(modifier: &mut Modifier, mode: Option<u8>) {
    let mut found = false;
    let mut tags = Vec::from(std::mem::take(&mut modifier.tags));
    tags.retain_mut(|tag| {
        let TagKind::Condition(condition) = &mut tag.kind else {
            return true;
        };
        let VarSet::One(var) = &mut condition.vars else {
            return true;
        };
        if !var.pob_name().starts_with("WeaponSet") {
            return true;
        }
        found = true;
        match mode {
            Some(mode) => {
                *var = VarId::from_pob(&format!("WeaponSet{mode}"));
                true
            }
            None => false,
        }
    });
    if !found && let Some(mode) = mode {
        tags.push(Tag {
            kind: condition(&format!("WeaponSet{mode}")),
            global_limit: None,
            unscalable: false,
        });
    }
    modifier.tags = tags.into();
}

/// Lua's `tonumber` on an optional attribute: `None` where Lua gives nil.
pub(super) fn lua_number(text: Option<&str>) -> Option<f64> {
    text.and_then(|text| tonumber(Scalar::String(text.as_bytes())))
}

/// The value of `element`'s attribute `name`.
pub(super) fn attr<'e>(element: &'e Element, name: &str) -> Option<&'e str> {
    element
        .attributes
        .iter()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.as_str())
}

/// `loadWeaponSet`: `element`'s `weaponSet` as Lua's `tonumber` reads it, else 2 when it uses
/// the second weapon set, else 1.
fn load_weapon_set(element: &Element) -> f64 {
    lua_number(attr(element, "weaponSet")).unwrap_or_else(|| {
        if attr(element, "useSecondWeaponSet") == Some("true") {
            2.0
        } else {
            1.0
        }
    })
}

/// The active item set's weapon set, as PoB loads it: the active `ItemSet`'s, else the first
/// one's, else the `Items` element's when there is no item set.
pub(super) fn weapon_set(items: Option<&Element>) -> f64 {
    let Some(items) = items else {
        return 1.0;
    };
    active_item_set(items).map_or_else(|| load_weapon_set(items), load_weapon_set)
}

/// The item set PoB activates at load: the `ItemSet` the `activeItemSet` attribute names, else
/// the first one; `None` when there is no item set.
pub(super) fn active_item_set(items: &Element) -> Option<&Element> {
    let sets = item_sets(items);
    let active = lua_number(attr(items, "activeItemSet")).unwrap_or(1.0);
    sets.by_id
        .get(&key(active))
        .or_else(|| sets.by_id.get(&sets.first?))
        .copied()
}

/// The item sets `ItemsTab:Load` creates: by id, a later set replacing an earlier one with its
/// id, and the id of the first.
struct ItemSets<'e> {
    by_id: BTreeMap<u64, &'e Element>,
    first: Option<u64>,
}

/// The `ItemSet` children of `items` as `CreateItemSet` keys them: by their `id` as Lua's
/// `tonumber` reads it, else by the smallest id from 1 that no set has yet.
fn item_sets(items: &Element) -> ItemSets<'_> {
    let mut sets = ItemSets {
        by_id: BTreeMap::new(),
        first: None,
    };
    let mut free: u32 = 1;
    let elements = items.children.iter().filter_map(|child| match child {
        XmlNode::Element(element) if element.name == "ItemSet" => Some(element),
        _ => None,
    });
    for element in elements {
        let id = match lua_number(attr(element, "id")) {
            Some(id) => key(id),
            None => {
                while sets.by_id.contains_key(&key(f64::from(free))) {
                    free = free.saturating_add(1);
                }
                key(f64::from(free))
            }
        };
        sets.by_id.insert(id, element);
        sets.first.get_or_insert(id);
    }
    sets
}

/// A Lua number as a table key: `-0` and `0` are one key.
pub(super) fn key(number: f64) -> u64 {
    if number == 0.0 { 0.0_f64 } else { number }.to_bits()
}

#[cfg(test)]
mod tests {
    use tc_core::canon;

    use super::*;

    fn decode(tags: &[&str]) -> Modifier {
        let tags: String = tags
            .iter()
            .zip(1..)
            .map(|(tag, index)| format!(r##""#{index}":{tag},"##))
            .collect();
        let json = format!(
            r#"{{{tags}"flags":0,"keywordFlags":0,"name":"Life","type":"BASE","value":1}}"#
        );
        Modifier::try_from(&canon::decode(json.as_bytes()).unwrap()).unwrap()
    }

    /// The weapon set of the `<Items>` element `xml`.
    fn items_weapon_set(xml: &str) -> f64 {
        let budget = &mut tc_core::RequestBudget::default();
        let items = tc_build::parse(xml.as_bytes(), &tc_build::Limits::default(), budget).unwrap();
        weapon_set(Some(&items))
    }

    #[test]
    fn weapon_set_reads_weapon_set_before_the_legacy_flag() {
        let second = r#"useSecondWeaponSet="true""#;
        for (set, want) in [
            (r#"weaponSet="2""#, 2.0),
            (r#"weaponSet="3""#, 3.0),
            (&format!(r#"weaponSet="1" {second}"#), 1.0),
            (&format!(r#"weaponSet="x" {second}"#), 2.0),
            (second, 2.0),
            (r#"weaponSet=" 0x3 ""#, 3.0),
            ("", 1.0),
        ] {
            let in_set = format!(r#"<Items activeItemSet="1"><ItemSet id="1" {set}/></Items>"#);
            assert_eq!(items_weapon_set(&in_set), want, "ItemSet {set}");
            let alone = format!("<Items {set}/>");
            assert_eq!(items_weapon_set(&alone), want, "Items {set}");
        }
    }

    #[test]
    fn weapon_set_takes_the_active_item_set_over_the_items_element() {
        let xml = r#"<Items activeItemSet="2" weaponSet="3"><ItemSet id="1" weaponSet="1"/>
            <ItemSet id="2" weaponSet="2"/></Items>"#;
        assert_eq!(items_weapon_set(xml), 2.0);
        let unknown =
            r#"<Items activeItemSet="9" weaponSet="3"><ItemSet id="1" weaponSet="2"/></Items>"#;
        assert_eq!(items_weapon_set(unknown), 2.0);
    }

    #[test]
    fn weapon_set_gives_an_item_set_without_an_id_the_first_free_id() {
        for (xml, want) in [
            (
                r#"<Items activeItemSet="2"><ItemSet weaponSet="2"/><ItemSet id="1" weaponSet="3"/>
                <ItemSet weaponSet="1"/></Items>"#,
                1.0,
            ),
            (
                r#"<Items activeItemSet="1"><ItemSet id="1" weaponSet="2"/><ItemSet weaponSet="3"/></Items>"#,
                2.0,
            ),
            (
                r#"<Items activeItemSet="2"><ItemSet id="1" weaponSet="2"/><ItemSet weaponSet="3"/></Items>"#,
                3.0,
            ),
            (
                r#"<Items activeItemSet="-0"><ItemSet id="0" weaponSet="2"/></Items>"#,
                2.0,
            ),
        ] {
            assert_eq!(items_weapon_set(xml), want, "{xml}");
        }
    }

    #[test]
    fn set_weapon_set_rewrites_drops_or_adds_the_condition() {
        let set1 = r#"{"type":"Condition","var":"WeaponSet1"}"#;
        let set2 = r#"{"type":"Condition","var":"WeaponSet2"}"#;
        let other = r#"{"type":"Condition","var":"Other"}"#;
        let list = r#"{"type":"Condition","varList":["WeaponSet1"]}"#;
        let cases: [(&[&str], _, &[&str]); 4] = [
            (&[set1, other], Some(2), &[set2, other]),
            (&[set1, other, list], None, &[other, list]),
            (&[other], Some(1), &[other, set1]),
            (&[other], None, &[other]),
        ];
        for (tags, mode, want) in cases {
            let mut modifier = decode(tags);
            set_weapon_set(&mut modifier, mode);
            assert_eq!(modifier, decode(want), "{tags:?} {mode:?}");
        }
    }
}
