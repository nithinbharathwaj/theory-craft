use std::collections::BTreeMap;
use std::mem::size_of;
use std::sync::{Mutex, PoisonError};

use tc_core::budget::Counter;
use tc_core::{ParseResult, RequestBudget};

use crate::driver::parse_line;
use crate::{Error, Rules};

/// The answers of lines parsed before, each with what its cold parse charged, so a request
/// passes or runs out of budget the same way whether the cache holds its lines or not.
///
/// Insert-only: once it holds 2^16 lines or 64 MiB it stops inserting, so it never evicts.
#[derive(Debug)]
pub struct ParseCache {
    caps: Caps,
    entries: Mutex<Entries>,
}

const MAX_LINES: usize = 1 << 16;
const MAX_BYTES: usize = 64 << 20;

#[derive(Clone, Copy, Debug)]
struct Caps {
    lines: usize,
    bytes: usize,
}

#[derive(Debug, Default)]
struct Entries {
    lines: BTreeMap<Box<str>, Cached>,
    bytes: usize,
}

#[derive(Debug)]
struct Cached {
    answer: Option<ParseResult>,
    cost: Box<[(Counter, u64)]>,
}

impl Default for ParseCache {
    fn default() -> Self {
        Self::new()
    }
}

impl ParseCache {
    /// An empty cache.
    #[must_use]
    pub fn new() -> Self {
        Self::with_caps(Caps {
            lines: MAX_LINES,
            bytes: MAX_BYTES,
        })
    }

    fn with_caps(caps: Caps) -> Self {
        Self {
            caps,
            entries: Mutex::default(),
        }
    }

