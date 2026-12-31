//! Whether the build's items change PoB2's passive tree roots, which tree ops and pathing do not
//! model: a jewel socket an item grants, a jewel's alternate class start, or a jewel that lets
//! passives in its radius be allocated without a path.

use tc_core::budget::Counter;
use tc_core::model::{ModName, ModValue, Modifier, TableKey};
use tc_core::{ModSource, RequestBudget};
use tc_data::{GameData, NodeKind};
use tc_item::{ItemData, ItemError, Limits};

use crate::model::is_lua_space;
use crate::{Build, BuildError, Element, Node, OpFault};

/// The stage [`Build::read_items`] charges the request budget as.
const STAGE: &str = "build.items";

/// What the build's items do to the passive tree's roots.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ItemRoots {
    /// No item changes them, or the build has none.
    Unchanged,
    /// The build has items, not yet read.
    Unread,
    /// An item changes them, or one could not be read.
    Changed,
}

impl ItemRoots {
    pub(crate) fn of(items: Option<&Element>) -> Self {
        if items.is_some_and(|items| saved(items).next().is_some()) {
            Self::Unread
        } else {
            Self::Unchanged
        }
    }
}

impl Build {
    /// Reads the build's items with `mods`, finding their bases in `data`, and records whether
    /// any changes PoB2's passive tree roots. Charges `budget` as stage `build.items`.
    ///
    /// # Errors
    ///
    /// [`BuildError::BudgetExceeded`], or [`BuildError::ModSource`] when `mods` fails.
    // Behaviour reference: src/Classes/PassiveSpec.lua CollectGrantedPassiveNodesFromItems,
    // ResolveGrantedPassiveNodes, SetGrantedPassiveNodes, BuildAllDependsAndPaths
    // § alternateClassStartNodes, § intuitiveLeapLikesAffecting (lines 1310-1471, 1665-1675,
    // 1722-1750), src/Classes/Item.lua BuildModList § jewelData (lines 2927-2932),
    // src/Modules/CalcSetup.lua initEnv (lines 1231-1233) @ 60e8e7c4
    pub fn read_items(
        &mut self,
        data: &GameData,
        mods: &dyn ModSource,
        budget: &mut RequestBudget,
    ) -> Result<(), BuildError> {
        let outer = budget.enter_stage(STAGE);
        let roots = self.item_roots_of(data, mods, budget);
        budget.enter_stage(outer);
        self.item_roots = roots?;
        Ok(())
    }

    fn item_roots_of(
        &self,
        data: &GameData,
        mods: &dyn ModSource,
        budget: &mut RequestBudget,
    ) -> Result<ItemRoots, BuildError> {
        let Some(items) = self
            .items
            .as_ref()
            .filter(|items| saved(items).next().is_some())
        else {
            return Ok(ItemRoots::Unchanged);
        };
        let item_data = ItemData::new(data);
        for text in saved(items).filter_map(item_text) {
            let item = match tc_item::parse(text, &item_data, mods, &Limits::default(), budget) {
                Ok(item) => item,
                Err(ItemError::Budget(exceeded)) => return Err(exceeded.into()),
                Err(ItemError::Parse(tc_core::Error::BudgetExceeded(exceeded))) => {
                    return Err(exceeded.into());
                }
                Err(ItemError::Parse(error)) => return Err(BuildError::ModSource(error)),
                Err(_) => return Ok(ItemRoots::Changed),
            };
            budget.charge_iter(Counter::Iterations, item.unanswered.len())?;
            for line in &item.unanswered {
                if may_change_roots(line, data, budget)? {
                    return Ok(ItemRoots::Changed);
                }
            }
            budget.charge_iter(Counter::Iterations, item.lines.len())?;
            for line in item.lines.iter().filter(|line| line.copies > 0) {
                for modifier in &line.mods {
                    if changes_roots(modifier, data, budget)? {
                        return Ok(ItemRoots::Changed);
                    }
                }
            }
        }
        Ok(ItemRoots::Unchanged)
    }

    /// Refuses a tree edit or path query while the build's items may change the roots.
    pub(crate) fn items_modelled(&self) -> Result<(), OpFault> {
        match self.item_roots {
            ItemRoots::Unchanged => Ok(()),
            ItemRoots::Unread | ItemRoots::Changed => Err(OpFault::Unmodelled),
        }
    }
}

