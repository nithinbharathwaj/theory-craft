#![no_main]

use libfuzzer_sys::fuzz_target;
use tc_core::RequestBudget;
use tc_core::budget::{BudgetLimits, Counter};
use tc_luapat::{LuaPatterns, PatternMatcher, Search};

// The first byte picks the search (bit 0) and the start offset (the other bits); the rest is
// the pattern, then a 0xff byte, then the subject. The step limit keeps each input well under the
// timeout while still letting deep and backtracking patterns run into the depth limit.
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
    let _ = LuaPatterns.find(subject, pattern, usize::from(control >> 1), search, budget);
});
