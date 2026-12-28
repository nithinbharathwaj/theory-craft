//! Projects an actor's typed results to PoB's output table (docs/design/crosscheck.md §3.4,
//! §5.1). PoB's keys come only from the generated table of `tc_core::stats`.

// Behaviour reference: CalcPerform.lua calcs.perform § the actor outputs (lines 1214-1215);
// Calcs.lua calcs.buildOutput § SkillDPS (line 517) @ 0ed218c5

use tc_core::budget::RequestBudget;
use tc_core::canon::CanonValue;
use tc_core::stats::{OutValue, Projection};

use crate::{CalcError, StatStore};

impl StatStore {
    /// The actor's output as PoB's table, in the nested canon form that
    /// [`canon::encode_flat`](tc_core::canon::encode_flat) writes as the typed paths of
    /// `golden.json`.
    ///
    /// A stat never written is absent, which differs from `0`, `false` or `""`; a hand table or a
    /// `SkillDPS` list that was added but holds nothing is PoB's empty table. Charges the
    /// budget for the `SkillDPS` copy and the table it builds; the copy of the scalars and hand
    /// stats is bounded by the declared stats.
    ///
    /// # Errors
    ///
    /// [`CalcError::BudgetExceeded`].
    pub fn project(&self, budget: &mut RequestBudget) -> Result<CanonValue, CalcError> {
        let mut output = Projection::default();
        let numbers = self
            .iter()
            .map(|(stat, value)| (stat, OutValue::Number(value)));
        let flags = self
            .flags()
            .map(|(stat, value)| (stat, OutValue::Bool(value)));
        let labels = self
            .labels()
            .map(|(stat, value)| (stat, OutValue::Label(value.clone())));
        for (stat, value) in numbers.chain(flags).chain(labels) {
            output.set(stat, value).map_err(projection)?;
        }
        for (hand, table) in self.hands() {
            output.add_hand(hand);
            for (stat, value) in table.iter() {
                let value = OutValue::Number(*value);
                output.set_hand(hand, *stat, value).map_err(projection)?;
            }
        }
        if let Some(entries) = self.skill_dps() {
            output.set_skill_dps(entries, budget).map_err(projection)?;
        }
        output.to_canon(budget).map_err(projection)
    }
}

fn projection(error: tc_core::Error) -> CalcError {
    match error {
        tc_core::Error::BudgetExceeded(exceeded) => CalcError::BudgetExceeded(exceeded),
        error => CalcError::Projection(error),
    }
}
