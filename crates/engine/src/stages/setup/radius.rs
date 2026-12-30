// Behaviour reference: src/Modules/CalcSetup.lua refreshJewelStatCache (lines 165-181),
// defaultRadiusJewelFunc (lines 751-758), calcs.buildModListForNode § first pass (lines
// 212-236), § second pass (lines 274-290), calcs.buildModListForNodeList
// (lines 412-459), calcs.initEnv § radiusJewelList (lines 1335-1366); src/Modules/ModParser.lua
// jewelOtherFuncs (lines 7195-7262), getPerStat (lines 7294-7301), getThreshold (lines 7356-7379), the jewelFuncList entries
// (lines 7448-7471) @ 868135ae

use std::collections::BTreeSet;

use tc_core::calc::pob_math::lua::{Scalar, tonumber};
use tc_core::canon::CanonValue;
use tc_core::model::{
    EffectType, GlobalEffectTag, JewelFunc, JewelFuncKind, JewelFuncStage, KeywordFlags, ModFlags,
    ModKind, ModName, ModValue, Modifier, NameMatch, OneOrList, Tag, TagKind, VarId, VarSet,
};
use tc_data::{Captured, GameData, HandlerRef, JewelSocket, Node, NodeId, NodeKind, RadiusIndex};

use super::new_mod::NewMod;

/// The closure `getPerStat` returns: its site and source digest.
const PER_STAT: (&str, &str) = ("Modules/ModParser.lua:7295", "84fb4727ef759ef0");

/// The closure `getThreshold` returns.
const THRESHOLD: (&str, &str) = ("Modules/ModParser.lua:7358", "9507f8a634a06c0f");

/// The `jewelOtherFuncs` wrapper every `Other` entry's function is.
const IN_RADIUS: (&str, &str) = ("Modules/ModParser.lua:7450", "ad7a66082dcb2878");

/// The `jewelOtherFuncs` entries the engine implements, by the site and source digest of the
/// entry's own function, the wrapper's upvalue `v`.
const OTHER_FUNCS: [((&str, &str), OtherKind); 6] = [
    (
        ("Modules/ModParser.lua:7196", "f9f14323ec692c7d"),
        OtherKind::SmallEffect,
    ),
    (
        ("Modules/ModParser.lua:7204", "be92a9d8473b8e91"),
        OtherKind::NotableEffect,
    ),
    (
        ("Modules/ModParser.lua:7249", "5ef0bf286ebb419b"),
        OtherKind::NonKeystoneEffect,
    ),
    (
        ("Modules/ModParser.lua:7256", "97e72fd973dad500"),
        OtherKind::NotablesGrantNothing,
    ),
    (
        ("Modules/ModParser.lua:7261", "a81c521baeb7e5dd"),
        OtherKind::SmallsGrantNothing,
    ),
    (
        ("Modules/ModParser.lua:7212", "104934dc900fe3c6"),
        OtherKind::AlsoGrant,
    ),
];

/// The helpers the `… also grant` function calls, which [`capitalize_words`] and the node match
/// follow.
const ALSO_GRANT_HELPERS: [(&str, (&str, &str)); 2] = [
    (
        "capitalizeWordsInString",
        ("Modules/ModParser.lua:7112", "49835202a15c39f5"),
    ),
    (
        "firstToUpper",
        ("Modules/ModParser.lua:13", "c9b7ce132a8e74f1"),
    ),
];

/// The words `capitalizeWordsInString` leaves in lower case.
const UNCAPITALIZED: [&str; 17] = [
    "increased",
    "with",
    "to",
    "when",
    "by",
    "if",
    "you",
    "haven't",
    "been",
    "deal",
    "reduced",
    "of",
    "on",
    "from",
    "your",
    "chance",
    "inflict",
];

/// The attribute total a threshold jewel's bonus needs.
const THRESHOLD_TOTAL: f64 = 40.0;

/// A socketed jewel's radius, PoB's `jewelRadiusIndex` after its upgrades, and its functions.
#[derive(Debug)]
pub(super) struct RadiusJewel<'d, 'j> {
    pub(super) socket: &'d Node,
    pub(super) radius: RadiusIndex,
    pub(super) funcs: Vec<&'j JewelFunc>,
    /// Whether its base is a Time-Lost jewel, whose `Other` functions the first pass takes from
    /// the cache.
    pub(super) time_lost: bool,
}

/// What the functions read of a node they visit: PoB's `node.type` and `node.isAttribute`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Visited {
    pub(super) id: NodeId,
    pub(super) kind: NodeKind,
    pub(super) is_attribute: bool,
}

/// What a radius jewel does with the nodes in its radius, bound from its `JewelFunc` value.
#[derive(Clone, Debug, PartialEq)]
enum Func {
    /// `defaultRadiusJewelFunc`, of a jewel with a radius and no function: a tally of the
    /// attributes in radius that no output reads.
    Tally,
    PerStat(PerStat),
    Threshold(Threshold),
    Other(Other),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum OtherKind {
    SmallEffect,
    NotableEffect,
    NonKeystoneEffect,
    NotablesGrantNothing,
    SmallsGrantNothing,
    AlsoGrant,
}

/// A `jewelOtherFuncs` function: the mods it adds to each node it visits.
#[derive(Clone, Debug, PartialEq)]
struct Other {
    kind: OtherKind,
    /// The number PoB captured, as text and as `tonumber` reads it.
    number: Option<(Box<str>, f64)>,
    grant: Option<Box<Grant>>,
}

/// What `… also grant <line>` grants: the node type it names, as PoB's `firstToUpper` gives it,
/// its inner line and, once parsed, the mods the line gives each node.
#[derive(Clone, Debug, PartialEq)]
struct Grant {
    node_type: String,
    line: Box<str>,
    mods: Vec<Modifier>,
}

/// `getPerStat(dst, modType, flags, stat, factor)`: `dst` from `stat` on the nodes it visits.
#[derive(Clone, Debug, PartialEq)]
struct PerStat {
    dst: ModName,
    kind: ModKind,
    flags: ModFlags,
    stat: ModName,
    factor: f64,
}

/// `getThreshold(attrib, …)`: `base` once the attributes on the nodes it visits total 40.
#[derive(Clone, Debug, PartialEq)]
struct Threshold {
    attributes: Box<[ModName]>,
    base: Modifier,
}

/// A function's `data`: what it gathered from the nodes it visited, `None` before any.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Gathered {
    Nothing,
    Sum(Option<f64>),
}

/// An entry of PoB's `env.radiusJewelList`.
#[derive(Debug)]
struct Entry<'d> {
    socket: NodeId,
    time_lost: bool,
    nodes: &'d [NodeId],
    kind: JewelFuncKind,
    func: Func,
    source: String,
    gathered: Gathered,
}