    #[cfg_attr(
        not(any(test, feature = "fuzzing")),
        expect(
            dead_code,
            reason = "RustModParser (design note 0007 §4.1) is the first caller"
        )
    )]
    pub(crate) fn parse(
        &self,
        rules: &Rules,
        line: &str,
        budget: &mut RequestBudget,
    ) -> Result<Option<ParseResult>, Error> {
        if let Some(answer) = self.replay(line, budget)? {
            return Ok(answer);
        }
        let before = Counter::ALL.map(|counter| budget.used(counter));
        let answer = parse_line(rules, line, budget)?;
        let cost = (Counter::ALL.into_iter().zip(before))
            .map(|(counter, before)| (counter, budget.used(counter).saturating_sub(before)))
            .filter(|&(_, charged)| charged > 0)
            .collect();
        self.insert(line, answer.clone(), cost);
        Ok(answer)
    }

    fn replay(
        &self,
        line: &str,
        budget: &mut RequestBudget,
    ) -> Result<Option<Option<ParseResult>>, Error> {
        let entries = self.lock();
        let Some(cached) = entries.lines.get(line) else {
            return Ok(None);
        };
        if let Some(&(counter, _)) =
            (cached.cost.iter()).find(|&&(counter, charged)| budget.remaining(counter) < charged)
        {
            return Err(budget.exceeded(counter).into());
        }
        for &(counter, charged) in &cached.cost {
            budget.charge_iter(counter, usize::try_from(charged).unwrap_or(usize::MAX))?;
        }
        Ok(Some(cached.answer.clone()))
    }

    fn insert(&self, line: &str, answer: Option<ParseResult>, cost: Box<[(Counter, u64)]>) {
        let memory = (cost.iter())
            .find(|&&(counter, _)| counter == Counter::Memory)
            .map_or(0, |&(_, charged)| charged);
        let bytes = (size_of::<Cached>().saturating_add(line.len()))
            .saturating_add(usize::try_from(memory).unwrap_or(usize::MAX));
        let mut entries = self.lock();
        let total = entries.bytes.saturating_add(bytes);
        if entries.lines.len() >= self.caps.lines
            || total > self.caps.bytes
            || entries.lines.contains_key(line)
        {
            return;
        }
        entries.lines.insert(line.into(), Cached { answer, cost });
        entries.bytes = total;
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Entries> {
        self.entries.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use tc_core::budget::BudgetLimits;
    use tc_luapat::Search;

    use super::*;
    use crate::handlers::Bound;
    use crate::testing::{fragment, rules, table};

    fn used(budget: &RequestBudget) -> Vec<u64> {
        Counter::ALL.map(|counter| budget.used(counter)).to_vec()
    }

    fn cached_lines(cache: &ParseCache) -> Vec<Box<str>> {
        cache.lock().lines.keys().cloned().collect()
    }

    const LINE: &str = "10% increased Fire Damage";

    #[test]
    fn parse_hit_answers_and_charges_as_the_cold_parse_did() {
        let (rules, cache) = (rules(), ParseCache::new());
        let cold = &mut RequestBudget::default();
        let want = parse_line(&rules, LINE, cold).unwrap();
        for _ in 0..2 {
            let warm = &mut RequestBudget::default();
            assert_eq!(cache.parse(&rules, LINE, warm).unwrap(), want);
            assert_eq!(used(warm), used(cold));
        }
        assert_eq!(cached_lines(&cache), [Box::from(LINE)]);
    }

    #[test]
    fn parse_caches_a_line_without_an_answer() {
        let (mut rules, cache) = (rules(), ParseCache::new());
        rules.pre_flags = table(vec![("^.", Bound::Static(fragment(0)))], Search::Pattern);
        let cold = &mut RequestBudget::default();
        assert_eq!(parse_line(&rules, "Éx", cold).unwrap(), None);
        for _ in 0..2 {
            let warm = &mut RequestBudget::default();
            assert_eq!(cache.parse(&rules, "Éx", warm).unwrap(), None);
            assert_eq!(used(warm), used(cold));
        }
        assert_eq!(cached_lines(&cache), [Box::from("Éx")]);
    }

    #[test]
    fn parse_hit_over_the_budget_charges_nothing_and_fails() {
        let (rules, cache) = (rules(), ParseCache::new());
        let cold = &mut RequestBudget::default();
        cache.parse(&rules, LINE, cold).unwrap();
        for counter in [Counter::Iterations, Counter::Memory] {
            let limits = BudgetLimits::default().with(counter, cold.used(counter) - 1);
            let budget = &mut RequestBudget::new(limits);
            budget.enter_stage("parse");
            let got = cache.parse(&rules, LINE, budget);
            assert!(
                matches!(&got, Err(Error::Budget(e)) if e.counter == counter && e.stage == "parse"),
                "{counter}: {got:?}"
            );
            assert_eq!(used(budget), used(&RequestBudget::default()));
        }
    }

    #[test]
    fn parse_cold_over_the_budget_caches_nothing() {
        let (rules, cache) = (rules(), ParseCache::new());
        let limits = BudgetLimits::default().with(Counter::Iterations, 3);
        let got = cache.parse(&rules, LINE, &mut RequestBudget::new(limits));
        assert!(matches!(got, Err(Error::Budget(_))), "{got:?}");
        assert!(cached_lines(&cache).is_empty());
    }

    #[test]
    fn parse_full_cache_stops_inserting_and_keeps_its_lines() {
        let rules = rules();
        let cache = ParseCache::with_caps(Caps {
            lines: 1,
            bytes: MAX_BYTES,
        });
        let budget = &mut RequestBudget::default();
        for line in ["a", "b", "a"] {
            cache.parse(&rules, line, budget).unwrap();
        }
        assert_eq!(cached_lines(&cache), [Box::from("a")]);
    }

    fn entry_bytes(rules: &Rules, line: &str) -> usize {
        let cold = &mut RequestBudget::default();
        parse_line(rules, line, cold).unwrap();
        let memory = usize::try_from(cold.used(Counter::Memory)).unwrap();
        size_of::<Cached>() + line.len() + memory
    }

    #[test]
    fn parse_line_over_the_byte_cap_is_not_cached_and_later_smaller_ones_are() {
        let rules = rules();
        let (long, short) = ("Fire Damage Fire Damage", "x");
        let cap = entry_bytes(&rules, LINE) + entry_bytes(&rules, short);
        assert!(entry_bytes(&rules, long) > entry_bytes(&rules, short));
        let cache = ParseCache::with_caps(Caps {
            lines: MAX_LINES,
            bytes: cap,
        });
        let budget = &mut RequestBudget::default();
        for line in [LINE, long, short, "y"] {
            cache.parse(&rules, line, budget).unwrap();
        }
        assert_eq!(cached_lines(&cache), [Box::from(LINE), Box::from(short)]);
    }

    #[test]
    fn parse_poisoned_cache_still_answers() {
        let (rules, cache) = (rules(), ParseCache::new());
        let poison = std::panic::catch_unwind(|| {
            let _guard = cache.entries.lock().unwrap();
            std::panic::resume_unwind(Box::new("poison"));
        });
        assert!(poison.is_err());
        let budget = &mut RequestBudget::default();
        let want = parse_line(&rules, LINE, &mut RequestBudget::default()).unwrap();
        assert_eq!(cache.parse(&rules, LINE, budget).unwrap(), want);
        assert_eq!(cache.parse(&rules, LINE, budget).unwrap(), want);
    }

    #[cfg(not(target_arch = "wasm32"))]
    mod committed {
        use std::sync::LazyLock;

        use proptest::collection::vec;
        use proptest::prelude::*;
        use proptest::sample::select;
        use proptest::test_runner::{Config, RngSeed};

        use super::*;
        use crate::handlers::GemData;
        use crate::testing::{committed_files, load, oracle_lines};

        static COMMITTED: LazyLock<(Rules, Vec<String>)> = LazyLock::new(|| {
            let files = committed_files();
            let (data, tables) = load(&files);
            let (rules, _) = Rules::compile(tables, GemData::new(&data).unwrap()).unwrap();
            (rules, oracle_lines(&files))
        });

        #[test]
        fn parse_every_committed_oracle_line_warm_charges_as_cold() {
            let (rules, lines) = &*COMMITTED;
            let cache = ParseCache::new();
            let passes: Vec<Vec<u64>> = (0..2)
                .map(|_| {
                    let budget = &mut RequestBudget::default();
                    for line in lines {
                        cache.parse(rules, line, budget).unwrap();
                    }
                    used(budget)
                })
                .collect();
            assert_eq!(passes[0], passes[1]);
            assert_eq!(
                cache.lock().lines.len(),
                (lines.iter())
                    .collect::<std::collections::BTreeSet<_>>()
                    .len()
            );
        }

        /// A budget of default limits, or with one counter lowered so that some parses run out.
        fn limits() -> impl Strategy<Value = BudgetLimits> {
            prop_oneof![
                Just(BudgetLimits::default()),
                (0..8_000_u64).prop_map(|n| BudgetLimits::default().with(Counter::Iterations, n)),
                (0..4_000_u64).prop_map(|n| BudgetLimits::default().with(Counter::Memory, n)),
            ]
        }

        fn line() -> impl Strategy<Value = String> {
            let (_, lines) = &*COMMITTED;
            let noise = ["", " ", "x", "10% increased", "Fire Damage fire damage"];
            prop_oneof![
                4 => select(lines.clone()),
                1 => select(noise.map(String::from).to_vec()),
            ]
        }

        fn config() -> Config {
            Config {
                cases: 1000,
                rng_seed: RngSeed::Fixed(0x07ca_c4e5),
                failure_persistence: None,
                ..Config::default()
            }
        }

        proptest! {
            #![proptest_config(config())]

            #[test]
            fn parse_cached_equals_cold_over_interleaved_repeats(
                steps in vec((line(), limits()), 1..12),
            ) {
                let (rules, _) = &*COMMITTED;
                let cache = ParseCache::new();
                let steps = steps.iter().chain(&steps);
                for (line, limits) in steps {
                    let cold = &mut RequestBudget::new(*limits);
                    let warm = &mut RequestBudget::new(*limits);
                    match (parse_line(rules, line, cold), cache.parse(rules, line, warm)) {
                        (Ok(want), Ok(got)) => {
                            prop_assert_eq!(got, want, "{}", line);
                            prop_assert_eq!(used(warm), used(cold), "{}", line);
                        }
                        (Err(Error::Budget(_)), Err(Error::Budget(_))) => {}
                        (want, got) => prop_assert!(false, "{line}: {want:?} != {got:?}"),
                    }
                }
            }
        }
    }
}
