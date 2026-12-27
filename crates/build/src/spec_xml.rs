//! Writes an edited passive spec back into the build XML it was read from, as PoB2's `Save`
//! writes a spec, and leaves every byte outside the active `Spec` element and the `Build`
//! element's `ascendClassName` as it was.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::ops::Range;

use tc_core::RequestBudget;
use tc_core::budget::{BudgetExceeded, reserve_btree_entry, reserve_vec};

use crate::model::{lua_number, position};
use crate::ops::Tree;
use crate::xml::{ElementSpan, RawAttributes, element_spans, raw_attribute};
use crate::{
    Attribute, Build, BuildError, EffectId, Limits, NodeId, OpFault, PassiveSpec, VariantOverride,
};

/// One replacement of a byte range of the input.
struct Splice {
    range: Range<usize>,
    bytes: Vec<u8>,
}

/// The most bytes a node id takes in a list: ten digits and a comma.
const ID_BYTES: usize = 11;

/// `xml` with its active spec rewritten to `spec`: the spec's `nodes`, `ascendClassId` and
/// `ascendancyInternalId`, its `WeaponSet` and `Overrides` children as PoB2's `Save` writes them,
/// and the `Build` element's `ascendClassName`. Reads the result back and fails unless it holds
/// `spec`. Charges `budget` for every markup item it scans, every buffer before it grows, and
/// the read.
///
/// # Errors
///
/// [`BuildError::InvalidOp`] with [`OpFault::Unmodelled`] when the spec cannot be found or the
/// result does not read back as `spec`, [`OpFault::UnknownAscendancy`] when the class has no
/// such ascendancy; any error reading the result; [`BuildError::BudgetExceeded`].
// Behaviour reference: src/Classes/PassiveSpec.lua Save (lines 283-409) and
// src/Modules/Build.lua Save § ascendClassName @ 868135ae
pub fn write_passive_spec(
    xml: &[u8],
    spec: &PassiveSpec,
    tree: &Tree,
    budget: &mut RequestBudget,
) -> Result<Vec<u8>, BuildError> {
    let spans = element_spans(xml, budget)?.ok_or(OpFault::Unmodelled)?;
    let (build, active) = sections(xml, &spans).ok_or(OpFault::Unmodelled)?;
    let (index, name) = match &spec.ascendancy {
        Some(id) => {
            let ascendancy = tree.ascendancy(spec.class, id)?;
            (ascendancy.index, &*ascendancy.name)
        }
        None => (0, "None"),
    };
    let mut splices = Vec::new();
    let internal_id = spec.ascendancy.as_ref().map_or("", |id| id.0.as_str());
    let nodes = allocated(spec, budget)?;
    let nodes = list(nodes.iter().copied(), nodes.len(), budget)?;
    let index = index.to_string();
    let values = [
        ("ascendClassId", index.as_str()),
        ("ascendancyInternalId", internal_id),
        ("nodes", nodes.as_str()),
    ];
    set_attributes(xml, active, &values, &mut splices, budget)?;
    set_attributes(
        xml,
        build,
        &[("ascendClassName", name)],
        &mut splices,
        budget,
    )?;
    let block = generated(spec, tree, budget)?;
    children(xml, &spans, active, block, &mut splices, budget)?;
    budget.reserve_bytes(xml.len().saturating_add(spliced_len(&splices)))?;
    let out = splice(xml, splices);
    let read = Build::from_xml(&out, &Limits::default(), budget)?;
    if same_spec(&read.passive_spec, spec, tree, budget)? {
        Ok(out)
    } else {
        Err(OpFault::Unmodelled.into())
    }
}

