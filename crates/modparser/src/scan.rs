// Behaviour reference: Modules/ModParser.lua scan, parseMod (jewelFuncList) @ 868135ae

use std::cmp::Reverse;
use std::ops::Range;

use tc_core::RequestBudget;
use tc_core::budget::{BudgetExceeded, Counter};
use tc_luapat::{Capture, Found, LuaPatterns, PatternMatcher};

use crate::Error;
use crate::line::LineBuf;
use crate::table::CompiledTable;

/// How many captures `scan` passes on (`cap1` to `cap5`).
const SCAN_CAPTURES: usize = 5;

/// A capture `scan` copied out of the lowered line before cutting the match.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Captured {
    /// The captured bytes of the lowered line.
    Text(Box<[u8]>),
    /// A position capture: the number Lua gives, the 1-based line position.
    Position(usize),
}

/// The entry `scan` chose and what it captured.
#[derive(Debug)]
pub(crate) struct Hit<'t, V> {
    pub(crate) pattern: &'t str,
    pub(crate) value: &'t V,
    pub(crate) captures: Vec<Captured>,
    /// The bytes of the line the match covers.
    pub(crate) span: Range<usize>,
    /// Another candidate tied on start, end and pattern length; PoB picks either one at random.
    #[cfg_attr(
        not(test),
        expect(
            dead_code,
            reason = "the driver reports the chosen pattern and ties (design note 0007 §4.3)"
        )
    )]
    pub(crate) tied: bool,
}

/// PoB's preference: earliest start, then latest end, then longest pattern; lower is better.
type Rank = (usize, Reverse<usize>, Reverse<usize>);

struct Best<'t, V> {
    pattern: &'t str,
    value: &'t V,
    rank: Rank,
    found: Found,
    tied: bool,
}

/// Finds the best match of `table` in `line`, cuts it out and returns the entry with its first
/// five captures, or `None` (the line untouched) when no pattern matches.
pub(crate) fn scan<'t, V>(
    table: &'t CompiledTable<V>,
    line: &mut LineBuf,
    budget: &mut RequestBudget,
) -> Result<Option<Hit<'t, V>>, Error> {
    let hit = select(table, line, budget)?;
    if let Some(hit) = &hit {
        line.cut(hit.span.clone());
    }
    Ok(hit)
}

/// The best match of `table` in `line` with its first five captures, or `None` when no pattern
/// matches; [`scan`] without the cut.
///
/// Candidates are searched in key order and only a strictly better one replaces the best, so on
/// a full tie the lowest pattern bytes win and the hit reports `tied`. Charges
/// [`Counter::Iterations`] for the prefilter and one per candidate before its search; the
/// matcher charges its own steps.
pub(crate) fn select<'t, V>(
    table: &'t CompiledTable<V>,
    line: &LineBuf,
    budget: &mut RequestBudget,
) -> Result<Option<Hit<'t, V>>, Error> {
    let mut best: Option<Best<'t, V>> = None;
    let candidates = table.candidates(line.lowered(), budget)?;
    for (pattern, value) in candidates.iter().filter_map(|index| table.entry(index)) {
        budget.charge_iter(Counter::Iterations, 1)?;
        let Some(found) = find(table, pattern, line.lowered(), budget)? else {
            continue;
        };
        let rank = (
            found.range.start,
            Reverse(found.range.end),
            Reverse(pattern.len()),
        );
        if let Some(best) = &mut best
            && rank >= best.rank
        {
            best.tied |= rank == best.rank;
            continue;
        }
        best = Some(Best {
            pattern,
            value,
            rank,
            found,
            tied: false,
        });
    }
    let Some(best) = best else {
        return Ok(None);
    };
    let captures = best
        .found
        .captures
        .iter()
        .take(SCAN_CAPTURES)
        .map(|capture| copy_capture(capture, line.lowered(), budget))
        .collect::<Result<_, _>>()?;
    Ok(Some(Hit {
        pattern: best.pattern,
        value: best.value,
        captures,
        span: best.found.range,
        tied: best.tied,
    }))
}

