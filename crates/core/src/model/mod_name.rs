//! Mod names and the interned names they are built from.
//!
//! `StatId`, `VarId` and `OutputName` are ids into one interning table each
//! ([`intern`](super::intern)): the names `outputs.toml` declares have fixed ids and constants
//! (`StatId::LIFE`), and every other name gets an id when it is first seen. They are
//! deliberately not `Ord`, because an interning order must never reach a result. Names built
//! from untrusted text go through the budgeted, capped `intern`; `from_pob` is for trusted names.

// Behaviour reference: ModStore.lua multiplierName, conditionName (lines 21-28) @ 0ed218c5

use std::fmt;

use super::intern::{MAX_NAMES, Names};
use crate::Error;
use crate::budget::RequestBudget;
use crate::stats::{self, OutStat};

static STAT_IDS: Names = Names::new(&stats::STAT_ID_NAMES, stats::stat_id, MAX_NAMES);
static VAR_IDS: Names = Names::new(&stats::VAR_ID_NAMES, stats::var_id, MAX_NAMES);
static OUTPUT_NAMES: Names = Names::new(&stats::OUT_STAT_NAMES, out_stat_id, MAX_NAMES);

/// The id of the output name `name` when it is an [`OutStat`]: its position in declaration
/// order, which is also its position in [`stats::OUT_STAT_NAMES`].
fn out_stat_id(name: &str) -> Option<usize> {
    OutStat::from_pob(name).map(|stat| stat as usize)
}

macro_rules! interned_name {
    ($(#[$doc:meta])* $name:ident, $names:ident) => {
        $(#[$doc])*
        #[derive(Clone, Copy, PartialEq, Eq, Hash)]
        pub struct $name(pub(crate) usize);

        impl $name {
            /// The name for PoB's string.
            #[must_use]
            pub fn from_pob(name: &str) -> Self {
                Self($names.id(name))
            }

            /// The name for PoB's string `name` built from untrusted text, such as a mod line.
            ///
            /// Charges the name's bytes to [`Counter::Memory`](crate::budget::Counter::Memory) on
            /// every call, whether the name is new or not, so the cost never depends on what
            /// earlier requests interned.
            ///
            /// # Errors
            ///
            /// [`Error::BudgetExceeded`] when the bytes do not fit `budget`, and
            /// [`Error::InternFull`] when `name` is new and its namespace is full.
            pub fn intern(name: &str, budget: &mut RequestBudget) -> Result<Self, Error> {
                $names.intern(name, budget).map(Self)
            }

            /// PoB's string for this name.
            #[must_use]
            pub fn pob_name(&self) -> &'static str {
                $names.name(self.0)
            }

            /// The most heap bytes the name can hold: its string, counted as if it were new to the
            /// interning table.
            #[must_use]
            pub fn heap_bytes(&self) -> usize {
                super::heap::Heap::heap(self)
            }
        }

        impl fmt::Debug for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.debug_tuple(stringify!($name)).field(&self.pob_name()).finish()
            }
        }
    };
}

interned_name!(
    /// A mod stat, such as `Life` in a `Life` BASE mod.
    StatId,
    STAT_IDS
);
interned_name!(
    /// A condition or multiplier variable, such as `FullLife` or `PowerCharge`.
    VarId,
    VAR_IDS
);
interned_name!(
    /// A PoB output stat read by a tag through `GetStat`, such as `Life` in `actor.output`.
    /// A separate namespace from [`StatId`]. Every [`OutStat`] is one.
    OutputName,
    OUTPUT_NAMES
);

impl OutputName {
    /// The typed output stat of this name, if `outputs.toml` declares it (design note 0001
    /// §8, Q3).
    ///
    /// ```
    /// use tc_core::model::OutputName;
    /// use tc_core::stats::OutStat;
    ///
    /// assert_eq!(OutputName::from_pob("Life").out_stat(), Some(OutStat::Life));
    /// assert_eq!(OutputName::from(OutStat::Life), OutputName::from_pob("Life"));
    /// assert_eq!(OutputName::from_pob("NotDeclared").out_stat(), None);
    /// ```
    #[must_use]
    pub fn out_stat(&self) -> Option<OutStat> {
        OutStat::ALL.get(self.0).copied()
    }
}

impl From<OutStat> for OutputName {
    fn from(stat: OutStat) -> Self {
        Self(stat as usize)
    }
}

const CONDITION_PREFIX: &str = "Condition:";
const MULTIPLIER_PREFIX: &str = "Multiplier:";

/// The name a mod is stored under.
///
/// PoB stores conditions and multipliers as mods named `Condition:<var>` and
/// `Multiplier:<var>`; every other name is a stat.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum ModName {
    /// A stat mod.
    Stat(StatId),
    /// A mod that sets a condition (`Condition:<var>`).
    Condition(VarId),
    /// A mod that adds to a multiplier (`Multiplier:<var>`).
    Multiplier(VarId),
}

impl ModName {
    /// Splits PoB's mod name into its kind and name.
    ///
    /// ```
    /// use tc_core::model::{ModName, VarId};
    ///
    /// let name = ModName::from_pob("Condition:FullLife");
    /// assert_eq!(name, ModName::Condition(VarId::from_pob("FullLife")));
    /// assert_eq!(name.to_pob(), "Condition:FullLife");
    /// ```
    #[must_use]
    pub fn from_pob(name: &str) -> Self {
        if let Some(var) = name.strip_prefix(CONDITION_PREFIX) {
            Self::Condition(VarId::from_pob(var))
        } else if let Some(var) = name.strip_prefix(MULTIPLIER_PREFIX) {
            Self::Multiplier(VarId::from_pob(var))
        } else {
            Self::Stat(StatId::from_pob(name))
        }
    }

    /// The mod name for PoB's string `name` built from untrusted text, split as
    /// [`from_pob`](Self::from_pob) splits it and interned with its part's `intern`.
    ///
    /// # Errors
    ///
    /// [`Error::BudgetExceeded`] when the interned part's bytes do not fit `budget`, and
    /// [`Error::InternFull`] when it is new and its namespace is full.
    pub fn intern(name: &str, budget: &mut RequestBudget) -> Result<Self, Error> {
        Ok(if let Some(var) = name.strip_prefix(CONDITION_PREFIX) {
            Self::Condition(VarId::intern(var, budget)?)
        } else if let Some(var) = name.strip_prefix(MULTIPLIER_PREFIX) {
            Self::Multiplier(VarId::intern(var, budget)?)
        } else {
            Self::Stat(StatId::intern(name, budget)?)
        })
    }

    /// PoB's mod name.
    #[must_use]
    pub fn to_pob(&self) -> String {
        match self {
            Self::Stat(stat) => stat.pob_name().to_owned(),
            Self::Condition(var) => format!("{CONDITION_PREFIX}{}", var.pob_name()),
            Self::Multiplier(var) => format!("{MULTIPLIER_PREFIX}{}", var.pob_name()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::budget::Counter;

    #[test]
    fn mod_name_intern_splits_as_from_pob_and_charges_the_interned_part() {
        let mut budget = RequestBudget::default();
        for name in [
            "Condition:OnFullLife",
            "Multiplier:Rage",
            "LifeRegenPercent",
        ] {
            let interned = ModName::intern(name, &mut budget).unwrap();
            assert_eq!(interned, ModName::from_pob(name));
        }
        assert_eq!(budget.used(Counter::Memory), 10 + 4 + 16);
    }
}