/// The first `Build` element and the active `Spec`, chosen as the model chooses it.
fn sections<'s>(
    xml: &[u8],
    spans: &'s [ElementSpan],
) -> Option<(&'s ElementSpan, &'s ElementSpan)> {
    let named =
        |span: &ElementSpan, name: &str| xml.get(span.name.clone()) == Some(name.as_bytes());
    let first_child = |name: &str| {
        spans
            .iter()
            .enumerate()
            .find(|(_, span)| span.parent == Some(0) && named(span, name))
    };
    let (_, build) = first_child("Build")?;
    let (tree_at, tree) = first_child("Tree")?;
    let specs = || {
        spans
            .iter()
            .filter(move |span| span.parent == Some(tree_at) && named(span, "Spec"))
    };
    let count = specs().count();
    let last = u32::try_from(count).ok().filter(|&n| n > 0)?;
    let tree_attributes = xml.get(tree.attributes.clone())?;
    let requested =
        lua_number(raw_attribute(tree_attributes, "activeSpec").as_deref()).unwrap_or(1.0);
    let index = (!requested.is_nan())
        .then(|| requested.min(f64::from(last)))
        .and_then(|requested| position(requested, count))?;
    Some((build, specs().nth(index.checked_sub(1)?)?))
}

/// Sets each attribute of `span`'s tag: every occurrence's value is replaced, and an absent one
/// is added after the others.
fn set_attributes(
    xml: &[u8],
    span: &ElementSpan,
    values: &[(&str, &str)],
    splices: &mut Vec<Splice>,
    budget: &mut RequestBudget,
) -> Result<(), BudgetExceeded> {
    let raw = xml.get(span.attributes.clone()).unwrap_or_default();
    let mut found: Vec<(Range<usize>, Range<usize>)> = Vec::new();
    let mut attributes = RawAttributes::new(raw);
    while let Some(pair) = attributes.next_range() {
        reserve_vec(&mut found, 1, budget)?;
        found.push(pair);
    }
    for (key, value) in values {
        let value = escape(value, budget)?;
        let mut present = false;
        for (k, v) in &found {
            if raw.get(k.clone()) == Some(key.as_bytes()) {
                present = true;
                let start = span.attributes.start;
                budget.reserve_bytes(value.len())?;
                reserve_vec(splices, 1, budget)?;
                splices.push(Splice {
                    range: start + v.start..start + v.end,
                    bytes: value.clone().into_bytes(),
                });
            }
        }
        if !present {
            budget.reserve_bytes(key.len().saturating_add(value.len()).saturating_add(4))?;
            reserve_vec(splices, 1, budget)?;
            splices.push(Splice {
                range: span.attributes.end..span.attributes.end,
                bytes: format!(" {key}=\"{value}\"").into_bytes(),
            });
        }
    }
    Ok(())
}

/// Replaces the `WeaponSet` and `Overrides` children of `spec` with `block`, where the first of
/// them stood, else before the end tag; an empty `Spec` tag gains one.
fn children(
    xml: &[u8],
    spans: &[ElementSpan],
    spec: &ElementSpan,
    block: String,
    splices: &mut Vec<Splice>,
    budget: &mut RequestBudget,
) -> Result<(), BudgetExceeded> {
    let spec_at = spans.iter().position(|span| span == spec);
    let replaced = spans
        .iter()
        .filter(|span| span.parent.is_some() && span.parent == spec_at)
        .filter(|span| {
            let name = xml.get(span.name.clone()).unwrap_or_default();
            name == b"Overrides" || name.starts_with(b"WeaponSet")
        });
    let mut block = Some(block.into_bytes());
    for span in replaced {
        reserve_vec(splices, 1, budget)?;
        splices.push(Splice {
            range: span.open.start..span.end,
            bytes: block.take().unwrap_or_default(),
        });
    }
    let Some(block) = block else { return Ok(()) };
    reserve_vec(splices, 1, budget)?;
    if spec.empty {
        let mut bytes = Vec::new();
        reserve_vec(&mut bytes, block.len().saturating_add(8), budget)?;
        bytes.push(b'>');
        bytes.extend_from_slice(&block);
        bytes.extend_from_slice(b"</Spec>");
        splices.push(Splice {
            range: spec.attributes.end..spec.open.end,
            bytes,
        });
    } else {
        splices.push(Splice {
            range: spec.close..spec.close,
            bytes: block,
        });
    }
    Ok(())
}

