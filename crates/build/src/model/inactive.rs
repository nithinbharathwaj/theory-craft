//! Inactive passive specs: the class ids PoB2's loader would select for them, and the overrides it
//! would read.

use std::collections::BTreeMap;

use tc_core::RequestBudget;

use super::{attr, elements, lua_number, owned, read_overrides};
use crate::{BuildError, Element};

/// The class and ascendancy ids PoB2's loader selects for an inactive spec, as saved.
///
/// PoB2 loads every spec, and selecting a class the spec's tree does not have aborts the whole
/// build load. Checking that needs the tree data, so the caller does it:
/// - the class is the class that [`Self::class_internal_id`] maps to among the tree's class
///   integer ids, if any, else [`Self::class_fallback`];
/// - the ascendancy is the one [`Self::ascendancy_internal_id`] names among the tree's
///   ascendancy internal ids, if any, else [`Self::ascendancy_fallback`];
/// - if either ends [`LegacyId::Absent`], PoB2 skips the spec;
/// - otherwise a class that is [`LegacyId::Unreadable`] or not a class of the tree for
///   [`Self::tree_version`] aborts the load, so the build must be rejected.
///
/// An unknown ascendancy does not abort: PoB2 then selects the class's base ascendancy.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct InactiveSpecClass {
    /// The spec's tree version, as saved; one PoB2 knows, though not necessarily one the model
    /// supports.
    pub tree_version: String,
    /// `classInternalId` as Lua's `tonumber` reads it; `None` when absent or nil.
    pub class_internal_id: Option<f64>,
    /// The class id PoB2 selects when `classInternalId` maps to no class: the legacy `classId`,
    /// translated for trees `0_1` to `0_3` when `classInternalId` is absent.
    pub class_fallback: LegacyId,
    /// `ascendancyInternalId` when it is present and not empty.
    pub ascendancy_internal_id: Option<String>,
    /// The ascendancy id PoB2 selects when `ascendancyInternalId` names none: 0 when it is empty,
    /// else the legacy `ascendClassId`.
    pub ascendancy_fallback: LegacyId,
}

/// A legacy numeric id attribute as PoB2's spec loader reads it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LegacyId {
    /// The attribute is absent or -1; PoB2 treats the id as missing and skips the spec.
    Absent,
    /// The attribute is present but Lua's `tonumber` reads it as nil.
    Unreadable,
    /// The id.
    Number(f64),
}

impl InactiveSpecClass {
    /// Whether PoB2 certainly skips the spec, whatever the tree data holds.
    fn skipped(&self) -> bool {
        (self.class_internal_id.is_none() && self.class_fallback == LegacyId::Absent)
            || (self.ascendancy_internal_id.is_none()
                && self.ascendancy_fallback == LegacyId::Absent)
    }
}

/// The class ids PoB2 selects for an inactive spec, or `None` when it never selects one (no node
/// list, an early return, or a missing class or ascendancy). Fails where reading the spec's
/// overrides aborts PoB2's load.
// Behaviour reference: src/Classes/PassiveSpec.lua Load, SelectClass, SelectAscendClass @ 0ed218c5
pub(super) fn inactive_spec(
    spec: &Element,
    budget: &mut RequestBudget,
) -> Result<Option<InactiveSpecClass>, BuildError> {
    if attr(spec, "nodes").is_none() || returns_early(spec) {
        return Ok(None);
    }
    let tree_version = attr(spec, "treeVersion").unwrap_or("0_1");
    let class_internal = attr(spec, "classInternalId");
    let mut class_fallback = legacy_id(attr(spec, "classId"));
    if class_internal.is_none() {
        class_fallback = translate_legacy_class(tree_version, class_fallback);
    }
    let ascendancy_internal = attr(spec, "ascendancyInternalId");
    let class = InactiveSpecClass {
        tree_version: owned(tree_version, budget)?,
        class_internal_id: lua_number(class_internal),
        class_fallback,
        ascendancy_internal_id: ascendancy_internal
            .filter(|id| !id.is_empty())
            .map(|id| owned(id, budget))
            .transpose()?,
        ascendancy_fallback: match ascendancy_internal {
            Some("") => LegacyId::Number(0.0),
            _ => legacy_id(attr(spec, "ascendClassId")),
        },
    };
    if class.skipped() {
        return Ok(None);
    }
    for overrides in elements(spec).filter(|e| e.name == "Overrides") {
        read_overrides(overrides, &mut BTreeMap::new(), &mut Vec::new(), budget)?;
    }
    Ok(Some(class))
}

/// Whether PoB2's load returns before selecting a class: a `Socket` without `nodeId` or
/// `itemId`, or a `WeaponSet…` element without `nodes`. (A `URL` without text also returns early;
/// the caller has rejected it already.)
fn returns_early(spec: &Element) -> bool {
    elements(spec).any(|child| match child.name.as_str() {
        "Sockets" => elements(child).any(|socket| {
            socket.name == "Socket"
                && (attr(socket, "nodeId").is_none() || attr(socket, "itemId").is_none())
        }),
        name => name.starts_with("WeaponSet") && attr(child, "nodes").is_none(),
    })
}

fn legacy_id(text: Option<&str>) -> LegacyId {
    match text {
        None => LegacyId::Absent,
        Some(text) => match lua_number(Some(text)) {
            None => LegacyId::Unreadable,
            // PoB2 marks a missing id as -1.
            Some(id) if id.total_cmp(&-1.0).is_eq() => LegacyId::Absent,
            Some(id) => LegacyId::Number(id),
        },
    }
}

/// PoB2's translation of legacy class ids saved by trees `0_1` to `0_3`; other ids are kept.
// Behaviour reference: src/Classes/PassiveSpec.lua legacyClassIdMap @ 0ed218c5
fn translate_legacy_class(tree_version: &str, id: LegacyId) -> LegacyId {
    let map: &[u8] = match tree_version {
        "0_1" => &[2, 6, 9, 1, 7, 10],
        "0_2" | "0_3" => &[2, 8, 6, 9, 1, 7, 10],
        _ => return id,
    };
    let LegacyId::Number(old) = id else {
        return id;
    };
    // `+ 0.0` folds -0 into 0, which Lua treats as the same key.
    let old = old + 0.0;
    (0u8..)
        .zip(map)
        .find(|(key, _)| f64::from(*key).total_cmp(&old).is_eq())
        .map_or(id, |(_, &new)| LegacyId::Number(f64::from(new)))
}