/// The radius jewel list of the tree pass, in socket order, one entry per function.
#[derive(Debug, Default)]
pub(super) struct RadiusJewels<'d> {
    entries: Vec<Entry<'d>>,
    /// Per Time-Lost socket, what its `Other` functions add to a small, an attribute and a
    /// notable node, as PoB's cache holds it.
    caches: Vec<(NodeId, [Vec<Modifier>; 3])>,
}

/// A node's mods hold what a function sums with tags or a non-number value, which the tree pass
/// does not evaluate.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Unmodelled;

impl<'d> RadiusJewels<'d> {
    /// The list of `jewels`, with the mechanic of each function the engine does not bind.
    pub(super) fn new(
        data: &GameData,
        jewels: &[RadiusJewel<'d, '_>],
    ) -> (Self, Vec<&'static str>) {
        let mut entries = Vec::new();
        let mut unbound = Vec::new();
        for jewel in jewels {
            let nodes = jewel.socket.in_radius(jewel.radius).unwrap_or_default();
            let source = format!("Tree:{}", jewel.socket.id.get());
            let defaults = [(JewelFuncKind::Itself, Some(Func::Tally))];
            let funcs: Vec<(JewelFuncKind, Option<Func>)> = if jewel.funcs.is_empty() {
                defaults.into()
            } else {
                (jewel.funcs.iter())
                    .map(|func| (func.kind, bind(data, func)))
                    .collect()
            };
            for (kind, func) in funcs {
                let Some(func) = func else {
                    unbound.push("tree.radius_function");
                    continue;
                };
                let gathered = match func {
                    Func::Tally | Func::Other(_) => Gathered::Nothing,
                    Func::PerStat(_) | Func::Threshold(_) => Gathered::Sum(None),
                };
                entries.push(Entry {
                    socket: jewel.socket.id,
                    time_lost: jewel.time_lost,
                    nodes,
                    kind,
                    func,
                    source: source.clone(),
                    gathered,
                });
            }
        }
        let mut radius = Self {
            entries,
            caches: Vec::new(),
        };
        radius.refresh_caches();
        (radius, unbound)
    }

    /// Fills PoB's cache of each Time-Lost jewel's `Other` functions, once their inner lines are
    /// answered.
    pub(super) fn refresh_caches(&mut self) {
        let mut caches: Vec<(NodeId, [Vec<Modifier>; 3])> = Vec::new();
        for entry in self.entries.iter().filter(|entry| entry.time_lost) {
            if caches.iter().any(|(socket, _)| *socket == entry.socket) {
                continue;
            }
            let lists = CACHED.map(|(kind, is_attribute)| {
                let node = Visited {
                    id: entry.socket,
                    kind,
                    is_attribute,
                };
                (self.entries.iter())
                    .filter(|other| other.socket == entry.socket)
                    .flat_map(|other| other.other_mods(&node))
                    .collect()
            });
            caches.push((entry.socket, lists));
        }
        self.caches = caches;
    }

    /// The inner lines of the `… also grant` functions, each with the mods it grants to fill.
    pub(super) fn inner_lines(&mut self) -> impl Iterator<Item = InnerLine<'_>> {
        (self.entries.iter_mut()).filter_map(|entry| {
            let Func::Other(Other {
                grant: Some(grant), ..
            }) = &mut entry.func
            else {
                return None;
            };
            Some(InnerLine {
                socket: entry.socket,
                source: &entry.source,
                grant,
            })
        })
    }

    /// The first radius pass over `node`'s mods `mods`: each `Other` entry whose radius holds
    /// it, in list order, until the first of a Time-Lost jewel, which adds its socket's cached
    /// mods to a small or notable node and ends the pass.
    pub(super) fn first_pass(&self, node: &Visited, mods: &mut Vec<Modifier>) {
        for entry in &self.entries {
            if entry.kind != JewelFuncKind::Other || entry.nodes.binary_search(&node.id).is_err() {
                continue;
            }
            if !entry.time_lost {
                mods.extend(entry.other_mods(node));
                continue;
            }
            let list = match (node.kind, node.is_attribute) {
                (NodeKind::Normal, false) => 0,
                (NodeKind::Normal, true) => 1,
                (NodeKind::Notable, _) => 2,
                _ => continue,
            };
            let cache = self
                .caches
                .iter()
                .find(|(socket, _)| *socket == entry.socket);
            if let Some(list) = cache.and_then(|(_, lists)| lists.get(list)) {
                mods.extend(list.iter().cloned());
            }
            break;
        }
    }

    /// The unallocated nodes `buildModListForNodeList` also visits: those in the radius of an
    /// entry that is not `Self`.
    pub(super) fn extra_nodes(&self, allocated: impl Fn(NodeId) -> bool) -> BTreeSet<NodeId> {
        (self.entries.iter())
            .filter(|entry| entry.kind != JewelFuncKind::Itself)
            .flat_map(|entry| entry.nodes.iter().copied())
            .filter(|&id| !allocated(id))
            .collect()
    }

    /// The second radius pass over `node`'s mods `mods`: each `Threshold` entry whose radius
    /// holds it, and each `Self` entry if it is allocated or `SelfUnalloc` entry if it is not,
    /// in list order.
    pub(super) fn second_pass(
        &mut self,
        node: NodeId,
        allocated: bool,
        mods: &[Modifier],
    ) -> Result<(), Unmodelled> {
        for entry in &mut self.entries {
            let runs = match entry.kind {
                JewelFuncKind::Threshold => true,
                JewelFuncKind::Itself => allocated,
                JewelFuncKind::ItselfUnallocated => !allocated,
                JewelFuncKind::Other => false,
            };
            if runs && entry.nodes.binary_search(&node).is_ok() {
                entry.visit(mods)?;
            }
        }
        Ok(())
    }

    /// Each entry's final call, in list order: the mods it adds after every node.
    pub(super) fn finish(&self) -> Vec<Modifier> {
        self.entries.iter().filter_map(Entry::finish).collect()
    }
}

/// An `… also grant` function's inner line, which the tree parses once.
pub(super) struct InnerLine<'e> {
    pub(super) socket: NodeId,
    source: &'e str,
    grant: &'e mut Grant,
}

impl InnerLine<'_> {
    pub(super) fn line(&self) -> &str {
        &self.grant.line
    }

    /// Sets the mods the line grants from PoB's answer `mods`, `extra`: none unless it parsed
    /// fully into a mod or more, each with the jewel's source and the capitalized line.
    pub(super) fn answer(self, mods: Option<Vec<Modifier>>, extra: bool) -> Result<(), Unmodelled> {
        let mut mods = mods
            .filter(|mods| !extra && !mods.is_empty())
            .unwrap_or_default();
        if mods.iter().any(reads_skill_name) {
            self.grant.mods = Vec::new();
            return Err(Unmodelled);
        }
        let parsed_line = capitalize_words(&self.grant.line);
        for modifier in &mut mods {
            modifier.parsed_line = Some(Box::new(parsed_line.as_str().into()));
            modifier.set_source(self.source);
        }
        self.grant.mods = mods;
        Ok(())
    }
}

