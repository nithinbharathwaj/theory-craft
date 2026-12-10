//! Interning tables for mod stat, variable and output names.
//!
//! Each namespace gives its declared names (`outputs.toml`) the ids `0..n` and every other name
//! the next free id when it is first seen. Ids are only compared and hashed, never ordered, so the
//! order in which names are first seen never reaches a result (rust.md, state and determinism).
//! An interned name lives as long as the process.

use std::collections::BTreeMap;
use std::sync::{PoisonError, RwLock};

/// One namespace of names.
pub(crate) struct Names {
    /// The declared names, by id.
    declared: &'static [&'static str],
    /// The id of a declared name.
    find: fn(&str) -> Option<usize>,
    /// The other names seen so far.
    interned: RwLock<Interned>,
}

/// The names of a namespace that are not declared, by id after the declared ones.
struct Interned {
    ids: BTreeMap<&'static str, usize>,
    names: Vec<&'static str>,
}

impl Names {
    /// A namespace whose declared names are `declared`, found by `find`.
    pub(crate) const fn new(
        declared: &'static [&'static str],
        find: fn(&str) -> Option<usize>,
    ) -> Self {
        Self {
            declared,
            find,
            interned: RwLock::new(Interned {
                ids: BTreeMap::new(),
                names: Vec::new(),
            }),
        }
    }

    /// The id of `name`, interning it if it is new.
    pub(crate) fn id(&self, name: &str) -> usize {
        if let Some(id) = (self.find)(name) {
            return id;
        }
        let offset = self.declared.len();
        let known = self.read().ids.get(name).copied();
        if let Some(id) = known {
            return offset + id;
        }
        let mut interned = self
            .interned
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        if let Some(id) = interned.ids.get(name) {
            return offset + id;
        }
        let name: &'static str = Box::leak(name.into());
        let id = interned.names.len();
        interned.names.push(name);
        interned.ids.insert(name, id);
        offset + id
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

    static DECLARED: [&str; 2] = ["Life", "Mana"];

    fn find(name: &str) -> Option<usize> {
        DECLARED.iter().position(|declared| *declared == name)
    }

    #[test]
    fn declared_names_keep_their_ids_and_others_get_the_next_ones() {
        let names = Names::new(&DECLARED, find);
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
        let names = Names::new(&DECLARED, find);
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
}
