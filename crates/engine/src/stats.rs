//! Typed calculation results, per actor.

use tc_core::budget::{BudgetExceeded, BudgetedMap, RequestBudget};
use tc_core::stats::OutStat;

/// One actor's calculated results.
///
/// Stages write it only through [`StageCtx::set_stat`](crate::StageCtx::set_stat), which checks
/// the stat's family against the stage's declared families.
#[derive(Debug, Default, PartialEq)]
pub struct StatStore {
    values: BudgetedMap<OutStat, f64>,
}

impl StatStore {
    /// The value of `stat`, if it has been written.
    #[must_use]
    pub fn get(&self, stat: OutStat) -> Option<f64> {
        self.values.get(&stat).copied()
    }

    /// Every written stat and its value, in [`OutStat`] declaration order.
    pub fn iter(&self) -> impl Iterator<Item = (OutStat, f64)> + '_ {
        self.values.iter().map(|(stat, value)| (*stat, *value))
    }

    pub(crate) fn set(
        &mut self,
        stat: OutStat,
        value: f64,
        budget: &mut RequestBudget,
    ) -> Result<(), BudgetExceeded> {
        self.values.insert(stat, value, budget).map(drop)
    }
}