fn reads_skill_name(modifier: &Modifier) -> bool {
    let skill_tag = modifier.slots().flatten().any(|tag| match &tag.kind {
        TagKind::SkillName(tag) => tag.matching == NameMatch::Transfigured,
        TagKind::Condition(tag) => vars(&tag.vars).any(|var| {
            let name = var.pob_name();
            name.starts_with("AffectedBy") || name.starts_with("SelfCast")
        }),
        _ => false,
    });
    skill_tag
        || matches!(&modifier.value, ModValue::Table(table)
            if table.nested_mod().is_some_and(reads_skill_name))
}

fn vars(vars: &VarSet) -> impl Iterator<Item = &VarId> {
    match vars {
        OneOrList::One(var) => std::slice::from_ref(var).iter(),
        OneOrList::List(vars) => vars.iter(),
    }
}

/// The nodes PoB's cache runs the functions of a Time-Lost jewel on, in its list order: a small,
/// an attribute and a notable node.
const CACHED: [(NodeKind, bool); 3] = [
    (NodeKind::Normal, false),
    (NodeKind::Normal, true),
    (NodeKind::Notable, false),
];

impl Entry<'_> {
    /// What the entry's `Other` function adds to `node`.
    fn other_mods(&self, node: &Visited) -> Vec<Modifier> {
        let Func::Other(func) = &self.func else {
            return Vec::new();
        };
        let small = node.kind == NodeKind::Normal && !node.is_attribute;
        let notable = node.kind == NodeKind::Notable;
        let number = func.number.as_ref();
        let effect = |name: &str| {
            let (text, value) = number?;
            let tag = Tag {
                kind: TagKind::GlobalEffect(Box::new(GlobalEffectTag {
                    effect_type: Some(EffectType::Global),
                    ..GlobalEffectTag::default()
                })),
                global_limit: None,
                unscalable: true,
            };
            let mut modifier = NewMod::new(name, ModKind::Inc, *value)
                .source(&self.source)
                .build();
            modifier.tags = Box::new([tag]);
            modifier.parsed_line = Some(Box::new(format!("{text}% increased Effect").into()));
            Some(modifier)
        };
        let flag = |name: &str| {
            Some(
                NewMod::new(name, ModKind::Flag, true)
                    .source(&self.source)
                    .build(),
            )
        };
        let added = match func.kind {
            OtherKind::SmallEffect if small => effect("JewelSmallPassiveSkillEffect"),
            OtherKind::NotableEffect if notable => effect("JewelNotablePassiveSkillEffect"),
            OtherKind::NonKeystoneEffect
                if !matches!(node.kind, NodeKind::Keystone | NodeKind::ClassStart) =>
            {
                number.map(|(_, value)| {
                    NewMod::new("PassiveSkillEffect", ModKind::Inc, *value)
                        .source(&self.source)
                        .build()
                })
            }
            OtherKind::AlsoGrant => {
                return (func.grant.as_deref())
                    .filter(|grant| grants(&grant.node_type, node))
                    .map_or_else(Vec::new, |grant| grant.mods.clone());
            }
            OtherKind::NotablesGrantNothing if notable => flag("PassiveSkillHasNoEffect"),
            OtherKind::SmallsGrantNothing if node.kind == NodeKind::Normal => {
                flag("AllocatedPassiveSkillHasNoEffect")
            }
            OtherKind::SmallEffect
            | OtherKind::NotableEffect
            | OtherKind::NonKeystoneEffect
            | OtherKind::NotablesGrantNothing
            | OtherKind::SmallsGrantNothing => None,
        };
        added.into_iter().collect()
    }

    fn visit(&mut self, mods: &[Modifier]) -> Result<(), Unmodelled> {
        let names: &[ModName] = match &self.func {
            Func::Tally | Func::Other(_) => return Ok(()),
            Func::PerStat(func) => std::slice::from_ref(&func.stat),
            Func::Threshold(func) => &func.attributes,
        };
        let Gathered::Sum(sum) = &mut self.gathered else {
            return Ok(());
        };
        for name in names {
            *sum = Some(sum.unwrap_or(0.0) + base_sum(mods, name)?);
        }
        Ok(())
    }

    fn finish(&self) -> Option<Modifier> {
        let Gathered::Sum(sum) = self.gathered else {
            return None;
        };
        match &self.func {
            Func::Tally | Func::Other(_) => None,
            Func::PerStat(func) => {
                if sum == Some(0.0) {
                    return None;
                }
                let value = (sum.unwrap_or(0.0) * func.factor).floor();
                let name = func.dst.to_pob();
                let modifier = NewMod::new(&name, func.kind, value)
                    .source(&self.source)
                    .flags(func.flags);
                Some(modifier.build())
            }
            Func::Threshold(func) => (sum.unwrap_or(0.0) >= THRESHOLD_TOTAL).then(|| {
                let mut modifier = func.base.clone();
                modifier.set_source(&self.source);
                modifier
            }),
        }
    }
}

/// The radius `initEnv` gives a jewel labelled `label` in `socket`: none in a sinister socket,
/// for a `Variable` radius, which the jewel's data sets, or for a label no radius has.
pub(super) fn radius_index(data: &GameData, socket: &Node, label: &str) -> Option<RadiusIndex> {
    if socket.socket == Some(JewelSocket::Sinister) || label.starts_with("Variable") {
        return None;
    }
    data.jewel_radii().by_label(label)
}

/// Whether `buildModListForNode` empties a node's mods: a `PassiveSkillHasNoEffect` flag, or an
/// `AllocatedPassiveSkillHasNoEffect` flag on an allocated node.
pub(super) fn no_effect(mods: &[Modifier], allocated: bool) -> Result<bool, Unmodelled> {
    let allocated_flag = allocated && flag(mods, "AllocatedPassiveSkillHasNoEffect")?;
    Ok(flag(mods, "PassiveSkillHasNoEffect")? || allocated_flag)
}

/// `calcLib.mod(modList, nil, "PassiveSkillEffect")` over a node's mods, from its untagged `INC`
/// mods; any `MORE` mod is unmodelled.
pub(super) fn effect_scale(mods: &[Modifier]) -> Result<f64, Unmodelled> {
    let name = ModName::from_pob("PassiveSkillEffect");
    if (mods.iter()).any(|m| m.name == name && m.kind == ModKind::More && plain_flags(m)) {
        return Err(Unmodelled);
    }
    Ok(1.0 + sum(mods, &name, ModKind::Inc)? / 100.0)
}

/// The increased effect a node's mods give it from radius jewels, after its weapon set is set.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct JewelEffects {
    pub(super) small: f64,
    pub(super) notable: f64,
}