/// The allocated nodes as PoB2 saves them: ascending, once each.
fn allocated(
    spec: &PassiveSpec,
    budget: &mut RequestBudget,
) -> Result<Vec<NodeId>, BudgetExceeded> {
    let mut nodes = Vec::new();
    reserve_vec(&mut nodes, spec.nodes.len(), budget)?;
    nodes.extend_from_slice(&spec.nodes);
    nodes.sort_unstable();
    nodes.dedup();
    Ok(nodes)
}

/// `nodes`, at most `count` of them, joined by commas.
fn list(
    nodes: impl Iterator<Item = NodeId>,
    count: usize,
    budget: &mut RequestBudget,
) -> Result<String, BudgetExceeded> {
    let mut out = String::new();
    reserve_str(&mut out, count.saturating_mul(ID_BYTES), budget)?;
    for (i, id) in nodes.enumerate() {
        if i > 0 {
            out.push(',');
        }
        let _ = write!(out, "{}", id.0);
    }
    Ok(out)
}

/// Reserves room for `additional` more bytes in `out`, charging `budget` its whole new buffer.
fn reserve_str(
    out: &mut String,
    additional: usize,
    budget: &mut RequestBudget,
) -> Result<(), BudgetExceeded> {
    let mut bytes = std::mem::take(out).into_bytes();
    let reserved = reserve_vec(&mut bytes, additional, budget);
    *out = String::from_utf8(bytes).unwrap_or_default();
    reserved
}

/// The weapon sets of the allocated nodes, by set.
fn weapon_sets(
    spec: &PassiveSpec,
    budget: &mut RequestBudget,
) -> Result<BTreeMap<u8, Vec<NodeId>>, BudgetExceeded> {
    let mut sets: BTreeMap<u8, Vec<NodeId>> = BTreeMap::new();
    for node in allocated(spec, budget)? {
        let Some(set) = spec.weapon_sets.get(&node).map(|set| set.number()) else {
            continue;
        };
        if !sets.contains_key(&set) {
            reserve_btree_entry::<u8, Vec<NodeId>>(budget)?;
        }
        let nodes = sets.entry(set).or_default();
        reserve_vec(nodes, 1, budget)?;
        nodes.push(node);
    }
    Ok(sets)
}

/// The variant choices of `overrides`, as [`Tree::choices`] makes them.
fn choices(
    tree: &Tree,
    overrides: &[VariantOverride],
    budget: &mut RequestBudget,
) -> Result<BTreeMap<NodeId, EffectId>, BudgetExceeded> {
    for _ in overrides {
        reserve_btree_entry::<NodeId, EffectId>(budget)?;
    }
    Ok(tree.choices(overrides))
}

/// The `WeaponSet` and `Overrides` elements of `spec`, as PoB2's `Save` writes them.
fn generated(
    spec: &PassiveSpec,
    tree: &Tree,
    budget: &mut RequestBudget,
) -> Result<String, BudgetExceeded> {
    let mut out = String::new();
    for (set, nodes) in weapon_sets(spec, budget)? {
        let nodes = list(nodes.iter().copied(), nodes.len(), budget)?;
        reserve_str(&mut out, nodes.len().saturating_add(32), budget)?;
        let _ = write!(out, "<WeaponSet{set} nodes=\"{nodes}\"/>");
    }
    reserve_str(&mut out, 16, budget)?;
    out.push_str("<Overrides>");
    for (node, effect) in choices(tree, &spec.variant_overrides, budget)? {
        reserve_str(&mut out, 64, budget)?;
        let _ = write!(
            out,
            "<VariantOverride nodeId=\"{}\" effectId=\"{}\"/>",
            node.0, effect.0
        );
    }
    let overrides = &spec.attribute_overrides;
    let mut of = |wanted: Attribute| {
        let nodes = overrides
            .iter()
            .filter(move |(_, attribute)| **attribute == wanted)
            .map(|(node, _)| *node);
        list(nodes, overrides.len(), budget)
    };
    let (str_nodes, dex_nodes, int_nodes) = (
        of(Attribute::Strength)?,
        of(Attribute::Dexterity)?,
        of(Attribute::Intelligence)?,
    );
    let lists = str_nodes.len() + dex_nodes.len() + int_nodes.len();
    reserve_str(&mut out, lists.saturating_add(80), budget)?;
    let _ = write!(
        out,
        "<AttributeOverride strNodes=\"{str_nodes}\" dexNodes=\"{dex_nodes}\" intNodes=\"{int_nodes}\"/></Overrides>",
    );
    Ok(out)
}

