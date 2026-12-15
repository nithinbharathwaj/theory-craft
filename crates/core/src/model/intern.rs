//! Interning tables for mod stat, variable and output names.
//!
//! Each namespace gives its declared names (`outputs.toml`) the ids `0..n` and every other name
//! the next free id when it is first seen. Ids are only compared and hashed, never ordered, so the
//! order in which names are first seen never reaches a result (rust.md, state and determinism).
//! An interned name lives as long as the process.
//!
//! [`Names::intern`] is the path for names built from untrusted text: it charges the name's bytes
//! to the request's budget on every call, whether the name is new or not, so a request's cost
//! never depends on what earlier requests interned. It refuses a new name once the namespace
//! holds [`MAX_NAMES`] names.

use std::collections::BTreeMap;
use std::convert::Infallible;
use std::sync::{PoisonError, RwLock};

use crate::Error;
use crate::budget::RequestBudget;

/// The most names, declared ones included, that [`Names::intern`] lets a namespace hold.
pub(crate) const MAX_NAMES: usize = 1 << 20;

/// One namespace of names.
pub(crate) struct Names {
    /// The declared names, by id.
    declared: &'static [&'static str],
    /// The id of a declared name.
    find: fn(&str) -> Option<usize>,
    /// The other names seen so far.
    interned: RwLock<Interned>,
    /// The most names [`intern`](Self::intern) lets the namespace hold.
    cap: usize,
}

/// The names of a namespace that are not declared, by id after the declared ones.
struct Interned {
    ids: BTreeMap<&'static str, usize>,
    names: Vec<&'static str>,
}