/// The `JewelSmallPassiveSkillEffect` and `JewelNotablePassiveSkillEffect` values of a node's
/// mods: of each, the mod with no weapon set condition or one naming `weapon_set`.
pub(super) fn jewel_effects(mods: &[Modifier], weapon_set: f64) -> JewelEffects {
    let mut effects = JewelEffects::default();
    let small = ModName::from_pob("JewelSmallPassiveSkillEffect");
    let notable = ModName::from_pob("JewelNotablePassiveSkillEffect");
    for modifier in mods {
        let found = if modifier.name == small {
            &mut effects.small
        } else if modifier.name == notable {
            &mut effects.notable
        } else {
            continue;
        };
        let ModValue::Number(value) = modifier.value else {
            continue;
        };
        let sets: Vec<Option<f64>> = (modifier.tags.iter())
            .filter_map(|tag| match &tag.kind {
                TagKind::Condition(condition) => match &condition.vars {
                    OneOrList::One(var) => var.pob_name().strip_prefix("WeaponSet"),
                    OneOrList::List(_) => None,
                },
                _ => None,
            })
            .map(|set| {
                let digit = set.chars().find(char::is_ascii_digit)?;
                digit.to_digit(10).map(f64::from)
            })
            .collect();
        if sets.is_empty() || sets.contains(&Some(weapon_set)) {
            take_jewel_effect(found, value);
        }
    }
    effects
}

/// How a node takes one more jewel effect mod: at the pin the last one wins.
fn take_jewel_effect(found: &mut f64, value: f64) {
    *found = value;
}

/// Whether a small node's increased effect from jewels scales it: at the pin, only a positive
/// one.
pub(super) fn scales_small(increase: f64) -> bool {
    increase > 0.0
}

/// `out:Flag(nil, name)` over a node's mods: an untagged `FLAG` mod of `name` with a true value.
fn flag(mods: &[Modifier], name: &str) -> Result<bool, Unmodelled> {
    let name = ModName::from_pob(name);
    for modifier in mods
        .iter()
        .filter(|m| m.name == name && m.kind == ModKind::Flag)
    {
        if !plain_flags(modifier) {
            continue;
        }
        if !modifier.tags.is_empty() {
            return Err(Unmodelled);
        }
        if !matches!(modifier.value, ModValue::Bool(false)) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// `out:Sum("INC", nil, name)` over a node's mods, from untagged numbers only.
pub(super) fn increase_of(mods: &[Modifier], name: &ModName) -> Result<f64, Unmodelled> {
    sum(mods, name, ModKind::Inc)
}

/// Whether a query with no flags and no keyword flags matches `modifier`'s.
fn plain_flags(modifier: &Modifier) -> bool {
    modifier.flags.is_empty()
        && (modifier.keyword_flags)
            .difference(KeywordFlags::MATCH_ALL)
            .is_empty()
}

/// `out:Sum("BASE", nil, name)` over a node's mods: the untagged number `BASE` mods of `name`
/// with no flags and no keyword flags but `MatchAll`.
fn base_sum(mods: &[Modifier], name: &ModName) -> Result<f64, Unmodelled> {
    sum(mods, name, ModKind::Base)
}

/// `out:Sum(kind, nil, name)` over a node's mods, from untagged numbers only.
fn sum(mods: &[Modifier], name: &ModName, kind: ModKind) -> Result<f64, Unmodelled> {
    let matching = (mods.iter()).filter(|modifier| {
        modifier.name == *name && modifier.kind == kind && plain_flags(modifier)
    });
    let mut sum = 0.0;
    for modifier in matching {
        match modifier.value {
            ModValue::Number(value) if modifier.tags.is_empty() => sum += value,
            _ => return Err(Unmodelled),
        }
    }
    Ok(sum)
}

/// The function `jewel` names, read from its records in the functions file; `None` for one whose
/// records are missing or are not those of a family the engine implements.
fn bind(data: &GameData, jewel: &JewelFunc) -> Option<Func> {
    let entry = jewel.entry.replace('~', "~0").replace('/', "~1");
    let record = data.jewel_function(&format!("parser:jewelFuncList/{entry}/func"))?;
    let identity = (&*record.site, &*record.source_digest);
    if identity == IN_RADIUS {
        return bind_other(data, record, &jewel.stage).map(Func::Other);
    }
    let JewelFuncStage::Entry = jewel.stage else {
        return None;
    };
    let upvalue = |name: &str| upvalue(record, name);
    if identity == PER_STAT {
        return Some(Func::PerStat(PerStat {
            dst: ModName::from_pob(text(upvalue("dst")?)?),
            kind: ModKind::from_pob(text(upvalue("modType")?)?)?,
            flags: ModFlags::from_bits_retain(bits(upvalue("flags")?)?),
            stat: ModName::from_pob(text(upvalue("stat")?)?),
            factor: number(upvalue("factor")?)?,
        }));
    }
    if identity == THRESHOLD {
        let attributes = match upvalue("attrib")? {
            CanonValue::Str(name) => vec![ModName::from_pob(name)],
            CanonValue::Array(names) => (names.iter())
                .map(|name| text(name).map(ModName::from_pob))
                .collect::<Option<_>>()?,
            _ => return None,
        };
        let base = Modifier::try_from(upvalue("baseMod")?).ok()?;
        let ModValue::Number(_) = base.value else {
            return None;
        };
        return Some(Func::Threshold(Threshold {
            attributes: attributes.into(),
            base,
        }));
    }
    None
}

/// The `Other` function the wrapper `record` calls, with the number PoB captured for the entries
/// that take one.
fn bind_other(data: &GameData, record: &HandlerRef, stage: &JewelFuncStage) -> Option<Other> {
    let CanonValue::Function { key, .. } = upvalue(record, "v")? else {
        return None;
    };
    let entry = data.jewel_function(key)?;
    let identity = (&*entry.site, &*entry.source_digest);
    let kind = OTHER_FUNCS
        .iter()
        .find(|(func, _)| *func == identity)
        .map(|&(_, kind)| kind)?;
    if kind == OtherKind::AlsoGrant {
        let JewelFuncStage::Called { captures } = stage else {
            return None;
        };
        let helpers = ALSO_GRANT_HELPERS.iter().all(|(name, identity)| {
            let Some(CanonValue::Function { key, .. }) = upvalue(entry, name) else {
                return false;
            };
            (data.jewel_function(key))
                .is_some_and(|helper| (&*helper.site, &*helper.source_digest) == *identity)
        });
        let [Some(passive), Some(line), ..] = captures else {
            return None;
        };
        let grant = Grant {
            node_type: first_to_upper(passive),
            line: line.clone(),
            mods: Vec::new(),
        };
        return helpers.then(|| Other {
            kind,
            number: None,
            grant: Some(Box::new(grant)),
        });
    }
    let takes_number = matches!(
        kind,
        OtherKind::SmallEffect | OtherKind::NotableEffect | OtherKind::NonKeystoneEffect
    );
    let number = match stage {
        JewelFuncStage::Called { captures } if takes_number => {
            let text = captures.first()?.as_deref()?;
            Some((text.into(), tonumber(Scalar::String(text.as_bytes()))?))
        }
        JewelFuncStage::Entry if !takes_number => None,
        JewelFuncStage::Called { .. } | JewelFuncStage::Entry => return None,
    };
    Some(Other {
        kind,
        number,
        grant: None,
    })
}

/// Whether `… also grant` grants to `node`: one of the type it names, or a small node for
/// `Small`.
fn grants(node_type: &str, node: &Visited) -> bool {
    let small = node.kind == NodeKind::Normal && !node.is_attribute;
    node.kind.pob_name() == node_type || (small && node_type == "Small")
}

/// PoB's `firstToUpper`: the first character upper-cased when it is a lower-case letter.
fn first_to_upper(word: &str) -> String {
    let mut chars = word.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_ascii_uppercase().to_string() + chars.as_str()
    })
}

