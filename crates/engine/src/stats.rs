//! Typed calculation results, per actor.

use std::fmt;

use tc_core::budget::{BudgetExceeded, BudgetedMap, RequestBudget};

/// A family of output stats, which a stage declares it writes.
///
/// Until PLAN M1-03 generates the typed `OutStat`, a family is one named scalar stat, such as
/// `Life`, and the [`StatStore`] is keyed by family.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct OutFamily(&'static str);

impl OutFamily {
    /// The family named `name`.
    #[must_use]
    pub const fn new(name: &'static str) -> Self {
        Self(name)
    }

    /// The family's name.
    #[must_use]
    pub const fn name(self) -> &'static str {
        self.0
    }
}

impl fmt::Display for OutFamily {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0)
    }
}

/// One actor's calculated results.
///
/// Stages write it only through [`StageCtx::set_stat`](crate::StageCtx::set_stat), which checks
/// the stage's declared families.
#[derive(Debug, Default, PartialEq)]
pub struct StatStore {
    values: BudgetedMap<OutFamily, f64>,
}

impl StatStore {
    /// The value of `stat`, if it has been written.
    #[must_use]
    pub fn get(&self, stat: OutFamily) -> Option<f64> {
        self.values.get(&stat).copied()
    }

    /// Every written stat and its value, in name order.
    pub fn iter(&self) -> impl Iterator<Item = (OutFamily, f64)> + '_ {
        self.values.iter().map(|(stat, value)| (*stat, *value))
    }

    pub(crate) fn set(
        &mut self,
        stat: OutFamily,
        value: f64,
        budget: &mut RequestBudget,
    ) -> Result<(), BudgetExceeded> {
        self.values.insert(stat, value, budget).map(drop)
    }
}
