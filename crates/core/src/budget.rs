//! The per-request budget (ADR-0001 §6).

mod containers;

pub use containers::{BudgetedMap, BudgetedVec, reserve_btree_entry, reserve_map, reserve_vec};

/// What a [`RequestBudget`] meters.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum Counter {
    /// Steps of an engine schedule.
    #[error("schedule steps")]
    ScheduleSteps,
    /// ModDb queries.
    #[error("mod evaluations")]
    ModEvals,
    /// Iterations of input-dependent loops inside setup and stages.
    #[error("iterations")]
    Iterations,
    /// Bytes reserved before a container grows.
    #[error("memory")]
    Memory,
    /// Bytes a build code inflates to.
    #[error("inflated bytes")]
    InflateBytes,
    /// Tags and CDATA sections read from build XML.
    #[error("XML nodes")]
    XmlNodes,
    /// Mod lines a `ModSource` answers.
    #[error("parsed lines")]
    ParsedLines,
}

impl Counter {
    /// Every counter.
    pub const ALL: [Self; 7] = [
        Self::ScheduleSteps,
        Self::ModEvals,
        Self::Iterations,
        Self::Memory,
        Self::InflateBytes,
        Self::XmlNodes,
        Self::ParsedLines,
    ];
}

/// One `u64` per [`Counter`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct PerCounter {
    schedule_steps: u64,
    mod_evals: u64,
    iterations: u64,
    memory: u64,
    inflate_bytes: u64,
    xml_nodes: u64,
    parsed_lines: u64,
}

impl PerCounter {
    const fn splat(value: u64) -> Self {
        Self {
            schedule_steps: value,
            mod_evals: value,
            iterations: value,
            memory: value,
            inflate_bytes: value,
            xml_nodes: value,
            parsed_lines: value,
        }
    }

    fn get(&self, counter: Counter) -> u64 {
        match counter {
            Counter::ScheduleSteps => self.schedule_steps,
            Counter::ModEvals => self.mod_evals,
            Counter::Iterations => self.iterations,
            Counter::Memory => self.memory,
            Counter::InflateBytes => self.inflate_bytes,
            Counter::XmlNodes => self.xml_nodes,
            Counter::ParsedLines => self.parsed_lines,
        }
    }

    fn get_mut(&mut self, counter: Counter) -> &mut u64 {
        match counter {
            Counter::ScheduleSteps => &mut self.schedule_steps,
            Counter::ModEvals => &mut self.mod_evals,
            Counter::Iterations => &mut self.iterations,
            Counter::Memory => &mut self.memory,
            Counter::InflateBytes => &mut self.inflate_bytes,
            Counter::XmlNodes => &mut self.xml_nodes,
            Counter::ParsedLines => &mut self.parsed_lines,
        }
    }
}

/// The most a request may use of each [`Counter`].
///
/// The default limits are at least ten times what any M1 fixture uses of each counter (PLAN
/// M1-28): 2^20 schedule steps, 2^26 mod evaluations and iterations, 256 MiB of memory, 16 MiB
/// inflated, 2^20 XML nodes and 2^16 parsed lines. Memory stays well below what a browser tab
/// can grow a WASM heap to, since WASM memory never shrinks. The inflate limit equals
/// `tc-build`'s per-code cap, which is checked first, so it binds only across several inputs or
/// when a caller lowers it.
///
/// ```
/// use tc_core::budget::{BudgetLimits, Counter};
///
/// let limits = BudgetLimits::default().with(Counter::Memory, 1 << 20);
/// assert_eq!(limits.limit(Counter::Memory), 1 << 20);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BudgetLimits(PerCounter);

impl BudgetLimits {
    /// Limits of zero for every counter, from which [`with`](Self::with) allows only the counters
    /// a caller names.
    #[must_use]
    pub const fn zero() -> Self {
        Self(PerCounter::splat(0))
    }

    /// The same limits with `counter` limited to `limit`.
    #[must_use]
    pub fn with(mut self, counter: Counter, limit: u64) -> Self {
        *self.0.get_mut(counter) = limit;
        self
    }

    /// The limit of `counter`.
    #[must_use]
    pub fn limit(&self, counter: Counter) -> u64 {
        self.0.get(counter)
    }
}

impl Default for BudgetLimits {
    fn default() -> Self {
        Self(PerCounter {
            schedule_steps: 1 << 20,
            mod_evals: 1 << 26,
            iterations: 1 << 26,
            memory: 1 << 28,
            inflate_bytes: 1 << 24,
            xml_nodes: 1 << 20,
            parsed_lines: 1 << 16,
        })
    }
}

/// The name [`RequestBudget`] reports while no stage is running.
pub const REQUEST_STAGE: &str = "request";

/// The work and memory budget of one request.
///
/// Each request owns one budget and threads it through import, parsing, setup, the schedule and
/// projection. Work is charged before a loop starts ([`charge_iter`](Self::charge_iter)) and
/// memory before a container grows ([`reserve_bytes`](Self::reserve_bytes)), so exhaustion stops
/// the request before the work or growth happens. Reservations are never given back, which bounds
/// the peak from above.
///
/// ```
/// use tc_core::budget::{BudgetLimits, Counter, RequestBudget};
///
/// let mut budget = RequestBudget::new(BudgetLimits::default().with(Counter::Iterations, 10));
/// budget.enter_stage("setup.tree");
/// assert!(budget.charge_iter(Counter::Iterations, 10).is_ok());
/// let exceeded = budget.charge_iter(Counter::Iterations, 1).unwrap_err();
/// assert_eq!((exceeded.stage, exceeded.counter), ("setup.tree", Counter::Iterations));
/// ```
///
/// A budget is not `Clone`: a copy would let one request spend its limits twice.
#[derive(Debug)]
pub struct RequestBudget {
    limits: BudgetLimits,
    used: PerCounter,
    stage: &'static str,
}