/// PoB's `capitalizeWordsInString`: each word of `line` but [`UNCAPITALIZED`] through
/// [`first_to_upper`], joined by single spaces.
fn capitalize_words(line: &str) -> String {
    let words: Vec<String> = (line.split_ascii_whitespace())
        .map(|word| {
            if UNCAPITALIZED.contains(&word) {
                word.to_owned()
            } else {
                first_to_upper(word)
            }
        })
        .collect();
    words.join(" ")
}

/// The value of `record`'s upvalue `name`, if it captured one.
fn upvalue<'r>(record: &'r HandlerRef, name: &str) -> Option<&'r CanonValue> {
    let upvalue = record
        .upvalues
        .iter()
        .find(|upvalue| &*upvalue.name == name)?;
    match &upvalue.value {
        Captured::Value(value) => Some(value),
        Captured::Nil | Captured::Named => None,
    }
}

fn text(value: &CanonValue) -> Option<&str> {
    match value {
        CanonValue::Str(text) => Some(text),
        _ => None,
    }
}

fn number(value: &CanonValue) -> Option<f64> {
    match *value {
        CanonValue::Number(number) => Some(number),
        _ => None,
    }
}

/// A flags value: a non-negative integer below 2^53.
fn bits(value: &CanonValue) -> Option<u64> {
    let number = number(value)?;
    if !(0.0..9_007_199_254_740_992.0).contains(&number) || number.fract() != 0.0 {
        return None;
    }
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a non-negative integer below 2^53, checked above, converts exactly"
    )]
    Some(number as u64)
}

#[cfg(test)]
mod tests {
    use tc_core::canon;

    use super::*;
    use crate::test_data::DATA;

    /// The socket 15484 near the Warrior start, whose small radius holds 16090 and 50302.
    const SOCKET: u32 = 15484;
    const SMALL: RadiusIndex = RadiusIndex::new(1);

    fn func(kind: JewelFuncKind, entry: &str, stage: JewelFuncStage) -> JewelFunc {
        JewelFunc {
            kind,
            stage,
            entry: entry.into(),
            site: "Modules/ModParser.lua:7295".into(),
        }
    }

    fn list(funcs: &[JewelFunc]) -> (RadiusJewels<'static>, Vec<&'static str>) {
        let jewel = RadiusJewel {
            socket: DATA.node(NodeId::new(SOCKET)).unwrap(),
            radius: SMALL,
            funcs: funcs.iter().collect(),
            time_lost: false,
        };
        RadiusJewels::new(&DATA, &[jewel])
    }

    fn per_stat(entry: &str, kind: JewelFuncKind) -> JewelFunc {
        func(kind, entry, JewelFuncStage::Entry)
    }

    fn modifier(json: &str) -> Modifier {
        Modifier::try_from(&canon::decode(json.as_bytes()).unwrap()).unwrap()
    }

    fn base(name: &str, value: f64) -> Modifier {
        NewMod::new(name, ModKind::Base, value)
            .source("Tree:1")
            .build()
    }

    fn encoded(mods: &[Modifier]) -> Vec<String> {
        mods.iter()
            .map(|m| canon::encode(&CanonValue::from(m)))
            .collect()
    }

    const EVASION: &str = "1% increased evasion rating per 3 dexterity allocated in radius";
    const SMALL_EFFECT: &str = "(%d+)%% increased effect of small passive skills in radius$";
    const NOTABLE_EFFECT: &str = "(%d+)%% increased effect of notable passive skills in radius$";
    const NON_KEYSTONE: &str = "(%d+)%% increased effect of non%-keystone passive skills in radius";
    const NOTABLES_NOTHING: &str = "notable passive skills in radius grant nothing";
    const SMALLS_NOTHING: &str = "allocated small passive skills in radius grant nothing";

    fn other(entry: &str, number: Option<&str>) -> JewelFunc {
        let stage = match number {
            Some(number) => JewelFuncStage::Called {
                captures: [Some(number.into()), None, None, None, None],
            },
            None => JewelFuncStage::Entry,
        };
        func(JewelFuncKind::Other, entry, stage)
    }

    fn jewel(socket: u32, funcs: &[JewelFunc], time_lost: bool) -> RadiusJewel<'static, '_> {
        RadiusJewel {
            socket: DATA.node(NodeId::new(socket)).unwrap(),
            radius: SMALL,
            funcs: funcs.iter().collect(),
            time_lost,
        }
    }

    fn visited(id: u32, kind: NodeKind, is_attribute: bool) -> Visited {
        Visited {
            id: NodeId::new(id),
            kind,
            is_attribute,
        }
    }

    fn first_pass(radius: &RadiusJewels<'_>, node: &Visited) -> Vec<String> {
        let mut mods = vec![base("Str", 5.0)];
        radius.first_pass(node, &mut mods);
        encoded(&mods[1..])
    }

    const SMALL_20: &str = r##"{"#1":{"effectType":"Global","type":"GlobalEffect","unscalable":true},"flags":0,"keywordFlags":0,"name":"JewelSmallPassiveSkillEffect","parsedLine":"20% increased Effect","source":"Tree:15484","type":"INC","value":20}"##;
    const NOTABLE_15: &str = r##"{"#1":{"effectType":"Global","type":"GlobalEffect","unscalable":true},"flags":0,"keywordFlags":0,"name":"JewelNotablePassiveSkillEffect","parsedLine":"15% increased Effect","source":"Tree:15484","type":"INC","value":15}"##;
    const EFFECT_10: &str = r#"{"flags":0,"keywordFlags":0,"name":"PassiveSkillEffect","source":"Tree:15484","type":"INC","value":10}"#;
    const NO_EFFECT: &str = r#"{"flags":0,"keywordFlags":0,"name":"PassiveSkillHasNoEffect","source":"Tree:15484","type":"FLAG","value":true}"#;
    const ALLOC_NO_EFFECT: &str = r#"{"flags":0,"keywordFlags":0,"name":"AllocatedPassiveSkillHasNoEffect","source":"Tree:15484","type":"FLAG","value":true}"#;