/// Whether `modifier` grants a jewel socket, names an alternate class start, or makes passives in
/// a jewel's radius allocatable without a path.
fn changes_roots(
    modifier: &Modifier,
    data: &GameData,
    budget: &mut RequestBudget,
) -> Result<bool, BuildError> {
    let ModName::Stat(stat) = &modifier.name else {
        return Ok(false);
    };
    Ok(match (stat.pob_name(), &modifier.value) {
        ("GrantedPassive", ModValue::Str(passive)) => names_socket(passive, data, budget)?,
        ("GrantedPassive", ModValue::Table(table)) => {
            field(table, "type") == Some("SinisterJewelSockets")
        }
        ("AlternateClassStart", _) => true,
        ("JewelData", ModValue::Table(table)) => {
            matches!(
                field(table, "key"),
                Some("intuitiveLeapLike" | "fromNothingKeystone")
            )
        }
        _ => false,
    })
}

/// Whether `passive` names a jewel socket, as PoB2's `normalisePassiveName` compares names:
/// case-insensitively, without surrounding space.
fn names_socket(
    passive: &str,
    data: &GameData,
    budget: &mut RequestBudget,
) -> Result<bool, BuildError> {
    budget.charge_iter(Counter::Iterations, data.nodes().len())?;
    let passive = passive.trim_matches(is_lua_space);
    Ok((data.nodes().iter()).any(|node| {
        node.kind == NodeKind::JewelSocket
            && (node.name.trim_matches(is_lua_space)).eq_ignore_ascii_case(passive)
    }))
}

/// Whether `line`, which the mod source has no answer for, may give a mod [`changes_roots`]
/// detects. Every ModParser.lua form that gives one holds "allocat"; of the "allocates (.+)" lines,
/// only those that name a jewel socket, grant Sinister sockets or name a Forbidden match may.
// Behaviour reference: src/Modules/ModParser.lua "can allocate passive(s| skills) from the (%a+)'s
// starting point", "non-keystone passive skills in … radius of allocated keystone passive skills
// can be allocated without being connected to your tree", "passives in radius( of …)? can be
// allocated without being connected to your tree", "allocates (.+) if you have the matching
// modifiers? on forbidden (.+)", "allocates (%d+) sinister jewel sockets?", "allocates (.+)"
// (lines 2944-2945, 5797, 5804-5808, 6167-6169) @ 60e8e7c4
fn may_change_roots(
    line: &str,
    data: &GameData,
    budget: &mut RequestBudget,
) -> Result<bool, BuildError> {
    if !contains(line, "allocat") {
        return Ok(false);
    }
    let line = line.trim_matches(is_lua_space);
    let Some(passive) = line
        .get(..ALLOCATES.len())
        .filter(|head| head.eq_ignore_ascii_case(ALLOCATES))
        .and_then(|_| line.get(ALLOCATES.len()..))
        .filter(|passive| !passive.is_empty())
    else {
        return Ok(true);
    };
    let sinister = passive.split_once(' ').is_some_and(|(count, rest)| {
        !count.is_empty()
            && count.bytes().all(|b| b.is_ascii_digit())
            && contains(rest, "sinister jewel socket")
    });
    if sinister || contains(passive, "on forbidden") {
        return Ok(true);
    }
    names_socket(passive, data, budget)
}

const ALLOCATES: &str = "allocates ";

/// Whether `text` holds `word`, case-insensitively.
fn contains(text: &str, word: &str) -> bool {
    (text.as_bytes().windows(word.len())).any(|part| part.eq_ignore_ascii_case(word.as_bytes()))
}

fn field<'t>(table: &'t tc_core::model::LuaTable, key: &str) -> Option<&'t str> {
    match table.get(&TableKey::Str(key.into())) {
        Some(ModValue::Str(value)) => Some(value),
        _ => None,
    }
}

fn saved(items: &Element) -> impl Iterator<Item = &Element> {
    items.children.iter().filter_map(|child| match child {
        Node::Element(item) if item.name == "Item" => Some(item),
        _ => None,
    })
}

/// An item's text: its last text node.
fn item_text(item: &Element) -> Option<&str> {
    item.children.iter().rev().find_map(|child| match child {
        Node::Text(text) => Some(text.as_str()),
        Node::Element(_) => None,
    })
}
