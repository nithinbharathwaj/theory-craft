// Behaviour reference: Modules/Build.lua buildMode:CompareStatList @ 868135ae

use tc_core::RequestBudget;
use tc_core::budget::{BudgetExceeded, BudgetedVec};
use tc_core::stats::OutStat;

use crate::{ActorRef, CalcError, Calculation, StatStore};

const THRESHOLD: f64 = 0.001;

/// A number of the player's output that differs between two calculations.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StatDelta {
    /// The stat.
    pub stat: OutStat,
    /// Its value in the base calculation, 0 when the base does not write it.
    pub base: f64,
    /// Its value in the compared calculation, 0 when that does not write it.
    pub compare: f64,
}

impl Calculation {
    /// Every number of the player's output that changes by more than 0.001 from `self` to
    /// `compare`, in [`OutStat`] declaration order. A stat one side does not write counts as 0
    /// there.
    ///
    /// # Errors
    ///
    /// [`CalcError::BudgetExceeded`] when the list does not fit the memory budget.
    pub fn diff(
        &self,
        compare: &Self,
        budget: &mut RequestBudget,
    ) -> Result<BudgetedVec<StatDelta>, CalcError> {
        let base = self.state().stats(ActorRef::Player)?;
        let compare = compare.state().stats(ActorRef::Player)?;
        Ok(deltas(base, compare, budget)?)
    }
}

fn deltas(
    base: &StatStore,
    compare: &StatStore,
    budget: &mut RequestBudget,
) -> Result<BudgetedVec<StatDelta>, BudgetExceeded> {
    let mut deltas = BudgetedVec::new();
    for stat in OutStat::ALL {
        let (before, after) = (base.get(stat), compare.get(stat));
        if before.is_none() && after.is_none() {
            continue;
        }
        let (before, after) = (before.unwrap_or(0.0), after.unwrap_or(0.0));
        if (after - before).abs() > THRESHOLD {
            let delta = StatDelta {
                stat,
                base: before,
                compare: after,
            };
            deltas.push(delta, budget)?;
        }
    }
    Ok(deltas)
}

#[cfg(test)]
mod tests {
    use tc_core::budget::{BudgetLimits, Counter};

    use super::*;

    fn store(values: &[(OutStat, f64)]) -> StatStore {
        let mut store = StatStore::default();
        for &(stat, value) in values {
            store
                .set(stat, value, &mut RequestBudget::default())
                .unwrap();
        }
        store
    }

    fn diff(base: &[(OutStat, f64)], compare: &[(OutStat, f64)]) -> Vec<StatDelta> {
        deltas(&store(base), &store(compare), &mut RequestBudget::default())
            .unwrap()
            .iter()
            .copied()
            .collect()
    }

    fn delta(stat: OutStat, base: f64, compare: f64) -> StatDelta {
        StatDelta {
            stat,
            base,
            compare,
        }
    }

    #[test]
    fn diff_lists_changed_stats_in_declaration_order() {
        let base = [
            (OutStat::Life, 65.0),
            (OutStat::Str, 7.0),
            (OutStat::Mana, 67.0),
        ];
        let compare = [
            (OutStat::Life, 77.0),
            (OutStat::Str, 17.0),
            (OutStat::Mana, 67.0),
        ];
        assert_eq!(
            diff(&base, &compare),
            [
                delta(OutStat::Str, 7.0, 17.0),
                delta(OutStat::Life, 65.0, 77.0)
            ]
        );
    }

    #[test]
    fn diff_counts_a_stat_written_on_one_side_only_as_zero_on_the_other() {
        assert_eq!(
            diff(&[(OutStat::Life, 65.0)], &[(OutStat::Mana, -4.0)]),
            [
                delta(OutStat::Life, 65.0, 0.0),
                delta(OutStat::Mana, 0.0, -4.0)
            ]
        );
        assert_eq!(diff(&[(OutStat::Life, 0.0)], &[]), []);
    }

    #[test]
    fn diff_ignores_changes_of_at_most_a_thousandth_either_way() {
        let base = [
            (OutStat::Life, 1.0),
            (OutStat::Mana, 1.0),
            (OutStat::Str, 1.0),
        ];
        let compare = [
            (OutStat::Life, 1.0005),
            (OutStat::Mana, 0.9995),
            (OutStat::Str, 1.0015),
        ];
        assert_eq!(diff(&base, &compare), [delta(OutStat::Str, 1.0, 1.0015)]);
    }

    #[test]
    fn diff_ignores_a_change_that_is_not_a_number() {
        let base = [(OutStat::Life, f64::NAN), (OutStat::Mana, f64::INFINITY)];
        let compare = [(OutStat::Life, 5.0), (OutStat::Mana, f64::INFINITY)];
        assert_eq!(diff(&base, &compare), []);
    }

    #[test]
    fn diff_reserves_its_list_from_the_budget() {
        let mut none = RequestBudget::new(BudgetLimits::default().with(Counter::Memory, 0));
        let result = deltas(
            &store(&[(OutStat::Life, 1.0)]),
            &store(&[(OutStat::Life, 2.0)]),
            &mut none,
        );
        assert_eq!(result.unwrap_err(), none.exceeded(Counter::Memory));
    }
}
