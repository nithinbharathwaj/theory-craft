//! The depth limit and the request budget, on native and on WASM (Node).

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see `wasm_bindgen_test`
// functions as tests.
#![allow(clippy::unwrap_used, clippy::panic)]

use tc_core::RequestBudget;
use tc_core::budget::{BudgetExceeded, BudgetLimits, Counter, REQUEST_STAGE};
use tc_luapat::{Capture, Found, LuaPatterns, MAX_DEPTH, PatError, PatternMatcher, Search};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

fn find(
    subject: &str,
    pattern: &str,
    search: Search,
    budget: &mut RequestBudget,
) -> Result<Option<Found>, PatError> {
    LuaPatterns.find(subject.as_bytes(), pattern.as_bytes(), 0, search, budget)
}

/// `a?` repeated `n` times against `a` repeated `n`: every item matches and nests one call.
fn optional_chain(n: usize) -> Result<Option<Found>, PatError> {
    let subject = "a".repeat(n);
    find(
        &subject,
        &"a?".repeat(n),
        Search::Pattern,
        &mut RequestBudget::default(),
    )
}

#[test]
fn nesting_up_to_the_depth_limit_matches_and_one_more_is_too_complex() {
    let deepest = MAX_DEPTH - 1;
    let found = optional_chain(deepest).unwrap().unwrap();
    assert_eq!(found.range, 0..deepest);
    assert_eq!(optional_chain(MAX_DEPTH), Err(PatError::TooComplex));
}

#[test]
fn each_find_charges_its_steps_and_one_less_stops_it_before_the_work() {
    let cases = [
        ("adds 3 to 7 fire damage", "(%d+) to (%d+)", Search::Pattern),
        ("x(a(b)c)y", "%b()", Search::Pattern),
        ("15% more", "^(%d+)%% (.-)$", Search::Pattern),
        ("some text", "text", Search::Pattern),
        ("some (text", "(text", Search::Plain),
        ("no match here", "%d+$", Search::Pattern),
    ];
    for (subject, pattern, search) in cases {
        let mut budget = RequestBudget::default();
        let want = find(subject, pattern, search, &mut budget).unwrap();
        let used = budget.used(Counter::Iterations);
        assert!(used > 0, "{pattern}");
        let limits = BudgetLimits::default().with(Counter::Iterations, used);
        let mut exact = RequestBudget::new(limits);
        assert_eq!(find(subject, pattern, search, &mut exact).unwrap(), want);
        let mut short = RequestBudget::new(limits.with(Counter::Iterations, used - 1));
        let exceeded = BudgetExceeded {
            stage: REQUEST_STAGE,
            counter: Counter::Iterations,
        };
        let got = find(subject, pattern, search, &mut short);
        assert_eq!(got, Err(PatError::Budget(exceeded)), "{pattern}");
        assert!(short.used(Counter::Iterations) < used, "{pattern}");
    }
}

#[test]
fn a_backtracking_pattern_stops_at_the_budget() {
    let limits = BudgetLimits::default().with(Counter::Iterations, 100_000);
    let mut budget = RequestBudget::new(limits);
    let pattern = format!("{}b", "a*".repeat(12));
    let got = find(&"a".repeat(40), &pattern, Search::Pattern, &mut budget);
    assert!(matches!(got, Err(PatError::Budget(_))), "{got:?}");
    assert_eq!(budget.used(Counter::Iterations), 100_000);
}

#[test]
fn captures_reserve_memory_before_they_are_returned() {
    let mut budget = RequestBudget::default();
    let found = find("ab", "(a)()", Search::Pattern, &mut budget)
        .unwrap()
        .unwrap();
    assert_eq!(found.captures, [Capture::Text(0..1), Capture::Position(1)]);
    let used = budget.used(Counter::Memory);
    assert!(used > 0);
    let limits = BudgetLimits::default().with(Counter::Memory, used - 1);
    let got = find(
        "ab",
        "(a)()",
        Search::Pattern,
        &mut RequestBudget::new(limits),
    );
    assert!(matches!(
        got,
        Err(PatError::Budget(BudgetExceeded {
            counter: Counter::Memory,
            ..
        }))
    ));
}
