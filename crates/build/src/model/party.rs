// Behaviour reference: src/Classes/PartyTab.lua PartyTabClass:Load (lines 516-573) @ 868135ae

use tc_core::RequestBudget;
use tc_core::budget::Counter;

use super::{attr, elements, owned, reserve_items};
use crate::{BuildError, Element, Node};

/// A list of the party tab, by the `name` PoB saves its `ImportedBuffs` element under.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PartyList {
    /// `PartyMemberStats`: the party actor's flags and outputs.
    MemberStats,
    /// `Aura`: the allies' auras, aura debuffs, extra auras and other effects.
    Auras,
    /// `Curse`: the allies' curses and marks.
    Curses,
    /// `Warcry Skills`.
    Warcries,
    /// `Link Skills`.
    Links,
    /// `EnemyConditions`: conditions on the enemy.
    EnemyConditions,
    /// `EnemyMods`: mods on the enemy.
    EnemyMods,
}

impl PartyList {
    /// Every list, in PoB's `Load` order.
    pub const ALL: [Self; 7] = [
        Self::MemberStats,
        Self::Auras,
        Self::Curses,
        Self::Warcries,
        Self::Links,
        Self::EnemyConditions,
        Self::EnemyMods,
    ];

    /// The name PoB saves the list under.
    #[must_use]
    pub fn pob_name(self) -> &'static str {
        match self {
            Self::MemberStats => "PartyMemberStats",
            Self::Auras => "Aura",
            Self::Curses => "Curse",
            Self::Warcries => "Warcry Skills",
            Self::Links => "Link Skills",
            Self::EnemyConditions => "EnemyConditions",
            Self::EnemyMods => "EnemyMods",
        }
    }

    fn from_pob(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|list| list.pob_name() == name)
    }
}

/// One saved list: its text, as PoB reads it into the list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PartyImport {
    /// The list.
    pub list: PartyList,
    /// Its text, empty when the element has none.
    pub text: String,
}

/// The party tab: every list PoB reads, in document order. PoB reads a repeated list again
/// into the same list, so repeats are kept.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Party {
    /// The lists, in document order.
    pub imports: Vec<PartyImport>,
}

impl Party {
    /// Whether no list has text, so the party changes nothing.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.imports.iter().all(|import| import.text.is_empty())
    }

    /// The texts of `list`, in document order.
    pub fn texts(&self, list: PartyList) -> impl Iterator<Item = &str> {
        self.imports
            .iter()
            .filter(move |import| import.list == list)
            .map(|import| import.text.as_str())
    }
}

pub(super) fn read(party: &Element, budget: &mut RequestBudget) -> Result<Party, BuildError> {
    budget.charge_iter(Counter::Iterations, party.children.len())?;
    let mut imports = Vec::new();
    for element in elements(party).filter(|e| e.name == "ImportedBuffs") {
        let Some(list) = attr(element, "name").and_then(PartyList::from_pob) else {
            continue;
        };
        let text = match element.children.first() {
            None => String::new(),
            Some(Node::Text(text)) => owned(text, budget)?,
            Some(Node::Element(_)) => {
                return Err(BuildError::Unsupported {
                    feature: "party list holding an element",
                });
            }
        };
        reserve_items(&mut imports, 1, budget)?;
        imports.push(PartyImport { list, text });
    }
    Ok(Party { imports })
}
