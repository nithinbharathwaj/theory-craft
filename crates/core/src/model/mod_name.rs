//! Mod names and the opaque names they are built from.
//!
//! `StatId`, `VarId` and `OutputName` hide their representation: M1-03 replaces the strings with
//! generated and interned ids behind the same API. They are deliberately not `Ord`, because an
//! interning order must never reach a result.

// Behaviour reference: ModStore.lua multiplierName, conditionName (lines 21-28) @ 0ed218c5

use std::sync::Arc;

macro_rules! opaque_name {
    ($(#[$doc:meta])* $name:ident) => {
        $(#[$doc])*
        #[derive(Clone, Debug, PartialEq, Eq, Hash)]
        pub struct $name(Arc<str>);

        impl $name {
            /// The name for PoB's string.
            #[must_use]
            pub fn from_pob(name: &str) -> Self {
                Self(name.into())
            }

            /// PoB's string for this name.
            #[must_use]
            pub fn pob_name(&self) -> &str {
                &self.0
            }

            /// The most heap bytes a new name owns: its shared string.
            #[must_use]
            pub fn heap_bytes(&self) -> usize {
                super::heap::Heap::heap(self)
            }
        }
    };
}

opaque_name!(
    /// A mod stat, such as `Life` in a `Life` BASE mod.
    StatId
);
opaque_name!(
    /// A condition or multiplier variable, such as `FullLife` or `PowerCharge`.
    VarId
);
opaque_name!(
    /// A PoB output stat read by a tag through `GetStat`, such as `Life` in `actor.output`.
    /// A separate namespace from [`StatId`].
    OutputName
);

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
