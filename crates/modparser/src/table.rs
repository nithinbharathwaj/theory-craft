// Behaviour reference: Modules/ModParser.lua scan (the patterns lineLower:find can match) @ 868135ae

use std::collections::BTreeMap;

use aho_corasick::{AhoCorasick, MatchKind};
use tc_core::RequestBudget;
use tc_core::budget::Counter;
use tc_luapat::{Search, analyse};

use crate::Error;

/// One parser table ready to scan: its entries in key order and a prefilter that finds, for a
/// line, every pattern that could match it.
///
/// A pattern matches only lines that contain its literal (`tc_luapat::analyse`). The automaton
/// holds each distinct literal once and reports every occurrence, overlapping and nested ones
/// included; a pattern without a literal is a candidate for every line.
#[derive(Debug)]
pub(crate) struct CompiledTable<V> {
    entries: Box<[(Box<str>, V)]>,
    search: Search,
    automaton: AhoCorasick,
    patterns_by_literal: Box<[Box<[usize]>]>,
    always: IndexSet,
}

impl<V> CompiledTable<V> {
    /// Analyses every pattern and builds the prefilter. `search` is how `scan` reads the keys:
    /// [`Search::Plain`] for the tables PoB scans plain.
    pub(crate) fn new(entries: BTreeMap<Box<str>, V>, search: Search) -> Result<Self, Error> {
        let entries: Box<[_]> = entries.into_iter().collect();
        let mut always = IndexSet::new(entries.len());
        let mut by_literal = BTreeMap::<Vec<u8>, Vec<usize>>::new();
        for (index, (pattern, _)) in entries.iter().enumerate() {
            let analysis =
                analyse(pattern.as_bytes(), search).map_err(|source| Error::Pattern {
                    pattern: pattern.clone(),
                    source,
                })?;
            match analysis.literal() {
                [] => {
                    always.insert(index);
                }
                literal => by_literal.entry(literal.to_vec()).or_default().push(index),
            }
        }
        let automaton = AhoCorasick::builder()
            .match_kind(MatchKind::Standard)
            .build(by_literal.keys())
            .map_err(Error::Prefilter)?;
        let patterns_by_literal = by_literal
            .into_values()
            .map(Vec::into_boxed_slice)
            .collect();
        Ok(Self {
            entries,
            search,
            automaton,
            patterns_by_literal,
            always,
        })
    }

    /// How `scan` reads this table's patterns.
    pub(crate) fn search(&self) -> Search {
        self.search
    }

    /// The pattern and value at `index` in key order.
    pub(crate) fn entry(&self, index: usize) -> Option<(&str, &V)> {
        self.entries
            .get(index)
            .map(|(pattern, value)| (&**pattern, value))
    }

    /// The pattern equal to `key` byte for byte, and its value, as a Lua table lookup by key.
    pub(crate) fn get(&self, key: &[u8]) -> Option<(&str, &V)> {
        let index = (self.entries)
            .binary_search_by(|(pattern, _)| pattern.as_bytes().cmp(key))
            .ok()?;
        self.entry(index)
    }

    /// The indexes of the patterns that could match `lowered`. Charges [`Counter::Iterations`]
    /// for the automaton pass (the line's length) and one per literal occurrence it reports.
    pub(crate) fn candidates(
        &self,
        lowered: &[u8],
        budget: &mut RequestBudget,
    ) -> Result<IndexSet, Error> {
        budget.charge_iter(Counter::Iterations, lowered.len())?;
        let mut candidates = self.always.clone();
        let mut seen = IndexSet::new(self.patterns_by_literal.len());
        let occurrences = self
            .automaton
            .try_find_overlapping_iter(lowered)
            .map_err(Error::PrefilterSearch)?;
        for occurrence in occurrences {
            budget.charge_iter(Counter::Iterations, 1)?;
            let literal = occurrence.pattern().as_usize();
            if seen.insert(literal) {
                let patterns = self.patterns_by_literal.get(literal).into_iter().flatten();
                for &pattern in patterns {
                    candidates.insert(pattern);
                }
            }
        }
        Ok(candidates)
    }
}

/// A set of indexes below a fixed bound, read in ascending order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct IndexSet {
    words: Vec<u64>,
}

impl IndexSet {
    fn new(bound: usize) -> Self {
        Self {
            words: vec![0; bound.div_ceil(64)],
        }
    }