/// Whether `read` holds what `written` means: the class, ascendancy, allocated nodes, the
/// weapon sets and variant choices of the allocated nodes, and the attribute overrides.
fn same_spec(
    read: &PassiveSpec,
    written: &PassiveSpec,
    tree: &Tree,
    budget: &mut RequestBudget,
) -> Result<bool, BudgetExceeded> {
    Ok(read.class == written.class
        && read.ascendancy == written.ascendancy
        && allocated(read, budget)? == allocated(written, budget)?
        && weapon_sets(read, budget)? == weapon_sets(written, budget)?
        && choices(tree, &read.variant_overrides, budget)?
            == choices(tree, &written.variant_overrides, budget)?
        && read.attribute_overrides == written.attribute_overrides)
}

/// `text` with the five XML special characters escaped.
fn escape(text: &str, budget: &mut RequestBudget) -> Result<String, BudgetExceeded> {
    let mut out = String::new();
    reserve_str(&mut out, text.len().saturating_mul(6), budget)?;
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c => out.push(c),
        }
    }
    Ok(out)
}

fn spliced_len(splices: &[Splice]) -> usize {
    splices.iter().map(|s| s.bytes.len()).sum()
}

/// `xml` with `splices` applied; they never overlap, and an insertion goes before a
/// replacement starting at the same byte. The caller reserves the result's bytes.
fn splice(xml: &[u8], mut splices: Vec<Splice>) -> Vec<u8> {
    splices.sort_by_key(|s| (s.range.start, s.range.end));
    let mut out = Vec::with_capacity(xml.len().saturating_add(spliced_len(&splices)));
    let mut at = 0;
    for Splice { range, bytes } in splices {
        out.extend_from_slice(xml.get(at..range.start).unwrap_or_default());
        out.extend_from_slice(&bytes);
        at = at.max(range.end);
    }
    out.extend_from_slice(xml.get(at..).unwrap_or_default());
    out
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::panic)]

    use super::*;
    use crate::ops::tests::node;
    use crate::ops::{AscendancyNode, Role};
    use crate::{AscendancyId, ClassId, WeaponSet};
    use tc_core::budget::{BudgetLimits, Counter};

    /// Start 1 and nodes 2 to 4 of class 1, node 4 a variant node with variants 40 and 41, node 3
    /// an attribute node; ascendancy `Witch2` (index 2, Blood Mage) starts at 10.
    fn tree() -> Tree {
        let mut tree = Tree::default();
        for (id, role) in [
            (1, Role::Start),
            (2, Role::Allocatable),
            (3, Role::Allocatable),
        ] {
            tree.nodes.insert(NodeId(id), node(role, &[]));
        }
        let mut variant = node(Role::Allocatable, &[]);
        variant.variants = Box::new([EffectId(40), EffectId(41)]);
        tree.nodes.insert(NodeId(4), variant);
        tree.nodes.insert(NodeId(10), node(Role::Start, &[]));
        let blood_mage = AscendancyNode {
            start: NodeId(10),
            index: 2,
            name: "Blood Mage".into(),
        };
        let key = (ClassId(1), AscendancyId("Witch2".to_owned()));
        tree.ascendancies.insert(key, blood_mage);
        tree
    }

    fn read(xml: &str) -> PassiveSpec {
        Build::from_xml(
            xml.as_bytes(),
            &Limits::default(),
            &mut RequestBudget::default(),
        )
        .unwrap()
        .passive_spec
    }

    fn write(xml: &str, spec: &PassiveSpec) -> Result<String, BuildError> {
        write_passive_spec(xml.as_bytes(), spec, &tree(), &mut RequestBudget::default())
            .map(|out| String::from_utf8(out).unwrap())
    }

    const HEAD: &str = r#"<?xml version="1.0"?>
