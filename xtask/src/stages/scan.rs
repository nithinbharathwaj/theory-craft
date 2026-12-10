//! The token scan behind `stages scan`: assignments to keys of `output`, and functions that
//! iterate or raw-access a table applied to an output table.

use std::collections::{BTreeMap, BTreeSet};

use tc_core::canon::{CanonKey, TypedPath};

use crate::numerics::lexer::{Kind, Token};

/// Names that hold an output table or a record of one: every alias PoB takes
/// (`local output = actor.output`, `cfg.skillStats`) and the nested records the trace proxies.
const OUTPUT_TABLES: &[&str] = &["output", "MainHand", "OffHand", "Minion", "skillStats"];
/// Global functions that see a proxy as an empty table (crosscheck.md §7.1).
const RAW_FUNCTIONS: &[&str] = &[
    "pairs",
    "ipairs",
    "next",
    "rawget",
    "rawset",
    "rawequal",
    "rawlen",
    "unpack",
    "copyTable",
    "wipeTable",
];
/// Every member of this library sees a proxy as an empty table.
const RAW_LIBRARY: &str = "table";
/// Assignment operators, plain and compound.
const ASSIGNMENTS: &[&str] = &["=", "+=", "-=", "*=", "/=", "%=", "^=", "..="];

/// What the scanned chunks hold.
#[derive(Debug, Default)]
pub(super) struct Findings {
    /// Typed path of each key assigned as `output.X` or `output["X"]` → `<file>:<line>` sites.
    pub(super) assigned: BTreeMap<String, Vec<String>>,
    /// Assignments `output[<expression>] = …` whose key is computed.
    pub(super) dynamic: u64,
    /// `<file>:<line>` of each iteration or raw access over an output table.
    pub(super) raw_access: Vec<String>,
}

/// Scans the tokens of the chunk `file` into `findings`.
pub(super) fn scan_chunk(file: &str, tokens: &[Token<'_>], findings: &mut Findings) {
    let raw = raw_names(tokens);
    for at in 0..tokens.len() {
        let site = || format!("{file}:{}", tokens.get(at).map_or(0, |t| t.line));
        if is_name(tokens, at, "output") {
            match assigned_key(tokens, at) {
                Some(Assigned::Key(key)) => {
                    let path = TypedPath::default().join(&CanonKey::Str(key));
                    let sites = findings
                        .assigned
                        .entry(path.as_str().to_owned())
                        .or_default();
                    sites.push(site());
                }
                Some(Assigned::Dynamic) => findings.dynamic += 1,
                None => {}
            }
        }
        if raw_call(tokens, at, &raw) || length_of_output(tokens, at) {
            findings.raw_access.push(site());
        }
    }
}

enum Assigned {
    Key(String),
    Dynamic,
}

fn kind<'a>(tokens: &[Token<'a>], at: usize) -> Option<Kind<'a>> {
    tokens.get(at).map(|t| t.kind)
}