/// The patterns of `table` that match `lowered` with at least one capture, as the
/// `jewelFuncList` loop of `parseMod` tests `cap1`, each with its first five captures. It stops
/// at the second: two already leave PoB's choice to `pairs()` order. Charges as [`select`] does.
pub(crate) fn captured<'t, V>(
    table: &'t CompiledTable<V>,
    lowered: &[u8],
    budget: &mut RequestBudget,
) -> Result<Vec<Hit<'t, V>>, Error> {
    let mut hits = Vec::new();
    let candidates = table.candidates(lowered, budget)?;
    for (pattern, value) in candidates.iter().filter_map(|index| table.entry(index)) {
        budget.charge_iter(Counter::Iterations, 1)?;
        let Some(found) = find(table, pattern, lowered, budget)? else {
            continue;
        };
        if found.captures.is_empty() {
            continue;
        }
        let captures = (found.captures.iter().take(SCAN_CAPTURES))
            .map(|capture| copy_capture(capture, lowered, budget))
            .collect::<Result<_, _>>()?;
        hits.push(Hit {
            pattern,
            value,
            captures,
            span: found.range,
            tied: false,
        });
        if hits.len() > 1 {
            break;
        }
    }
    Ok(hits)
}

fn find<V>(
    table: &CompiledTable<V>,
    pattern: &str,
    lowered: &[u8],
    budget: &mut RequestBudget,
) -> Result<Option<Found>, Error> {
    LuaPatterns
        .find(lowered, pattern.as_bytes(), 0, table.search(), budget)
        .map_err(|source| Error::pattern(pattern, source))
}

fn copy_capture(
    capture: &Capture,
    lowered: &[u8],
    budget: &mut RequestBudget,
) -> Result<Captured, BudgetExceeded> {
    Ok(match capture {
        Capture::Text(range) => {
            let text = lowered.get(range.clone()).unwrap_or_default();
            budget.reserve_bytes(text.len())?;
            Captured::Text(text.into())
        }
        Capture::Position(at) => Captured::Position(at + 1),
    })
}

#[cfg(test)]
mod tests {
    use tc_core::budget::BudgetLimits;
    use tc_luapat::Search;

    use super::*;

    fn table(patterns: &[&str], search: Search) -> CompiledTable<usize> {
        let entries = patterns
            .iter()
            .enumerate()
            .map(|(value, &pattern)| (Box::from(pattern), value))
            .collect();
        CompiledTable::new(entries, search).unwrap()
    }