<!-- a <Spec nodes="9"/> in a comment -->
<PathOfBuilding2>
	<Build level="50" ascendClassName="None" className="Witch"/>
	<Tree activeSpec="2">
		<Spec treeVersion="0_5" classInternalId="1" ascendancyInternalId="" nodes="1"/>
"#;

    const TAIL: &str = r#"
	</Tree>
	<Notes>keep  this &amp; that</Notes>
</PathOfBuilding2>
"#;

    #[test]
    fn only_the_active_spec_and_the_ascendancy_name_change() {
        let spec = concat!(
            r#"		<Spec title="Main" treeVersion="0_5" classInternalId="1" ascendClassId="0" "#,
            r#"ascendancyInternalId="" nodes="1 2,3,">"#,
            "\n\t\t\t<URL>keep</URL>\n\t\t\t<Overrides><VariantOverride nodeId=\"4\" effectId=\"40\"/></Overrides>",
            "\n\t\t\t<Overrides><AttributeOverride strNodes=\"3\" dexNodes=\"\" intNodes=\"\"/>",
            "<AttributeOverride strNodes=\"\" dexNodes=\"3\" intNodes=\"\"/></Overrides>\n\t\t</Spec>",
        );
        let xml = format!("{HEAD}{spec}{TAIL}");
        let mut edited = read(&xml);
        assert_eq!(
            edited.attribute_overrides.get(&NodeId(3)),
            Some(&Attribute::Dexterity)
        );
        edited.nodes.push(NodeId(4));
        edited.nodes.push(NodeId(10));
        edited.variant_overrides.push(VariantOverride {
            node: NodeId(4),
            effect: EffectId(41),
        });
        edited.ascendancy = Some(AscendancyId("Witch2".to_owned()));
        let want = concat!(
            r#"		<Spec title="Main" treeVersion="0_5" classInternalId="1" ascendClassId="2" "#,
            r#"ascendancyInternalId="Witch2" nodes="1,2,3,4,10">"#,
            "\n\t\t\t<URL>keep</URL>\n\t\t\t<Overrides><VariantOverride nodeId=\"4\" effectId=\"41\"/>",
            "<AttributeOverride strNodes=\"\" dexNodes=\"3\" intNodes=\"\"/></Overrides>\n\t\t\t\n\t\t</Spec>",
        );
        let head = HEAD.replace(
            r#"ascendClassName="None""#,
            r#"ascendClassName="Blood Mage""#,
        );
        assert_eq!(write(&xml, &edited).unwrap(), format!("{head}{want}{TAIL}"));
    }

    #[test]
    fn an_empty_spec_tag_gains_the_attributes_and_children_it_lacks() {
        let xml = r#"<PathOfBuilding2><Build level="1"/><Tree><Spec treeVersion="0_5" classInternalId="1" ascendancyInternalId="" nodes="1"/></Tree></PathOfBuilding2>"#;
        let mut edited = read(xml);
        edited.nodes.push(NodeId(2));
        edited.nodes.push(NodeId(3));
        edited.weapon_sets.insert(NodeId(2), WeaponSet::Second);
        edited.weapon_sets.insert(NodeId(3), WeaponSet::Third);
        let want = concat!(
            r#"<PathOfBuilding2><Build level="1" ascendClassName="None"/><Tree>"#,
            r#"<Spec treeVersion="0_5" classInternalId="1" ascendancyInternalId="" nodes="1,2,3" "#,
            r#"ascendClassId="0">"#,
            r#"<WeaponSet2 nodes="2"/><WeaponSet3 nodes="3"/>"#,
            r#"<Overrides><AttributeOverride strNodes="" dexNodes="" "#,
            r#"intNodes=""/></Overrides></Spec></Tree></PathOfBuilding2>"#,
        );
        assert_eq!(write(xml, &edited).unwrap(), want);
    }

    #[test]
    fn a_spec_it_cannot_find_or_an_unknown_ascendancy_is_refused() {
        let xml = r#"<PathOfBuilding2><Build level="1"/><Tree><Spec treeVersion="0_5" classInternalId="1" ascendancyInternalId="" nodes="1"/></Tree></PathOfBuilding2>"#;
        let spec = read(xml);
        let unreadable = xml.replace("<Tree>", "<Tree><!DOCTYPE x>");
        assert!(matches!(
            write(&unreadable, &spec),
            Err(BuildError::InvalidOp(OpFault::Unmodelled))
        ));
        let mut unknown = spec;
        unknown.ascendancy = Some(AscendancyId("Witch9".to_owned()));
        assert!(matches!(
            write(xml, &unknown),
            Err(BuildError::InvalidOp(OpFault::UnknownAscendancy))
        ));
    }

    #[test]
    fn an_exhausted_budget_is_a_budget_error_at_every_limit_below_what_the_write_needs() {
        let spec = concat!(
            r#"		<Spec treeVersion="0_5" classInternalId="1" ascendancyInternalId="" nodes="1,2">"#,
            r#"<WeaponSet1 nodes="2"/><Overrides><AttributeOverride strNodes="3" dexNodes="" "#,
            r#"intNodes=""/></Overrides></Spec>"#,
        );
        let xml = format!("{HEAD}{spec}{TAIL}");
        let mut edited = read(&xml);
        edited.nodes.extend([NodeId(3), NodeId(4), NodeId(10)]);
        edited.weapon_sets.insert(NodeId(3), WeaponSet::Second);
        edited.variant_overrides.push(VariantOverride {
            node: NodeId(4),
            effect: EffectId(40),
        });
        edited.ascendancy = Some(AscendancyId("Witch2".to_owned()));
        let mut full = RequestBudget::default();
        let want = write_passive_spec(xml.as_bytes(), &edited, &tree(), &mut full).unwrap();
        let mut reading = RequestBudget::default();
        Build::from_xml(&want, &Limits::default(), &mut reading).unwrap();
        assert!(full.used(Counter::XmlNodes) > reading.used(Counter::XmlNodes));
        assert!(full.used(Counter::Memory) > reading.used(Counter::Memory));
        for counter in [Counter::XmlNodes, Counter::Memory] {
            let needed = full.used(counter);
            assert!(needed > 0, "{counter:?}");
            for limit in 0..needed {
                let limits = BudgetLimits::default().with(counter, limit);
                let mut budget = RequestBudget::new(limits);
                match write_passive_spec(xml.as_bytes(), &edited, &tree(), &mut budget) {
                    Err(BuildError::BudgetExceeded(exceeded)) => {
                        assert_eq!(exceeded.counter, counter, "{counter:?} at {limit}");
                    }
                    other => panic!("{counter:?} at {limit}: {other:?}"),
                }
            }
            let limits = BudgetLimits::default().with(counter, needed);
            let mut budget = RequestBudget::new(limits);
            let out = write_passive_spec(xml.as_bytes(), &edited, &tree(), &mut budget);
            assert_eq!(out.unwrap(), want, "{counter:?}");
        }
    }
}
