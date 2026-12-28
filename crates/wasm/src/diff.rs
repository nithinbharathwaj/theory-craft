use tc_core::budget::BudgetedVec;
use tc_core::{ModSource, RequestBudget};
use tc_data::GameData;
use tc_engine::{Calculation, StatDelta};

use crate::{BuildInput, Error, calculate};

/// A candidate build's calculation and how its player output differs from the base's.
#[derive(Debug)]
pub struct Comparison {
    /// The stats that change from the base to the candidate.
    pub deltas: BudgetedVec<StatDelta>,
    /// The candidate's full calculation.
    pub candidate: Calculation,
}

/// The last base build compared against and its calculation, kept so that previews of edits to
/// one build calculate the base once.
#[derive(Debug, Default)]
pub struct BaseCache {
    base: Option<(String, Calculation)>,
}

impl BaseCache {
    /// Calculates the build XML `candidate` in full and compares it with the build XML `base`,
    /// which is calculated only when it differs from the last base. Each calculation has its own
    /// default budget, so the result does not depend on what the cache holds.
    ///
    /// # Errors
    ///
    /// As [`calculate`], for the base first, then for the candidate; a base that fails is not
    /// kept.
    pub fn diff(
        &mut self,
        data: &GameData,
        mods: &dyn ModSource,
        base: &str,
        candidate: &str,
    ) -> Result<Comparison, Error> {
        let calculated = match self.base.take() {
            Some((xml, calculation)) if xml == base => (xml, calculation),
            _ => {
                let budget = &mut RequestBudget::default();
                let calculation = calculate(data, mods, BuildInput::Xml(base), budget)?;
                (base.to_owned(), calculation)
            }
        };
        let (_, base) = self.base.insert(calculated);
        let budget = &mut RequestBudget::default();
        let candidate = calculate(data, mods, BuildInput::Xml(candidate), budget)?;
        let deltas = base.diff(&candidate, budget).map_err(Error::Calc)?;
        Ok(Comparison { deltas, candidate })
    }
}