impl Names {
    /// A namespace whose declared names are `declared`, found by `find`, holding at most `cap`
    /// names when interned through [`intern`](Self::intern).
    pub(crate) const fn new(
        declared: &'static [&'static str],
        find: fn(&str) -> Option<usize>,
        cap: usize,
    ) -> Self {
        Self {
            declared,
            find,
            interned: RwLock::new(Interned {
                ids: BTreeMap::new(),
                names: Vec::new(),
            }),
            cap,
        }
    }

    /// The id of `name`, interning it if it is new, without a cap or a charge.
    pub(crate) fn id(&self, name: &str) -> usize {
        let Ok(id) = self.find_or_insert(name, |_| Ok::<(), Infallible>(()));
        id
    }

    /// The id of `name`, interning it if it is new, after charging its bytes to `budget`.
    ///
    /// # Errors
    ///
    /// [`Error::BudgetExceeded`] when the bytes do not fit the budget, and [`Error::InternFull`]
    /// when `name` is new and the namespace already holds its cap of names.
    pub(crate) fn intern(&self, name: &str, budget: &mut RequestBudget) -> Result<usize, Error> {
        budget.reserve_bytes(name.len())?;
        self.find_or_insert(name, |count| {
            if count < self.cap {
                Ok(())
            } else {
                Err(Error::InternFull)
            }
        })
    }

    /// The id of `name`, interning it if it is new and `admit` accepts the namespace's count of
    /// names.
    fn find_or_insert<E>(
        &self,
        name: &str,
        admit: impl FnOnce(usize) -> Result<(), E>,
    ) -> Result<usize, E> {
        if let Some(id) = (self.find)(name) {
            return Ok(id);
        }
        let offset = self.declared.len();
        let known = self.read().ids.get(name).copied();
        if let Some(id) = known {
            return Ok(offset + id);
        }
        let mut interned = self
            .interned
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        if let Some(id) = interned.ids.get(name) {
            return Ok(offset + id);
        }
        let id = interned.names.len();
        admit(offset.saturating_add(id))?;
        let name: &'static str = Box::leak(name.into());
        interned.names.push(name);
        interned.ids.insert(name, id);
        Ok(offset + id)
    }

    /// The name with id `id`.
    pub(crate) fn name(&self, id: usize) -> &'static str {
        if let Some(name) = self.declared.get(id) {
            return name;
        }
        let at = id.saturating_sub(self.declared.len());
        // INVARIANT: every id comes from `id`, which interns the name before returning its id,
        // and interned names are never removed.
        #[allow(clippy::expect_used)]
        self.read()
            .names
            .get(at)
            .copied()
            .expect("every id was handed out by Names::id")
    }

    fn read(&self) -> std::sync::RwLockReadGuard<'_, Interned> {
        self.interned.read().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::budget::{BudgetExceeded, BudgetLimits, Counter};

    static DECLARED: [&str; 2] = ["Life", "Mana"];

    fn find(name: &str) -> Option<usize> {
        DECLARED.iter().position(|declared| *declared == name)
    }

    #[test]
    fn declared_names_keep_their_ids_and_others_get_the_next_ones() {
        let names = Names::new(&DECLARED, find, MAX_NAMES);
        assert_eq!(names.id("Mana"), 1);
        assert_eq!(names.id("Spirit"), 2);
        assert_eq!(names.id("Ward"), 3);
        assert_eq!(names.id("Spirit"), 2);
        assert_eq!(names.id("Life"), 0);
        assert_eq!(
            [0, 1, 2, 3].map(|id| names.name(id)),
            ["Life", "Mana", "Spirit", "Ward"]
        );
    }

    #[test]
    fn interning_from_many_threads_gives_one_id_per_name() {
        let names = Names::new(&DECLARED, find, MAX_NAMES);
        let ids: Vec<Vec<usize>> = std::thread::scope(|scope| {
            let workers: Vec<_> = (0..4)
                .map(|_| scope.spawn(|| (0..50).map(|n| names.id(&format!("n{n}"))).collect()))
                .collect();
            workers
                .into_iter()
                .map(|worker| worker.join().unwrap())
                .collect()
        });
        assert!(ids.windows(2).all(|pair| pair[0] == pair[1]));
        for (n, id) in ids[0].iter().enumerate() {
            assert_eq!(names.name(*id), format!("n{n}"));
        }
    }

    #[test]
    fn intern_charges_the_name_bytes_on_every_call() {
        let names = Names::new(&DECLARED, find, MAX_NAMES);
        let mut budget = RequestBudget::default();
        assert_eq!(names.intern("Spirit", &mut budget).unwrap(), 2);
        assert_eq!(names.intern("Spirit", &mut budget).unwrap(), 2);
        assert_eq!(names.intern("Life", &mut budget).unwrap(), 0);
        assert_eq!(budget.used(Counter::Memory), 6 + 6 + 4);
    }

    #[test]
    fn intern_over_the_memory_budget_fails_and_interns_nothing() {
        let names = Names::new(&DECLARED, find, MAX_NAMES);
        let mut budget = RequestBudget::new(BudgetLimits::default().with(Counter::Memory, 5));
        let err = names.intern("Spirit", &mut budget).unwrap_err();
        assert!(matches!(
            err,
            Error::BudgetExceeded(BudgetExceeded {
                counter: Counter::Memory,
                ..
            })
        ));
        assert_eq!(budget.used(Counter::Memory), 0);
        assert_eq!(names.id("Ward"), 2);
    }

    #[test]
    fn intern_at_the_cap_refuses_new_names_and_still_finds_known_ones() {
        let names = Names::new(&DECLARED, find, 3);
        let mut budget = RequestBudget::default();
        assert_eq!(names.intern("Spirit", &mut budget).unwrap(), 2);
        assert!(matches!(
            names.intern("Ward", &mut budget),
            Err(Error::InternFull)
        ));
        assert_eq!(names.intern("Spirit", &mut budget).unwrap(), 2);
        assert_eq!(names.intern("Mana", &mut budget).unwrap(), 1);
        assert_eq!(budget.used(Counter::Memory), 6 + 4 + 6 + 4);
        assert_eq!(names.id("Ward"), 3);
    }
}
