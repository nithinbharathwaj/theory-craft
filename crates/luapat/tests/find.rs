//! `string.find` semantics: one case per pattern item, rule and error. The L0 luapat corpus
//! checks the same against PoB at scale.

// Tests may index (docs/standards/rust.md).
#![allow(clippy::indexing_slicing)]

use tc_core::RequestBudget;
use tc_luapat::{Capture, LuaPatterns, PatternMatcher, Search, init_offset};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

/// The result in Lua's terms: `start-end` and the captures (1-based), `nil`, or the error.
fn lua_find(pattern: &str, subject: &str, init: i64, search: Search) -> String {
    let subject = subject.as_bytes();
    let from = init_offset(init, subject.len());
    let budget = &mut RequestBudget::default();
    match LuaPatterns.find(subject, pattern.as_bytes(), from, search, budget) {
        Ok(None) => "nil".to_owned(),
        Ok(Some(found)) => {
            let mut out = format!("{}-{}", found.range.start + 1, found.range.end);
            for capture in found.captures {
                out += &match capture {
                    Capture::Text(range) => {
                        format!(" {:?}", String::from_utf8_lossy(&subject[range]))
                    }
                    Capture::Position(at) => format!(" {}", at + 1),
                };
            }
            out
        }
        Err(error) => error.to_string(),
    }
}

#[test]
fn patterns_match_as_in_lua() {
    let too_many = "()".repeat(33);
    let cases: &[(&str, &str, &str)] = &[
        // classes, upper case for the complement
        ("a.c", "xabcx", "2-4"),
        ("%a+", "12ab3", "3-4"),
        ("%A+", "ab12c", "3-4"),
        ("%c", "a\u{1}", "2-2"),
        ("%d+", "x123y", "2-4"),
        ("%g", "  x", "3-3"),
        ("%l+", "ABcdE", "3-4"),
        ("%p", "ab!", "3-3"),
        ("%s+", "a \t\u{b}b", "2-4"),
        ("%u+", "abCDe", "3-4"),
        ("%w+", "!a1_", "2-3"),
        ("%x+", "zz0aFgz", "3-5"),
        ("%z", "a\0b", "2-2"),
        ("%Z+", "\0ab\0", "2-3"),
        ("%.", "a.b", "2-2"),
        // sets
        ("[abc]+", "xxbcay", "3-5"),
        ("[^abc]+", "abxyc", "3-4"),
        ("[a-c]+", "dabce", "2-4"),
        ("[%d%s]+", "a1 2b", "2-4"),
        ("[]]", "a]b", "2-2"),
        ("[a-]+", "x-a-", "2-4"),
        ("[z-a]", "m", "nil"),
        // repetition
        ("a*", "baaa", "1-0"),
        ("a+", "baaa", "2-4"),
        ("a-b", "aaab", "1-4"),
        ("a?ab", "ab", "1-2"),
        ("(.-)b", "aaabab", r#"1-4 "aaa""#),
        ("(.*)b", "aaabab", r#"1-6 "aaaba""#),
        // anchors
        ("^a", "xa", "nil"),
        ("^x", "xa", "1-1"),
        ("a$", "ab", "nil"),
        ("b$", "ab", "2-2"),
        ("a$b", "a$b", "1-3"),
        // captures and back references
        ("(a)(b)", "xaby", r#"2-3 "a" "b""#),
        ("()a()", "xa", "2-2 2 3"),
        ("(a*)%1", "aaaa", r#"1-4 "aa""#),
        ("(a)%1", "ab", "nil"),
        ("()a%1", "aa", "nil"),
        // %b and %f
        ("%b()", "x(a(b)c)y", "2-8"),
        ("%b()", "x(a(b c", "nil"),
        ("%f[%a]%a+", "THE (quick) fox", "1-3"),
        ("%f[%A]", "abc", "4-3"),
        // no special character: a plain search; a pattern ends at its first NUL
        (")", "a)b", "2-2"),
        ("a.\0b", "xa\0b", "2-3"),
        // errors, raised only when matching reaches them
        ("a%", "a", "malformed pattern (ends with '%')"),
        ("a%", "b", "nil"),
        ("[a", "a", "malformed pattern (missing ']')"),
        ("%fa", "a", "missing '[' after '%f' in pattern"),
        ("%b", "a", "unbalanced pattern"),
        ("%0", "a", "invalid capture index"),
        ("a.)", "abc)", "invalid pattern capture"),
        ("(a", "a", "unfinished capture"),
        (&too_many, "x", "too many captures"),
    ];
    for &(pattern, subject, want) in cases {
        let got = lua_find(pattern, subject, 1, Search::Pattern);
        assert_eq!(got, want, "{pattern:?} in {subject:?}");
    }
}

#[test]
fn plain_searches_and_init_offsets_follow_lua() {
    assert_eq!(lua_find("a.", "xa.", 1, Search::Plain), "2-3");
    assert_eq!(lua_find("", "abc", 1, Search::Plain), "1-0");
    assert_eq!(lua_find("zz", "abc", 1, Search::Plain), "nil");
    assert_eq!(lua_find("l+", "hello", -1, Search::Pattern), "nil");
    assert_eq!(lua_find("l+", "hello", 0, Search::Pattern), "3-4");
    assert_eq!(lua_find("", "hello", 100, Search::Pattern), "6-5");
    assert_eq!(lua_find("^l", "hello", 3, Search::Pattern), "3-3");
}
