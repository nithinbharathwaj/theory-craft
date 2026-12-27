//! Writes an edited passive spec back into the build XML it was read from, as PoB2's `Save`
//! writes a spec, and leaves every byte outside the active `Spec` element and the `Build`
//! element's `ascendClassName` as it was.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::ops::Range;

use tc_core::RequestBudget;

use crate::model::{lua_number, position};
use crate::ops::Tree;
use crate::xml::{ElementSpan, RawAttributes, element_spans, raw_attribute};
use crate::{Attribute, Build, BuildError, Limits, NodeId, OpFault, PassiveSpec};

/// One replacement of a byte range of the input.
struct Splice {
    range: Range<usize>,
    bytes: Vec<u8>,
}

/// `xml` with its active spec rewritten to `spec`: the spec's `nodes`, `ascendClassId` and
/// `ascendancyInternalId`, its `WeaponSet` and `Overrides` children as PoB2's `Save` writes them,
/// and the `Build` element's `ascendClassName`. Reads the result back and fails unless it holds
/// `spec`. Charges `budget` for the read.
///
/// # Errors
///
/// [`BuildError::InvalidOp`] with [`OpFault::Unmodelled`] when the spec cannot be found or the
/// result does not read back as `spec`, [`OpFault::UnknownAscendancy`] when the class has no
/// such ascendancy; any error reading the result; [`BuildError::BudgetExceeded`].
// Behaviour reference: src/Classes/PassiveSpec.lua Save (lines 283-393) and
// src/Modules/Build.lua Save § ascendClassName @ 868135ae
pub fn write_passive_spec(
    xml: &[u8],
    spec: &PassiveSpec,
    tree: &Tree,
    budget: &mut RequestBudget,
) -> Result<Vec<u8>, BuildError> {
    let spans = element_spans(xml).ok_or(OpFault::Unmodelled)?;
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
    set_attributes(
        xml,
        active,
        &[
            ("ascendClassId", &index.to_string()),
            ("ascendancyInternalId", internal_id),
            ("nodes", &list(&allocated(spec))),
        ],
        &mut splices,
    );
    set_attributes(xml, build, &[("ascendClassName", name)], &mut splices);
    children(xml, &spans, active, &generated(spec, tree), &mut splices);
    budget.reserve_bytes(xml.len().saturating_add(spliced_len(&splices)))?;
    let out = splice(xml, splices);
    let read = Build::from_xml(&out, &Limits::default(), budget)?;
    if same_spec(&read.passive_spec, spec, tree) {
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
    let specs: Vec<&ElementSpan> = spans
        .iter()
        .filter(|span| span.parent == Some(tree_at) && named(span, "Spec"))
        .collect();
    let last = u32::try_from(specs.len()).ok().filter(|&n| n > 0)?;
    let tree_attributes = xml.get(tree.attributes.clone())?;
    let requested =
        lua_number(raw_attribute(tree_attributes, "activeSpec").as_deref()).unwrap_or(1.0);
    let index = (!requested.is_nan())
        .then(|| requested.min(f64::from(last)))
        .and_then(|requested| position(requested, specs.len()))?;
    Some((build, specs.get(index - 1)?))
}

/// Sets each attribute of `span`'s tag: every occurrence's value is replaced, and an absent one
/// is added after the others.
fn set_attributes(
    xml: &[u8],
    span: &ElementSpan,
    values: &[(&str, &str)],
    splices: &mut Vec<Splice>,
) {
    let raw = xml.get(span.attributes.clone()).unwrap_or_default();
    let mut found: Vec<(Range<usize>, Range<usize>)> = Vec::new();
    let mut attributes = RawAttributes::new(raw);
    while let Some(pair) = attributes.next_range() {
        found.push(pair);
    }
    for (key, value) in values {
        let value = escape(value);
        let mut present = false;
        for (k, v) in &found {
            if raw.get(k.clone()) == Some(key.as_bytes()) {
                present = true;
                let start = span.attributes.start;
                splices.push(Splice {
                    range: start + v.start..start + v.end,
                    bytes: value.clone().into_bytes(),
                });
            }
        }
        if !present {
            splices.push(Splice {
                range: span.attributes.end..span.attributes.end,
                bytes: format!(" {key}=\"{value}\"").into_bytes(),
            });
        }
    }
}

/// Replaces the `WeaponSet` and `Overrides` children of `spec` with `block`, where the first of
/// them stood, else before the end tag; an empty `Spec` tag gains one.
fn children(
    xml: &[u8],
    spans: &[ElementSpan],
    spec: &ElementSpan,
    block: &str,
    splices: &mut Vec<Splice>,
) {
    let spec_at = spans.iter().position(|span| span == spec);
    let replaced: Vec<&ElementSpan> = spans
        .iter()
        .filter(|span| span.parent.is_some() && span.parent == spec_at)
        .filter(|span| {
            let name = xml.get(span.name.clone()).unwrap_or_default();
            name == b"Overrides" || name.starts_with(b"WeaponSet")
        })
        .collect();
    let mut block = Some(block.as_bytes().to_vec());
    for span in replaced {
        splices.push(Splice {
            range: span.open.start..span.end,
            bytes: block.take().unwrap_or_default(),
        });
    }
    let Some(block) = block else { return };
    if spec.empty {
        let mut bytes = b">".to_vec();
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
}

/// The allocated nodes as PoB2 saves them: ascending, once each.
fn allocated(spec: &PassiveSpec) -> Vec<NodeId> {
    let mut nodes = spec.nodes.clone();
    nodes.sort_unstable();
    nodes.dedup();
    nodes
}

fn list(nodes: &[NodeId]) -> String {
    let ids: Vec<String> = nodes.iter().map(|id| id.0.to_string()).collect();
    ids.join(",")
}

/// The weapon sets of the allocated nodes, by set.
fn weapon_sets(spec: &PassiveSpec) -> BTreeMap<u8, Vec<NodeId>> {
    let mut sets: BTreeMap<u8, Vec<NodeId>> = BTreeMap::new();
    for node in allocated(spec) {
        let Some(set) = spec.weapon_sets.get(&node) else {
            continue;
        };
        sets.entry(set.number()).or_default().push(node);
    }
    sets
}

/// The `WeaponSet` and `Overrides` elements of `spec`, as PoB2's `Save` writes them.
fn generated(spec: &PassiveSpec, tree: &Tree) -> String {
    let mut out = String::new();
    for (set, nodes) in weapon_sets(spec) {
        let _ = write!(out, "<WeaponSet{set} nodes=\"{}\"/>", list(&nodes));
    }
    out.push_str("<Overrides>");
    for (node, effect) in tree.choices(&spec.variant_overrides) {
        let _ = write!(
            out,
            "<VariantOverride nodeId=\"{}\" effectId=\"{}\"/>",
            node.0, effect.0
        );
    }
    let of = |wanted: Attribute| {
        let nodes: Vec<NodeId> = (spec.attribute_overrides.iter())
            .filter(|(_, attribute)| **attribute == wanted)
            .map(|(node, _)| *node)
            .collect();
        list(&nodes)
    };
    let _ = write!(
        out,
        "<AttributeOverride strNodes=\"{}\" dexNodes=\"{}\" intNodes=\"{}\"/></Overrides>",
        of(Attribute::Strength),
        of(Attribute::Dexterity),
        of(Attribute::Intelligence)
    );
    out
}

/// Whether `read` holds what `written` means: the class, ascendancy, allocated nodes, the
/// weapon sets and variant choices of the allocated nodes, and the attribute overrides.
fn same_spec(read: &PassiveSpec, written: &PassiveSpec, tree: &Tree) -> bool {
    read.class == written.class
        && read.ascendancy == written.ascendancy
        && allocated(read) == allocated(written)
        && weapon_sets(read) == weapon_sets(written)
        && tree.choices(&read.variant_overrides) == tree.choices(&written.variant_overrides)
        && read.attribute_overrides == written.attribute_overrides
}

fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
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
    out
}

fn spliced_len(splices: &[Splice]) -> usize {
    splices.iter().map(|s| s.bytes.len()).sum()
}

/// `xml` with `splices` applied; they never overlap, and an insertion goes before a
/// replacement starting at the same byte.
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
    use crate::{AscendancyId, ClassId, EffectId, VariantOverride, WeaponSet};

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
}
