//! `analyse` against `find` on random patterns and subjects (native only).

#![cfg(not(target_arch = "wasm32"))]

use proptest::collection::vec;
use proptest::prelude::*;
use proptest::sample::select;
use proptest::test_runner::{Config, RngSeed};
use tc_core::RequestBudget;
use tc_luapat::{LuaPatterns, PatError, PatternMatcher, Search, analyse};

fn config() -> Config {
    Config {
        cases: 4000,
        rng_seed: RngSeed::Fixed(0x1a_9a7),
        failure_persistence: None,
        ..Config::default()
    }
}

/// Patterns built from items, quantifiers, anchors and the fragments of malformed ones.
fn pattern() -> impl Strategy<Value = Vec<u8>> {
    let tokens = select(vec![
        "a", "b", "x", "%a", "%d", "%%", "%(", "%.", "%q", ".", "[ab]", "[^a]", "[%a(]", "(", ")",
        "()", "%1", "%2", "%0", "%b()", "%f[a]", "%f[^a]", "^", "$", "*", "+", "-", "?", "%", "[",
        "%f", "%b", "]", "\0", "[]]", "[^]a]", "[a-]", "[a-c]", "[%a-]", "%bab", "%f[]a]", "%z",
        "%e",
    ]);
    vec(tokens, 0..12).prop_map(|tokens| tokens.concat().into_bytes())
}

fn subject() -> impl Strategy<Value = Vec<u8>> {
    vec(select(b"ab(x)%.^$*-[]?1".to_vec()), 0..24)
}

proptest! {
    #![proptest_config(config())]

    #[test]
    fn analyse_accepted_pattern_never_raises_and_every_match_contains_its_literal(
        pattern in pattern(),
        subject in subject(),
        plain in any::<bool>(),
        from in 0_usize..4,
    ) {
        let search = if plain { Search::Plain } else { Search::Pattern };
        let found = LuaPatterns.find(&subject, &pattern, from, search, &mut RequestBudget::default());
        let Ok(analysis) = analyse(&pattern, search) else {
            return Ok(());
        };
        let found = match found {
            Err(PatError::Budget(_)) => return Ok(()),
            found => found.map_err(|error| {
                TestCaseError::fail(format!("accepted, but find raised {error}"))
            })?,
        };
        if let Some(found) = found {
            let literal = analysis.literal();
            let matched = &subject[found.range];
            prop_assert!(
                literal.is_empty() || matched.windows(literal.len()).any(|w| w == literal),
                "match {:?} lacks literal {:?}",
                String::from_utf8_lossy(matched),
                String::from_utf8_lossy(literal),
            );
        }
    }
}