    fn others() -> [JewelFunc; 5] {
        [
            other(SMALL_EFFECT, Some("20")),
            other(NOTABLE_EFFECT, Some("15")),
            other(NON_KEYSTONE, Some("10")),
            other(NOTABLES_NOTHING, None),
            other(SMALLS_NOTHING, None),
        ]
    }

    #[test]
    fn other_functions_add_their_mods_to_the_node_kinds_they_name_in_list_order() {
        let funcs = others();
        let (radius, unbound) = list(&funcs);
        assert!(unbound.is_empty());
        let cases = [
            (
                visited(16090, NodeKind::Normal, false),
                vec![SMALL_20, EFFECT_10, ALLOC_NO_EFFECT],
            ),
            (
                visited(16090, NodeKind::Normal, true),
                vec![EFFECT_10, ALLOC_NO_EFFECT],
            ),
            (
                visited(50302, NodeKind::Notable, false),
                vec![NOTABLE_15, EFFECT_10, NO_EFFECT],
            ),
            (visited(50302, NodeKind::Keystone, false), vec![]),
            (visited(50302, NodeKind::ClassStart, false), vec![]),
            (
                visited(50302, NodeKind::JewelSocket, false),
                vec![EFFECT_10],
            ),
            (visited(47175, NodeKind::Normal, false), vec![]),
        ];
        for (node, want) in cases {
            assert_eq!(first_pass(&radius, &node), want, "{node:?}");
        }
        assert!(radius.finish().is_empty());
        assert!(radius.extra_nodes(|_| false).contains(&NodeId::new(16090)));
    }

    #[test]
    fn a_time_lost_jewel_adds_its_cached_mods_to_small_and_notable_nodes_and_ends_the_pass() {
        let small = [other(SMALL_EFFECT, Some("20"))];
        let effect = [other(NON_KEYSTONE, Some("10"))];
        let time_lost = jewel(52, &small, true);
        let plain = jewel(61942, &effect, false);
        let small_20 = SMALL_20.replace("Tree:15484", "Tree:52");
        let effect_10 = EFFECT_10.replace("Tree:15484", "Tree:61942");
        let (first, _) = RadiusJewels::new(&DATA, &[time_lost, plain]);
        let (second, _) = RadiusJewels::new(
            &DATA,
            &[jewel(61942, &effect, false), jewel(52, &small, true)],
        );
        let cases = [
            (&first, NodeKind::Normal, false, vec![small_20.clone()]),
            (&first, NodeKind::Normal, true, vec![]),
            (&first, NodeKind::Notable, false, vec![]),
            (
                &first,
                NodeKind::JewelSocket,
                false,
                vec![effect_10.clone()],
            ),
            (&second, NodeKind::Normal, false, vec![effect_10, small_20]),
        ];
        for (radius, kind, is_attribute, want) in cases {
            let node = visited(1825, kind, is_attribute);
            assert_eq!(first_pass(radius, &node), want, "{node:?}");
        }
    }

