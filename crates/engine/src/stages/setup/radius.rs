// Behaviour reference: src/Modules/CalcSetup.lua defaultRadiusJewelFunc (lines 751-758),
// calcs.buildModListForNode § second pass (lines 274-290), calcs.buildModListForNodeList
// (lines 412-459), calcs.initEnv § radiusJewelList (lines 1335-1366); src/Modules/ModParser.lua
// getPerStat (lines 7294-7301), getThreshold (lines 7356-7379), the jewelFuncList entries
// (lines 7448-7471) @ 868135ae

use std::collections::BTreeSet;

use tc_core::canon::CanonValue;
use tc_core::model::{
    JewelFunc, JewelFuncKind, JewelFuncStage, KeywordFlags, ModFlags, ModKind, ModName, ModValue,
    Modifier,
};
use tc_data::{Captured, GameData, HandlerRef, Node, NodeId, RadiusIndex};

use super::new_mod::NewMod;

/// The closure `getPerStat` returns: its site and source digest.
const PER_STAT: (&str, &str) = ("Modules/ModParser.lua:7295", "84fb4727ef759ef0");

/// The closure `getThreshold` returns.
const THRESHOLD: (&str, &str) = ("Modules/ModParser.lua:7358", "9507f8a634a06c0f");

/// The attribute total a threshold jewel's bonus needs.
const THRESHOLD_TOTAL: f64 = 40.0;

/// A socketed jewel's radius, PoB's `jewelRadiusIndex` after its upgrades, and its functions.
#[derive(Debug)]
pub(super) struct RadiusJewel<'d, 'j> {
    pub(super) socket: &'d Node,
    pub(super) radius: RadiusIndex,
    pub(super) funcs: Vec<&'j JewelFunc>,
}

/// What a radius jewel does with the nodes in its radius, bound from its `JewelFunc` value.
#[derive(Clone, Debug, PartialEq)]
enum Func {
    /// `defaultRadiusJewelFunc`, of a jewel with a radius and no function: a tally of the
    /// attributes in radius that no output reads.
    Tally,
    PerStat(PerStat),
    Threshold(Threshold),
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
                    Func::Tally => Gathered::Nothing,
                    Func::PerStat(_) | Func::Threshold(_) => Gathered::Sum(None),
                };
                entries.push(Entry {
                    nodes,
                    kind,
                    func,
                    source: source.clone(),
                    gathered,
                });
            }
        }
        (Self { entries }, unbound)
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

impl Entry<'_> {
    fn visit(&mut self, mods: &[Modifier]) -> Result<(), Unmodelled> {
        let names: &[ModName] = match &self.func {
            Func::Tally => return Ok(()),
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
            Func::Tally => None,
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

/// `out:Sum("BASE", nil, name)` over a node's mods: the untagged number `BASE` mods of `name`
/// with no flags and no keyword flags but `MatchAll`.
fn base_sum(mods: &[Modifier], name: &ModName) -> Result<f64, Unmodelled> {
    let matching = mods.iter().filter(|modifier| {
        modifier.name == *name
            && modifier.kind == ModKind::Base
            && modifier.flags.is_empty()
            && modifier
                .keyword_flags
                .difference(KeywordFlags::MATCH_ALL)
                .is_empty()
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
    let JewelFuncStage::Entry = jewel.stage else {
        return None;
    };
    let entry = jewel.entry.replace('~', "~0").replace('/', "~1");
    let record = data.jewel_function(&format!("parser:jewelFuncList/{entry}/func"))?;
    let identity = (&*record.site, &*record.source_digest);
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
            captures: [Some("20".into()), None, None, None, None],
        };
        let funcs = [
            func(
                JewelFuncKind::Other,
                "(%d+)%% increased effect of small passive skills in radius$",
                called,
            ),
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