    fn scan_line<'t>(
        table: &'t CompiledTable<usize>,
        text: &str,
    ) -> (Option<Hit<'t, usize>>, LineBuf) {
        let budget = &mut RequestBudget::default();
        let mut line = LineBuf::new(text, budget).unwrap();
        let hit = scan(table, &mut line, budget).unwrap();
        (hit, line)
    }

    fn chosen<'p>(patterns: &[&'p str], text: &str) -> (&'p str, bool) {
        let table = table(patterns, Search::Pattern);
        let hit = scan_line(&table, text).0.unwrap();
        (patterns[*hit.value], hit.tied)
    }

    #[test]
    fn scan_prefers_the_earliest_start() {
        assert_eq!(
            chosen(&["fire damage", "% inc"], "10% increased fire damage"),
            ("% inc", false)
        );
    }

    #[test]
    fn scan_on_equal_start_prefers_the_latest_end() {
        assert_eq!(
            chosen(&["fire", "fire da", "f"], "fire damage"),
            ("fire da", false)
        );
    }

    #[test]
    fn scan_on_equal_span_prefers_the_longest_pattern() {
        assert_eq!(chosen(&["fire", "f%a+e", "fi.e"], "fire"), ("f%a+e", false));
    }

    #[test]
    fn scan_on_a_full_tie_keeps_the_lowest_key_and_reports_it() {
        assert_eq!(chosen(&["fi.e", "f.re", "fir."], "fire"), ("f.re", true));
    }

    #[test]
    fn scan_tie_with_a_replaced_best_is_not_reported() {
        assert_eq!(
            chosen(&["fi.e", "f.re", "fire damage"], "fire damage"),
            ("fire damage", false)
        );
    }

    #[test]
    fn scan_cuts_the_match_from_the_original_and_captures_from_the_lowered_line() {
        let table = table(&["(%d+)%% (%a+) (f)ir()e"], Search::Pattern);
        let (hit, line) = scan_line(&table, "Adds 10% MORE FIRE Damage");
        let hit = hit.unwrap();
        assert_eq!(
            hit.captures,
            [
                Captured::Text(b"10"[..].into()),
                Captured::Text(b"more"[..].into()),
                Captured::Text(b"f"[..].into()),
                Captured::Position(18),
            ]
        );
        assert_eq!(line.original(), b"Adds  Damage");
        assert_eq!(line.lowered(), b"adds  damage");
    }

    #[test]
    fn select_gives_the_span_and_lua_positions_without_cutting() {
        let table = table(&["()fi(re)"], Search::Pattern);
        let budget = &mut RequestBudget::default();
        let line = LineBuf::new("A Fire", budget).unwrap();
        let hit = select(&table, &line, budget).unwrap().unwrap();
        assert_eq!(hit.span, 2..6);
        let re = Captured::Text(b"re"[..].into());
        assert_eq!(hit.captures, [Captured::Position(3), re]);
        assert_eq!(line.original(), b"A Fire");
    }

    #[test]
    fn scan_passes_on_only_the_first_five_captures() {
        let table = table(&["(a)(b)(c)(d)(e)(f)"], Search::Pattern);
        let (hit, line) = scan_line(&table, "abcdef!");
        let captures = hit.unwrap().captures;
        assert_eq!(captures.len(), 5);
        assert_eq!(captures[4], Captured::Text(b"e"[..].into()));
        assert_eq!(line.original(), b"!");
    }

    #[test]
    fn scan_without_a_match_leaves_the_line_unchanged() {
        let table = table(&["cold", "%d+ fire"], Search::Pattern);
        let (hit, line) = scan_line(&table, "Fire Damage");
        assert!(hit.is_none());
        assert_eq!(line.original(), b"Fire Damage");
    }

    #[test]
    fn scan_of_a_plain_table_matches_specials_literally() {
        let table = table(&["fire%", "fire"], Search::Plain);
        let (hit, line) = scan_line(&table, "x Fire% y");
        assert_eq!(hit.unwrap().pattern, "fire%");
        assert_eq!(line.original(), b"x  y");
    }

    #[test]
    fn scan_charges_the_pass_each_occurrence_each_candidate_and_the_matcher() {
        let table = table(&["a", "c"], Search::Plain);
        let budget = &mut RequestBudget::default();
        let mut line = LineBuf::new("ab", budget).unwrap();
        scan(&table, &mut line, budget).unwrap().unwrap();
        // 2 for the pass, 1 occurrence, 1 candidate, 3 for the plain search of "ab".
        assert_eq!(budget.used(Counter::Iterations), 2 + 1 + 1 + 3);
    }

    #[test]
    fn scan_over_the_iteration_limit_fails_with_the_budget() {
        let table = table(&["a"], Search::Plain);
        let limits = BudgetLimits::default().with(Counter::Iterations, 6);
        let budget = &mut RequestBudget::new(limits);
        let mut line = LineBuf::new("ab", budget).unwrap();
        let error = scan(&table, &mut line, budget).unwrap_err();
        assert!(
            matches!(error, Error::Budget(exceeded) if exceeded.counter == Counter::Iterations)
        );
    }

    #[test]
    fn scan_reserves_the_copied_capture_bytes() {
        let table = table(&["(%a+)"], Search::Pattern);
        let budget = &mut RequestBudget::default();
        let mut line = LineBuf::new("fire", budget).unwrap();
        let before = budget.used(Counter::Memory);
        scan(&table, &mut line, budget).unwrap().unwrap();
        let matcher = &mut RequestBudget::default();
        LuaPatterns
            .find(b"fire", b"(%a+)", 0, Search::Pattern, matcher)
            .unwrap();
        let copied = budget.used(Counter::Memory) - before - matcher.used(Counter::Memory);
        assert_eq!(copied, 4);
    }

    #[test]
    fn scan_over_the_memory_limit_for_the_copied_captures_fails_and_keeps_the_line() {
        let table = table(&["(%a+)"], Search::Pattern);
        let fits = &mut RequestBudget::default();
        scan(&table, &mut LineBuf::new("fire", fits).unwrap(), fits).unwrap();
        let limit = fits.used(Counter::Memory) - 1;
        let budget = &mut RequestBudget::new(BudgetLimits::default().with(Counter::Memory, limit));
        let mut line = LineBuf::new("fire", budget).unwrap();
        let error = scan(&table, &mut line, budget).unwrap_err();
        assert!(matches!(error, Error::Budget(exceeded) if exceeded.counter == Counter::Memory));
        assert_eq!(line.original(), b"fire");
    }

    #[cfg(not(target_arch = "wasm32"))]
    mod properties {
        use std::cmp::Reverse;
        use std::collections::BTreeMap;

        use proptest::collection::{btree_set, vec};
        use proptest::prelude::*;
        use proptest::sample::select;
        use proptest::test_runner::{Config, RngSeed};

        use super::*;

        /// What PoB's `scan` returns, computed by searching every pattern of the table.
        #[derive(Debug, PartialEq)]
        struct Reference {
            pattern: String,
            captures: Vec<Captured>,
            original: Vec<u8>,
            tied: bool,
        }

        fn reference(patterns: &[String], search: Search, text: &str) -> Option<Reference> {
            let lowered = text.to_ascii_lowercase();
            let budget = &mut RequestBudget::default();
            let matches: Vec<(&String, Found)> = patterns
                .iter()
                .filter_map(|pattern| {
                    let found =
                        LuaPatterns.find(lowered.as_bytes(), pattern.as_bytes(), 0, search, budget);
                    found.unwrap().map(|found| (pattern, found))
                })
                .collect();
            let rank = |(pattern, found): &(&String, Found)| {
                (
                    found.range.start,
                    Reverse(found.range.end),
                    Reverse(pattern.len()),
                )
            };
            let best = matches.iter().min_by_key(|m| rank(m))?;
            let mut original = text.as_bytes().to_vec();
            original.drain(best.1.range.clone());
            Some(Reference {
                pattern: best.0.clone(),
                captures: best
                    .1
                    .captures
                    .iter()
                    .take(5)
                    .map(|capture| match capture {
                        Capture::Text(range) => {
                            Captured::Text(lowered.as_bytes()[range.clone()].into())
                        }
                        Capture::Position(at) => Captured::Position(*at + 1),
                    })
                    .collect(),
                original,
                tied: matches.iter().filter(|m| rank(m) == rank(best)).count() > 1,
            })
        }

        const WORDS: [&str; 8] = [
            "fire",
            "fire damage",
            "re da",
            "damage",
            "e d",
            "increased",
            "ire",
            "10",
        ];

        fn pattern() -> impl Strategy<Value = String> {
            let pieces = WORDS.iter().copied().chain([
                " ", "(%d+)", "(.-)", "()", "%d+", "%a*", ".", "[fd]", "e?", "^", "$", "%%",
            ]);
            vec(select(pieces.collect::<Vec<_>>()), 1..4).prop_map(|pieces| pieces.concat())
        }

        fn line() -> impl Strategy<Value = String> {
            let pieces = WORDS
                .iter()
                .copied()
                .chain([" ", "%", "Fire", "DAMAGE", "x", "É", "5"]);
            vec(select(pieces.collect::<Vec<_>>()), 0..8).prop_map(|pieces| pieces.concat())
        }

        fn config() -> Config {
            Config {
                cases: 2000,
                rng_seed: RngSeed::Fixed(0x07c_5ca7),
                failure_persistence: None,
                ..Config::default()
            }
        }

        proptest! {
            #![proptest_config(config())]

            #[test]
            fn scan_prefiltered_equals_a_search_of_every_pattern(
                patterns in btree_set(pattern(), 0..10),
                plain in any::<bool>(),
                text in line(),
            ) {
                let search = if plain { Search::Plain } else { Search::Pattern };
                let patterns: Vec<String> = patterns.into_iter().collect();
                let entries: BTreeMap<Box<str>, usize> = patterns
                    .iter()
                    .enumerate()
                    .map(|(index, pattern)| (Box::from(pattern.as_str()), index))
                    .collect();
                let table = CompiledTable::new(entries, search).unwrap();
                let budget = &mut RequestBudget::default();
                let mut line = LineBuf::new(&text, budget).unwrap();
                let got = scan(&table, &mut line, budget).unwrap().map(|hit| Reference {
                    pattern: hit.pattern.to_owned(),
                    captures: hit.captures,
                    original: line.original().to_vec(),
                    tied: hit.tied,
                });
                prop_assert_eq!(got, reference(&patterns, search, &text));
            }
        }
    }
}
