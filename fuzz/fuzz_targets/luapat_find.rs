#![no_main]

use libfuzzer_sys::fuzz_target;
use tc_core::RequestBudget;
use tc_core::budget::{BudgetLimits, Counter};
use tc_luapat::{LuaPatterns, PatError, PatternMatcher, Search, analyse};

// The first byte picks the search (bit 0) and the start offset (the other bits); the rest is
// the pattern, then a 0xff byte, then the subject. The step limit keeps each input well under the
// timeout while still letting deep and backtracking patterns run into the depth limit.
//
// Oracle: a pattern `analyse` accepts makes `find` raise nothing but the budget, and every match
// contains the pattern's literal.
fuzz_target!(|data: &[u8]| {
    let Some((&control, rest)) = data.split_first() else {
        return;
    };
    let mut parts = rest.splitn(2, |&byte| byte == 0xff);
    let pattern = parts.next().unwrap_or_default();
    let subject = parts.next().unwrap_or_default();
    let search = if control & 1 == 1 {
        Search::Plain
    } else {
        Search::Pattern
    };
    let limits = BudgetLimits::default().with(Counter::Iterations, 1 << 20);
    let budget = &mut RequestBudget::new(limits);
    let found = LuaPatterns.find(subject, pattern, usize::from(control >> 1), search, budget);
    let Ok(analysis) = analyse(pattern, search) else {
        return;
    };
    let literal = analysis.literal();
    #[expect(clippy::panic, reason = "a broken oracle is the crash to report")]
    match found {
        Ok(None) | Err(PatError::Budget(_)) => {}
        Ok(Some(found)) => {
            let matched = subject.get(found.range).unwrap_or_default();
            if !literal.is_empty() && !matched.windows(literal.len()).any(|w| w == literal) {
                panic!("match {matched:?} lacks the literal {literal:?}");
            }
        }
        Err(error) => panic!("analyse accepted a pattern find raised {error} on"),
    };
});