fn is_name(tokens: &[Token<'_>], at: usize, name: &str) -> bool {
    kind(tokens, at) == Some(Kind::Name(name))
}

fn is_symbol(tokens: &[Token<'_>], at: usize, symbols: &[&str]) -> bool {
    matches!(kind(tokens, at), Some(Kind::Symbol(s)) if symbols.contains(&s))
}

/// The key assigned by `output.X =` or `output["X"] =` at `at` (the `output` token), or a
/// computed key's `output[…] =`.
fn assigned_key(tokens: &[Token<'_>], at: usize) -> Option<Assigned> {
    if is_symbol(tokens, at + 1, &["."])
        && let Some(Kind::Name(key)) = kind(tokens, at + 2)
        && is_symbol(tokens, at + 3, ASSIGNMENTS)
    {
        return Some(Assigned::Key(key.to_owned()));
    }
    if !is_symbol(tokens, at + 1, &["["]) {
        return None;
    }
    if let Some(Kind::Str(text)) = kind(tokens, at + 2)
        && is_symbol(tokens, at + 3, &["]"])
        && is_symbol(tokens, at + 4, ASSIGNMENTS)
    {
        return Some(literal(text).map_or(Assigned::Dynamic, Assigned::Key));
    }
    let close = matching_bracket(tokens, at + 1)?;
    is_symbol(tokens, close + 1, ASSIGNMENTS).then_some(Assigned::Dynamic)
}

/// The text of a quoted string literal without escapes, or `None`.
fn literal(text: &str) -> Option<String> {
    let inner = text
        .strip_prefix('"')
        .and_then(|t| t.strip_suffix('"'))
        .or_else(|| text.strip_prefix('\'').and_then(|t| t.strip_suffix('\'')))?;
    (!inner.contains('\\')).then(|| inner.to_owned())
}

/// The index of the `]` closing the `[` at `open`.
fn matching_bracket(tokens: &[Token<'_>], open: usize) -> Option<usize> {
    let mut depth = 0_usize;
    for (at, token) in tokens.iter().enumerate().skip(open) {
        match token.kind {
            Kind::Symbol("[") => depth += 1,
            Kind::Symbol("]") => {
                depth = depth.checked_sub(1)?;
                if depth == 0 {
                    return Some(at);
                }
            }
            _ => {}
        }
    }
    None
}

/// [`RAW_FUNCTIONS`] and the local names bound to one of them or to a member of
/// [`RAW_LIBRARY`] (`local t_insert = table.insert`), in a `local` statement anywhere in the
/// chunk.
fn raw_names<'a>(tokens: &[Token<'a>]) -> BTreeSet<&'a str> {
    let mut names: BTreeSet<&str> = RAW_FUNCTIONS.iter().copied().collect();
    for at in 0..tokens.len() {
        if !is_name(tokens, at, "local") {
            continue;
        }
        let mut locals = Vec::new();
        let mut next = at + 1;
        while let Some(Kind::Name(name)) = kind(tokens, next) {
            locals.push(name);
            next += 1;
            if !is_symbol(tokens, next, &[","]) {
                break;
            }
            next += 1;
        }
        if !is_symbol(tokens, next, &["="]) {
            continue;
        }
        for local in locals {
            next += 1;
            let raw = match kind(tokens, next) {
                Some(Kind::Name(lib))
                    if lib == RAW_LIBRARY && is_symbol(tokens, next + 1, &["."]) =>
                {
                    next += 2;
                    true
                }
                Some(Kind::Name(name)) => names.contains(name),
                _ => false,
            };
            next += 1;
            let plain = matches!(kind(tokens, next), None | Some(Kind::Name(_)))
                || is_symbol(tokens, next, &[",", ";", ")"]);
            if raw && plain {
                names.insert(local);
            }
            if !is_symbol(tokens, next, &[","]) {
                break;
            }
        }
    }
    names
}

/// Whether `at` starts a call of a raw function (a name of `raw`, or `table.<member>`) whose
/// first argument is a whole output table.
fn raw_call(tokens: &[Token<'_>], at: usize, raw: &BTreeSet<&str>) -> bool {
    if is_symbol(tokens, at.wrapping_sub(1), &[".", ":"]) {
        return false;
    }
    let open = match kind(tokens, at) {
        Some(Kind::Name(lib)) if lib == RAW_LIBRARY && is_symbol(tokens, at + 1, &["."]) => at + 3,
        Some(Kind::Name(name)) if raw.contains(name) => at + 1,
        _ => return false,
    };
    is_symbol(tokens, open, &["("])
        && output_chain(tokens, open + 1).is_some_and(|end| is_symbol(tokens, end, &[",", ")"]))
}

/// Whether `at` is a `#` applied to a whole output table.
fn length_of_output(tokens: &[Token<'_>], at: usize) -> bool {
    is_symbol(tokens, at, &["#"])
        && output_chain(tokens, at + 1)
            .is_some_and(|end| !is_symbol(tokens, end, &[".", "[", "(", ":", "?"]))
}

/// If a name chain (`a.b`, `a["b"]`, `a?.b`) starting at `at` ends in one of
/// [`OUTPUT_TABLES`], the index just after it.
fn output_chain(tokens: &[Token<'_>], mut at: usize) -> Option<usize> {
    let Some(Kind::Name(mut last)) = kind(tokens, at) else {
        return None;
    };
    at += 1;
    loop {
        let safe = usize::from(is_symbol(tokens, at, &["?"]));
        if is_symbol(tokens, at + safe, &["."])
            && let Some(Kind::Name(name)) = kind(tokens, at + safe + 1)
        {
            last = name;
            at += safe + 2;
        } else if is_symbol(tokens, at + safe, &["["])
            && let Some(Kind::Str(text)) = kind(tokens, at + safe + 1)
            && is_symbol(tokens, at + safe + 2, &["]"])
        {
            last = OUTPUT_TABLES
                .iter()
                .find(|name| literal(text).as_deref() == Some(**name))
                .copied()
                .unwrap_or("");
            at += safe + 3;
        } else {
            break;
        }
    }
    OUTPUT_TABLES.contains(&last).then_some(at)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::numerics::lexer::tokenize;

    fn scan(src: &str) -> Findings {
        let mut findings = Findings::default();
        scan_chunk("M.lua", &tokenize(src).unwrap(), &mut findings);
        findings
    }

    #[test]
    fn scan_chunk_records_assigned_keys_with_their_sites() {
        let src = "output.Life = 1\nenv.player.output['Mana'] = 2\noutput.Life += 3\n\
                   output['a/b'] = 4\nx = output.Life == 1\nlocal t = { output = 1 }";
        let findings = scan(src);
        let paths: Vec<(&str, &[String])> = findings
            .assigned
            .iter()
            .map(|(path, sites)| (path.as_str(), sites.as_slice()))
            .collect();
        assert_eq!(
            paths,
            [
                ("/Life", &["M.lua:1".to_owned(), "M.lua:3".to_owned()][..]),
                ("/Mana", &["M.lua:2".to_owned()][..]),
                ("/a~1b", &["M.lua:4".to_owned()][..]),
            ]
        );
        assert_eq!(findings.dynamic, 0);
        assert!(findings.raw_access.is_empty());
    }

    #[test]
    fn scan_chunk_counts_computed_keys_as_dynamic() {
        let findings =
            scan("output[k .. 'Min'] = 1\noutput[t[1]] = 2\noutput['a\\\\b'] = 3\nx = output[k]");
        assert!(findings.assigned.is_empty());
        assert_eq!(findings.dynamic, 3);
    }

    #[test]
    fn scan_chunk_finds_iteration_and_raw_access_over_outputs() {
        let src = "for k in pairs(output) do end\n\
                   local t_insert = table.insert\nt_insert(env.player.output, 1)\n\
                   n = #actor.output.MainHand\nrawget(cfg.skillStats, 'x')\n\
                   table.sort(output?.OffHand)\nlocal p, q = next, 1\np(output['Minion'], k)\n\
                   copyTable(output)";
        let findings = scan(src);
        let lines: Vec<&str> = findings.raw_access.iter().map(String::as_str).collect();
        assert_eq!(
            lines,
            [
                "M.lua:1", "M.lua:3", "M.lua:4", "M.lua:5", "M.lua:6", "M.lua:8", "M.lua:9"
            ]
        );
    }

    #[test]
    fn scan_chunk_allows_access_through_an_output_and_unrelated_names() {
        let src = "t_insert(output[k .. 'WarningList'], v)\nfor _ in pairs(output.SkillDPS) do end\n\
                   n = #output.List\nfoo.pairs(output)\nself:pairs(output)\nlocal q = next(x)\n\
                   q(output)\nx = pairs(outputs)";
        let findings = scan(src);
        assert!(findings.raw_access.is_empty(), "{:?}", findings.raw_access);
    }
}