    #[test]
    fn other_functions_of_a_number_need_their_capture_and_the_rest_none() {
        let called = |entry: &str, number: Option<&str>| {
            let captures = [number.map(Into::into), None, None, None, None];
            func(
                JewelFuncKind::Other,
                entry,
                JewelFuncStage::Called { captures },
            )
        };
        let funcs = [
            called(NON_KEYSTONE, None),
            called(NON_KEYSTONE, Some("ten")),
            called(NOTABLES_NOTHING, Some("1")),
            other(SMALL_EFFECT, None),
        ];
        let (_, unbound) = list(&funcs);
        assert_eq!(unbound, ["tree.radius_function"; 4]);
        let (radius, _) = list(&[other(NON_KEYSTONE, Some("0x10"))]);
        let node = visited(16090, NodeKind::Normal, false);
        assert_eq!(
            first_pass(&radius, &node),
            [EFFECT_10.replace(r#""value":10"#, r#""value":16"#)]
        );
    }

    const ALSO_GRANT: &str = "^(%w+) passive skills in radius also grant (.*)$";

    fn also_grant(passive: &str, line: &str) -> JewelFunc {
        let captures = [Some(passive.into()), Some(line.into()), None, None, None];
        func(
            JewelFuncKind::Other,
            ALSO_GRANT,
            JewelFuncStage::Called { captures },
        )
    }

    fn answered(radius: &mut RadiusJewels<'_>, mods: Option<&[Modifier]>, extra: bool) {
        assert_eq!(answer(radius, mods, extra), Ok(()));
    }

    fn answer(
        radius: &mut RadiusJewels<'_>,
        mods: Option<&[Modifier]>,
        extra: bool,
    ) -> Result<(), Unmodelled> {
        let mut answered = Ok(());
        for inner in radius.inner_lines() {
            assert_eq!(inner.socket, NodeId::new(SOCKET));
            answered = answered.and(inner.answer(mods.map(<[_]>::to_vec), extra));
        }
        radius.refresh_caches();
        answered
    }

    const STR_5: &str = r#"{"flags":0,"keywordFlags":0,"name":"Str","parsedLine":"+5 to Strength","source":"Tree:15484","type":"BASE","value":5}"#;

    #[test]
    fn also_grant_gives_its_inner_line_to_the_node_type_it_names() {
        let strength = NewMod::new("Str", ModKind::Base, 5.0).build();
        let funcs = [
            also_grant("small", "+5 to strength"),
            also_grant("notable", "+5 to strength"),
        ];
        let (mut radius, unbound) = list(&funcs);
        assert!(unbound.is_empty());
        let lines: Vec<String> = radius
            .inner_lines()
            .map(|inner| inner.line().to_owned())
            .collect();
        assert_eq!(lines, ["+5 to strength"; 2]);
        answered(&mut radius, Some(&[strength]), false);
        let cases = [
            (NodeKind::Normal, false, vec![STR_5]),
            (NodeKind::Normal, true, vec![]),
            (NodeKind::Notable, false, vec![STR_5]),
            (NodeKind::Keystone, false, vec![]),
        ];
        for (kind, is_attribute, want) in cases {
            let node = visited(16090, kind, is_attribute);
            assert_eq!(first_pass(&radius, &node), want, "{node:?}");
        }
        let (mut radius, _) = list(&[also_grant("keystone", "+5 to strength")]);
        answered(&mut radius, Some(&[base("Str", 5.0)]), false);
        let keystone = first_pass(&radius, &visited(16090, NodeKind::Keystone, false));
        assert_eq!(keystone, [STR_5]);
    }

    #[test]
    fn also_grant_grants_nothing_for_an_inner_line_that_does_not_parse_fully() {
        let strength = [base("Str", 5.0)];
        for (mods, extra) in [
            (Some(&strength[..]), true),
            (Some(&[][..]), false),
            (None, false),
        ] {
            let (mut radius, _) = list(&[also_grant("small", "+5 to strength")]);
            answered(&mut radius, mods, extra);
            assert!(first_pass(&radius, &visited(16090, NodeKind::Normal, false)).is_empty());
        }
        let entry = func(JewelFuncKind::Other, ALSO_GRANT, JewelFuncStage::Entry);
        let (_, unbound) = list(&[entry]);
        assert_eq!(unbound, ["tree.radius_function"]);
    }

    #[test]
    fn also_grant_grants_nothing_for_an_inner_line_that_reads_a_skill_name() {
        let parry = r#"{"type":"SkillName","skillName":"Parry","includeTransfigured":true}"#;
        let affected = r#"{"type":"Condition","var":"AffectedByArc"}"#;
        let self_cast = r#"{"type":"Condition","varList":["X","SelfCastArc"]}"#;
        let tagged = |tag: &str| {
            modifier(&format!(
                r##"{{"#1":{tag},"flags":0,"keywordFlags":0,"name":"Damage","type":"INC","value":2}}"##
            ))
        };
        let nested = modifier(&format!(
            r#"{{"flags":0,"keywordFlags":0,"name":"MinionModifier","type":"LIST","value":{{"mod":{}}}}}"#,
            encoded(&[tagged(parry)])[0]
        ));
        let node = visited(16090, NodeKind::Normal, false);
        for mods in [
            vec![tagged(parry)],
            vec![base("Str", 5.0), tagged(affected)],
            vec![tagged(self_cast)],
            vec![nested],
        ] {
            let (mut radius, _) = list(&[also_grant("small", "2% increased parry damage")]);
            assert_eq!(
                answer(&mut radius, Some(&mods), false),
                Err(Unmodelled),
                "{mods:?}"
            );
            assert!(first_pass(&radius, &node).is_empty());
        }
        let condition = r#"{"type":"Condition","var":"WeaponSet1"}"#;
        let exact = r#"{"type":"SkillName","skillName":"Parry"}"#;
        for tag in [condition, exact] {
            let (mut radius, _) = list(&[also_grant("small", "2% increased parry damage")]);
            answered(&mut radius, Some(&[tagged(tag)]), false);
            assert_eq!(first_pass(&radius, &node).len(), 1);
        }
    }

    #[test]
    fn a_time_lost_cache_holds_the_answered_inner_lines() {
        let funcs = [also_grant("small", "+5 to strength")];
        let (mut radius, _) = RadiusJewels::new(&DATA, &[jewel(SOCKET, &funcs, true)]);
        answered(&mut radius, Some(&[base("Str", 5.0)]), false);
        let node = visited(16090, NodeKind::Normal, false);
        assert_eq!(first_pass(&radius, &node), [STR_5]);
    }

    #[test]
    fn a_sinister_socket_or_a_variable_or_unknown_radius_gives_no_radius() {
        let socket = |id| DATA.node(NodeId::new(id)).unwrap();
        assert_eq!(radius_index(&DATA, socket(SOCKET), "Small"), Some(SMALL));
        assert_eq!(radius_index(&DATA, socket(3367), "Small"), None);
        assert_eq!(radius_index(&DATA, socket(SOCKET), "Variable"), None);
        assert_eq!(radius_index(&DATA, socket(SOCKET), "Huge"), None);
    }

    #[test]
    fn capitalize_words_capitalizes_each_word_but_the_listed_ones() {
        let cases = [
            (
                "  2% increased  attack damage with bows ",
                "2% increased Attack Damage with Bows",
            ),
            (
                "1% of damage is taken from mana before life",
                "1% of Damage Is Taken from Mana Before Life",
            ),
            ("", ""),
        ];
        for (line, want) in cases {
            assert_eq!(capitalize_words(line), want, "{line}");
        }
    }

    #[test]
    fn no_effect_flags_empty_a_node_and_allocated_only_when_it_is() {
        let flag = |name: &str, value: bool| NewMod::new(name, ModKind::Flag, value).build();
        let none = flag("PassiveSkillHasNoEffect", true);
        let alloc = flag("AllocatedPassiveSkillHasNoEffect", true);
        assert_eq!(no_effect(std::slice::from_ref(&none), false), Ok(true));
        assert_eq!(no_effect(std::slice::from_ref(&alloc), true), Ok(true));
        assert_eq!(no_effect(&[alloc], false), Ok(false));
        assert_eq!(
            no_effect(&[flag("PassiveSkillHasNoEffect", false)], true),
            Ok(false)
        );
        let attack = NewMod::new("PassiveSkillHasNoEffect", ModKind::Flag, true)
            .flags(ModFlags::ATTACK)
            .build();
        assert_eq!(no_effect(&[attack], true), Ok(false));
        let tagged = modifier(
            r##"{"#1":{"type":"Condition","var":"X"},"flags":0,"keywordFlags":0,"name":"PassiveSkillHasNoEffect","type":"FLAG","value":true}"##,
        );
        assert_eq!(no_effect(&[tagged], true), Err(Unmodelled));
    }

    #[test]
    fn effect_scale_adds_the_increases_and_leaves_more_unmodelled() {
        let effect = |kind, value| NewMod::new("PassiveSkillEffect", kind, value).build();
        let mods = [
            effect(ModKind::Inc, 10.0),
            effect(ModKind::Inc, 15.0),
            base("Str", 1.0),
        ];
        assert_eq!(effect_scale(&mods), Ok(1.25));
        assert_eq!(effect_scale(&[]), Ok(1.0));
        assert_eq!(
            effect_scale(&[effect(ModKind::More, 10.0)]),
            Err(Unmodelled)
        );
    }

    #[test]
    fn jewel_effects_take_the_last_mod_of_no_weapon_set_or_the_active_one() {
        let effect = |name: &str, value: f64, set: Option<&str>| {
            let tag = set.map_or(String::new(), |set| {
                format!(r##""#1":{{"type":"Condition","var":"WeaponSet{set}"}},"##)
            });
            modifier(&format!(
                r#"{{{tag}"flags":0,"keywordFlags":0,"name":"{name}","type":"INC","value":{value}}}"#
            ))
        };
        let small = "JewelSmallPassiveSkillEffect";
        let notable = "JewelNotablePassiveSkillEffect";
        let mods = [
            effect(small, 20.0, None),
            effect(small, 30.0, Some("2")),
            effect(notable, 15.0, Some("1")),
            effect(notable, 25.0, Some("2")),
        ];
        let want = |small, notable| JewelEffects { small, notable };
        assert_eq!(jewel_effects(&mods, 1.0), want(20.0, 15.0));
        assert_eq!(jewel_effects(&mods, 2.0), want(30.0, 25.0));
        assert_eq!(jewel_effects(&mods[..1], 2.0), want(20.0, 0.0));
        assert_eq!(jewel_effects(&[base(small, 5.0)], 1.0), want(5.0, 0.0));
        assert!(scales_small(1.0) && !scales_small(0.0) && !scales_small(-10.0));
    }

    #[test]
    fn per_stat_sums_allocated_nodes_in_radius_and_floors_the_bonus() {
        let (mut radius, unbound) = list(&[per_stat(EVASION, JewelFuncKind::Itself)]);
        assert!(unbound.is_empty());
        let dex = [base("Dex", 5.0), base("Str", 9.0), base("Dex", 3.0)];
        radius.second_pass(NodeId::new(16090), true, &dex).unwrap();
        radius
            .second_pass(NodeId::new(50302), true, &dex[..1])
            .unwrap();
        radius.second_pass(NodeId::new(50302), false, &dex).unwrap();
        radius.second_pass(NodeId::new(47175), true, &dex).unwrap();
        assert_eq!(
            encoded(&radius.finish()),
            [
                r#"{"flags":0,"keywordFlags":0,"name":"Evasion","source":"Tree:15484","type":"INC","value":4}"#
            ]
        );
    }

    #[test]
    fn per_stat_adds_zero_without_a_visit_and_nothing_after_a_zero_sum() {
        let (radius, _) = list(&[per_stat(EVASION, JewelFuncKind::Itself)]);
        assert_eq!(
            encoded(&radius.finish()),
            [
                r#"{"flags":0,"keywordFlags":0,"name":"Evasion","source":"Tree:15484","type":"INC","value":0}"#
            ]
        );
        let (mut radius, _) = list(&[per_stat(EVASION, JewelFuncKind::Itself)]);
        radius.second_pass(NodeId::new(16090), true, &[]).unwrap();
        assert!(radius.finish().is_empty());
    }

    #[test]
    fn self_unallocated_reads_only_unallocated_nodes_and_keeps_the_flags() {
        let entry =
            "+5% to critical strike multiplier per 10 strength on unallocated passives in radius";
        let (mut radius, unbound) = list(&[per_stat(entry, JewelFuncKind::ItselfUnallocated)]);
        assert!(unbound.is_empty());
        let allocated = |id: NodeId| id == NodeId::new(16090);
        assert!(!radius.extra_nodes(allocated).contains(&NodeId::new(16090)));
        assert!(radius.extra_nodes(allocated).contains(&NodeId::new(50302)));
        radius
            .second_pass(NodeId::new(16090), true, &[base("Str", 40.0)])
            .unwrap();
        radius
            .second_pass(NodeId::new(50302), false, &[base("Str", 25.0)])
            .unwrap();
        assert_eq!(
            encoded(&radius.finish()),
            [
                r#"{"flags":0,"keywordFlags":0,"name":"CritMultiplier","source":"Tree:15484","type":"BASE","value":12}"#
            ]
        );
        let claw = "1% increased claw physical damage per 3 dexterity allocated in radius";
        let (mut radius, _) = list(&[per_stat(claw, JewelFuncKind::Itself)]);
        radius
            .second_pass(NodeId::new(16090), true, &[base("Dex", 3.0)])
            .unwrap();
        assert_ne!(radius.finish()[0].flags, ModFlags::empty());
    }

    #[test]
    fn threshold_adds_its_mod_from_40_attributes_on_any_node_in_radius() {
        let entry =
            "with 40 total dexterity and strength in radius, spectral shield throw chains +4 times";
        for (str_, dex, added) in [(20.0, 20.0, true), (20.0, 19.0, false)] {
            let func = func(JewelFuncKind::Threshold, entry, JewelFuncStage::Entry);
            let (mut radius, unbound) = list(&[func]);
            assert!(unbound.is_empty());
            radius
                .second_pass(NodeId::new(16090), true, &[base("Str", str_)])
                .unwrap();
            radius
                .second_pass(NodeId::new(50302), false, &[base("Dex", dex)])
                .unwrap();
            let mods = radius.finish();
            assert_eq!(mods.len(), usize::from(added), "{str_} {dex}");
            if let [chain] = &mods[..] {
                assert_eq!(chain.name, ModName::from_pob("ChainCountMax"));
                assert_eq!(chain.source.as_ref().unwrap().as_str(), "Tree:15484");
                assert_eq!(chain.value, ModValue::Number(4.0));
                assert_eq!(chain.tags.len(), 1);
            }
        }
    }

    #[test]
    fn a_jewel_without_functions_tallies_and_adds_nothing() {
        let (mut radius, unbound) = list(&[]);
        assert!(unbound.is_empty());
        assert!(radius.extra_nodes(|_| false).is_empty());
        radius
            .second_pass(NodeId::new(16090), true, &[base("Str", 50.0)])
            .unwrap();
        assert!(radius.finish().is_empty());
    }

    #[test]
    fn unbound_functions_are_reported_and_left_out() {
        let called = JewelFuncStage::Called {
            captures: [None, None, None, None, None],
        };
        let funcs = [
            func(JewelFuncKind::Other, SMALL_EFFECT, called),
            per_stat("no such entry", JewelFuncKind::Itself),
            per_stat(
                "strength from passives in radius is transformed to dexterity",
                JewelFuncKind::Other,
            ),
            per_stat(
                "with at least 40 strength in radius, cleave grants fortify on hit",
                JewelFuncKind::Threshold,
            ),
        ];
        let (radius, unbound) = list(&funcs);
        assert_eq!(unbound, ["tree.radius_function"; 4]);
        assert!(radius.finish().is_empty());
    }

    #[test]
    fn a_tagged_or_flagged_attribute_mod_is_unmodelled_or_skipped() {
        let (mut radius, _) = list(&[per_stat(EVASION, JewelFuncKind::Itself)]);
        let tagged = modifier(
            r##"{"#1":{"type":"Condition","var":"X"},"flags":0,"keywordFlags":0,"name":"Dex","type":"BASE","value":3}"##,
        );
        assert_eq!(
            radius.second_pass(NodeId::new(16090), true, &[tagged]),
            Err(Unmodelled)
        );
        let flagged = NewMod::new("Dex", ModKind::Base, 30.0)
            .flags(ModFlags::ATTACK)
            .build();
        let inc = NewMod::new("Dex", ModKind::Inc, 30.0).build();
        let (mut radius, _) = list(&[per_stat(EVASION, JewelFuncKind::Itself)]);
        radius
            .second_pass(NodeId::new(16090), true, &[flagged, inc])
            .unwrap();
        assert!(radius.finish().is_empty());
    }
}