    /// Adds `index` and returns whether it was absent; an index past the bound is ignored.
    fn insert(&mut self, index: usize) -> bool {
        let Some(word) = self.words.get_mut(index / 64) else {
            return false;
        };
        let bit = 1_u64 << (index % 64);
        let absent = *word & bit == 0;
        *word |= bit;
        absent
    }

    /// The indexes in ascending order.
    pub(crate) fn iter(&self) -> impl Iterator<Item = usize> + '_ {
        self.words
            .iter()
            .enumerate()
            .filter(|&(_, &word)| word != 0)
            .flat_map(|(at, &word)| {
                (0..64)
                    .filter(move |bit| (word >> bit) & 1 == 1)
                    .map(move |bit| at * 64 + bit)
            })
    }
}

#[cfg(test)]
mod tests {
    use tc_core::budget::BudgetLimits;
    use tc_luapat::PatError;

    use super::*;

    fn table(patterns: &[&str], search: Search) -> CompiledTable<()> {
        let entries = patterns.iter().map(|&p| (Box::from(p), ())).collect();
        CompiledTable::new(entries, search).unwrap()
    }

    fn candidates<'t>(table: &'t CompiledTable<()>, line: &str) -> Vec<&'t str> {
        let found = table.candidates(line.as_bytes(), &mut RequestBudget::default());
        found
            .unwrap()
            .iter()
            .map(|index| table.entry(index).unwrap().0)
            .collect()
    }

    #[test]
    fn candidates_report_overlapping_and_nested_literals() {
        let table = table(
            &[
                "damage",
                "fire",
                "fire damage",
                "re da",
                "^(%d+)%% increased fire",
            ],
            Search::Pattern,
        );
        assert_eq!(
            candidates(&table, "10% increased fire damage"),
            [
                "^(%d+)%% increased fire",
                "damage",
                "fire",
                "fire damage",
                "re da"
            ]
        );
        assert_eq!(candidates(&table, "fire da"), ["fire", "re da"]);
    }

    #[test]
    fn candidates_share_one_literal_between_patterns_in_key_order() {
        let table = table(&["(%d+)fire", "fire", "fire(%d+)", "cold"], Search::Pattern);
        assert_eq!(
            candidates(&table, "fire"),
            ["(%d+)fire", "fire", "fire(%d+)"]
        );
    }

    #[test]
    fn candidates_always_include_patterns_without_a_literal() {
        let table = table(&["%d+", "", "a*b?", "cold"], Search::Pattern);
        assert_eq!(candidates(&table, "fire"), ["", "%d+", "a*b?"]);
    }

    #[test]
    fn candidates_of_a_plain_table_need_the_whole_key() {
        let table = table(&["fire%", "(fire)"], Search::Plain);
        assert_eq!(candidates(&table, "fire"), Vec::<&str>::new());
        assert_eq!(candidates(&table, "(fire)%"), ["(fire)"]);
    }

    #[test]
    fn candidates_of_an_uppercase_literal_never_include_it_on_a_lowered_line() {
        let table = table(&["Fire"], Search::Pattern);
        assert_eq!(candidates(&table, "fire"), Vec::<&str>::new());
    }

    #[test]
    fn candidates_charge_the_line_length_and_each_literal_occurrence() {
        let table = table(&["aa", "a", "b"], Search::Pattern);
        let mut budget = RequestBudget::default();
        table.candidates(b"aaa", &mut budget).unwrap();
        assert_eq!(budget.used(Counter::Iterations), 3 + 5);
    }

    #[test]
    fn candidates_over_the_iteration_limit_fail() {
        let table = table(&["a"], Search::Pattern);
        let limits = BudgetLimits::default().with(Counter::Iterations, 4);
        let found = table.candidates(b"aaa", &mut RequestBudget::new(limits));
        assert!(
            matches!(found, Err(Error::Budget(exceeded)) if exceeded.counter == Counter::Iterations)
        );
    }

    #[test]
    fn new_rejects_a_pattern_matching_could_raise() {
        let entries = [(Box::from("ok"), ()), (Box::from("(%d+"), ())].into();
        let error = CompiledTable::new(entries, Search::Pattern).unwrap_err();
        assert!(matches!(
            error,
            Error::Pattern { pattern, source: PatError::UnfinishedCapture } if &*pattern == "(%d+"
        ));
    }

    #[test]
    fn index_set_reads_ascending_across_words_and_ignores_out_of_bound() {
        let mut set = IndexSet::new(130);
        for index in [129, 0, 64, 63, 200] {
            set.insert(index);
        }
        assert!(!set.insert(64));
        assert_eq!(set.iter().collect::<Vec<_>>(), [0, 63, 64, 129]);
    }
}