impl RequestBudget {
    /// A budget with nothing used yet.
    #[must_use]
    pub fn new(limits: BudgetLimits) -> Self {
        Self {
            limits,
            used: PerCounter::splat(0),
            stage: REQUEST_STAGE,
        }
    }

    /// Names the stage that is running, for [`BudgetExceeded::stage`], and returns the name it
    /// replaces.
    pub fn enter_stage(&mut self, stage: &'static str) -> &'static str {
        std::mem::replace(&mut self.stage, stage)
    }

    /// The name of the stage that is running, as [`BudgetExceeded::stage`] reports it.
    #[must_use]
    pub fn stage(&self) -> &'static str {
        self.stage
    }

    /// How much of `counter` is left.
    #[must_use]
    pub fn remaining(&self, counter: Counter) -> u64 {
        self.limits
            .limit(counter)
            .saturating_sub(self.used.get(counter))
    }

    /// The error for `counter` running out in the running stage, for metering that checks
    /// [`remaining`](Self::remaining) itself before it charges.
    #[must_use]
    pub fn exceeded(&self, counter: Counter) -> BudgetExceeded {
        BudgetExceeded {
            stage: self.stage,
            counter,
        }
    }

    /// Charges `n` units of `counter`, before a loop of `n` steps starts.
    ///
    /// # Errors
    ///
    /// [`BudgetExceeded`] when the charge would take `counter` over its limit. Nothing is charged
    /// then.
    pub fn charge_iter(&mut self, counter: Counter, n: usize) -> Result<(), BudgetExceeded> {
        let n = u64::try_from(n).unwrap_or(u64::MAX);
        let used = self.used.get_mut(counter);
        match used.checked_add(n) {
            Some(total) if total <= self.limits.limit(counter) => {
                *used = total;
                Ok(())
            }
            _ => Err(self.exceeded(counter)),
        }
    }

    /// Reserves `bytes` of memory, before a container grows by them.
    ///
    /// # Errors
    ///
    /// [`BudgetExceeded`] with [`Counter::Memory`] when the reservation would exceed the memory
    /// limit. Nothing is reserved then.
    pub fn reserve_bytes(&mut self, bytes: usize) -> Result<(), BudgetExceeded> {
        self.charge_iter(Counter::Memory, bytes)
    }

    /// How much of `counter` has been charged so far.
    #[must_use]
    pub fn used(&self, counter: Counter) -> u64 {
        self.used.get(counter)
    }
}

impl Default for RequestBudget {
    fn default() -> Self {
        Self::new(BudgetLimits::default())
    }
}

/// A request ran out of one of its budget's counters.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("request budget exceeded: {counter} in {stage}")]
pub struct BudgetExceeded {
    /// The stage that was running: an engine stage id, or [`REQUEST_STAGE`] outside every stage.
    pub stage: &'static str,
    /// The counter that ran out.
    pub counter: Counter,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn budget(counter: Counter, limit: u64) -> RequestBudget {
        RequestBudget::new(BudgetLimits::default().with(counter, limit))
    }

    #[test]
    fn charge_iter_up_to_the_limit_succeeds_and_one_more_fails() {
        let mut budget = budget(Counter::ModEvals, 5);
        budget.charge_iter(Counter::ModEvals, 3).unwrap();
        budget.charge_iter(Counter::ModEvals, 2).unwrap();
        let exceeded = budget.charge_iter(Counter::ModEvals, 1).unwrap_err();
        assert_eq!(exceeded.counter, Counter::ModEvals);
        assert_eq!(exceeded.stage, REQUEST_STAGE);
        assert_eq!(budget.used(Counter::ModEvals), 5);
    }

    #[test]
    fn charge_iter_over_the_limit_charges_nothing() {
        let mut budget = budget(Counter::Iterations, 5);
        budget.charge_iter(Counter::Iterations, 6).unwrap_err();
        budget
            .charge_iter(Counter::Iterations, usize::MAX)
            .unwrap_err();
        assert_eq!(budget.used(Counter::Iterations), 0);
        budget.charge_iter(Counter::Iterations, 5).unwrap();
    }

    #[test]
    fn counters_are_charged_separately() {
        let mut budget = budget(Counter::ScheduleSteps, 1);
        budget.charge_iter(Counter::ScheduleSteps, 1).unwrap();
        budget.charge_iter(Counter::ModEvals, 1).unwrap();
        assert_eq!(budget.used(Counter::ModEvals), 1);
        assert_eq!(budget.used(Counter::Iterations), 0);
    }

    #[test]
    fn reserve_bytes_over_the_memory_limit_names_memory_and_the_stage() {
        let mut budget = budget(Counter::Memory, 100);
        assert_eq!(budget.enter_stage("defence.pools"), REQUEST_STAGE);
        budget.reserve_bytes(100).unwrap();
        let exceeded = budget.reserve_bytes(1).unwrap_err();
        let want = BudgetExceeded {
            stage: "defence.pools",
            counter: Counter::Memory,
        };
        assert_eq!(exceeded, want);
    }
}
