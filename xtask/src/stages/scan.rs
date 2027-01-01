//! The token scan behind `stages scan`: assignments to keys of `output`, and functions that
//! iterate or raw-access a table applied to an output table.
//!
//! Known limit: an output passed to some other function, which then iterates it, is not seen;
//! only the functions of [`RAW_FUNCTIONS`] and [`RAW_LIBRARY`], and their local aliases, are.

use std::collections::{BTreeMap, BTreeSet};

use tc_core::canon::{CanonKey, TypedPath};

use crate::numerics::lexer::{Kind, Token};

/// Names that hold an output table: `output`, and the locals the scan finds bound to one.
const OUTPUT_TABLES: &[&str] = &["output"];
/// Records of an output, counted only as fields (`x.MainHand`, `cfg.skillStats`): PoB also uses a
/// bare local `skillStats` for an ordinary stats table (`CalcActiveSkill.lua`:533/614 at 60e8e7c4b).
const OUTPUT_FIELDS: &[&str] = &["MainHand", "OffHand", "Minion", "skillStats"];
/// Global functions that see a proxy as an empty table (crosscheck.md §7.1): Lua's, and the
/// iterating helpers of PoB's `Modules/Common.lua`.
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
    "prettyPrintTable",
    "pairsSortByKey",
    "tableDeepEquals",
    "isValueInTable",
    "pairsYield",
];
/// Raw functions that read every argument as a table; the others read their first.
const EVERY_ARGUMENT: &[&str] = &["rawequal", "tableDeepEquals"];
/// Every member of this library sees a proxy as an empty table.
const RAW_LIBRARY: &str = "table";
/// Assignment operators, plain and compound.
const ASSIGNMENTS: &[&str] = &["=", "+=", "-=", "*=", "/=", "%=", "^=", "..="];
/// Tokens that continue a name chain: indexing, a method or a call.
const CONTINUATIONS: &[&str] = &[".", "[", ":", "(", "?"];
/// Tokens before which no statement can start, so a `,` list after them is not assignment targets.
const NOT_A_STATEMENT_START: &[&str] = &["{", "(", "[", ",", "=", "return", "local", "in"];

/// What the scanned chunks hold.
#[derive(Debug, Default)]
pub(crate) struct Findings {
    /// Typed path of each key assigned below `output` (`output.X`, `output["X"]`,
    /// `output.MainHand.X`) → `<file>:<line>` sites.
    pub(crate) assigned: BTreeMap<String, Vec<String>>,
    /// Assignments below `output` with a computed key (`output[k] = …`).
    pub(super) dynamic: u64,
    /// `<file>:<line>` of each iteration or raw access over an output table.
    pub(super) raw_access: Vec<String>,
}

/// Scans the tokens of the chunk `file` into `findings`.
pub(crate) fn scan_chunk(file: &str, tokens: &[Token<'_>], findings: &mut Findings) {
    let names = Names::of(tokens);
    for at in 0..tokens.len() {
        let site = || format!("{file}:{}", tokens.get(at).map_or(0, |t| t.line));
        if is_name(tokens, at, "output") && !is_symbol(tokens, at.wrapping_sub(1), &[":"]) {
            match assigned_path(tokens, at) {
                Some(Assigned::Path(path)) => {
                    let sites = findings.assigned.entry(path).or_default();
                    sites.push(site());
                }
                Some(Assigned::Dynamic) => findings.dynamic += 1,
                None => {}
            }
        }
        let raw = raw_call(tokens, at, &names)
            || generic_for_over_output(tokens, at, &names)
            || length_of_output(tokens, at, &names);
        if raw {
            findings.raw_access.push(site());
        }
    }
}

/// The chunk's raw functions and output names: the defaults, plus local names bound to one.
struct Names<'a> {
    raw: BTreeSet<&'a str>,
    outputs: BTreeSet<&'a str>,
}

impl<'a> Names<'a> {
    /// The defaults and every local of a `local a, b = x, y` statement in the chunk whose value
    /// is a raw function (`local t_insert = table.insert`) or a whole output table
    /// (`local out = env.player.output`). A later local of the same name is not tracked apart.
    fn of(tokens: &[Token<'a>]) -> Self {
        let mut names = Self {
            raw: RAW_FUNCTIONS.iter().copied().collect(),
            outputs: OUTPUT_TABLES.iter().copied().collect(),
        };
        for at in 0..tokens.len() {
            if is_name(tokens, at, "local") {
                names.bind_locals(tokens, at + 1);
            }
        }
        names
    }

    fn bind_locals(&mut self, tokens: &[Token<'a>], mut next: usize) {
        let mut locals = Vec::new();
        while let Some(Kind::Name(name)) = kind(tokens, next) {
            locals.push(name);
            next += 1;
            if !is_symbol(tokens, next, &[","]) {
                break;
            }
            next += 1;
        }
        if locals.is_empty() || !is_symbol(tokens, next, &["="]) {
            return;
        }
        for local in locals {
            next += 1;
            if let Some(end) = self.raw_function(tokens, next) {
                self.raw.insert(local);
                next = end;
            } else if let Some(end) = self.output_table(tokens, next) {
                self.outputs.insert(local);
                next = end;
            } else {
                return;
            }
            if !is_symbol(tokens, next, &[","]) {
                return;
            }
        }
    }

    /// If a raw function (a name of `raw`, or `table.<member>`) is referenced at `at` as a value,
    /// not called or indexed, the index just after it.
    fn raw_function(&self, tokens: &[Token<'_>], at: usize) -> Option<usize> {
        let end = self.raw_callee(tokens, at)?;
        (!is_symbol(tokens, end, CONTINUATIONS)).then_some(end)
    }

    /// If a raw function name starts at `at`, the index just after it.
    fn raw_callee(&self, tokens: &[Token<'_>], at: usize) -> Option<usize> {
        if is_symbol(tokens, at.wrapping_sub(1), &[".", ":"]) {
            return None;
        }
        match kind(tokens, at)? {
            Kind::Name(lib) if lib == RAW_LIBRARY && is_symbol(tokens, at + 1, &["."]) => {
                matches!(kind(tokens, at + 2), Some(Kind::Name(_))).then_some(at + 3)
            }
            Kind::Name(name) if self.raw.contains(name) => Some(at + 1),
            _ => None,
        }
    }

    /// If a whole output table starts at `at` (a name chain ending in an output name, or one in
    /// parentheses), the index just after it.
    fn output_table(&self, tokens: &[Token<'_>], at: usize) -> Option<usize> {
        if is_symbol(tokens, at, &["("]) {
            let end = self.output_table(tokens, at + 1)?;
            return is_symbol(tokens, end, &[")"]).then_some(end + 1);
        }
        let (last, end) = name_chain(tokens, at)?;
        let output = self.outputs.contains(last) || (end > at + 1 && OUTPUT_FIELDS.contains(&last));
        (output && !is_symbol(tokens, end, CONTINUATIONS)).then_some(end)
    }
}

/// The last name of a chain `a.b`, `a["b"]`, `a?.b` starting at `at`, and the index after it.
/// A computed index (`a[k]`) ends the chain before it.
fn name_chain<'a>(tokens: &[Token<'a>], mut at: usize) -> Option<(&'a str, usize)> {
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
            && let Some(name) = literal(text)
        {
            last = name;
            at += safe + 3;
        } else {
            return Some((last, at));
        }
    }
}

/// The text of a quoted string literal without escapes, or `None`.
pub(crate) fn literal(text: &str) -> Option<&str> {
    let inner = text
        .strip_prefix('"')
        .and_then(|t| t.strip_suffix('"'))
        .or_else(|| text.strip_prefix('\'').and_then(|t| t.strip_suffix('\'')))?;
    (!inner.contains('\\')).then_some(inner)
}

enum Assigned {
    Path(String),
    Dynamic,
}

fn kind<'a>(tokens: &[Token<'a>], at: usize) -> Option<Kind<'a>> {
    tokens.get(at).map(|t| t.kind)
}

fn is_name(tokens: &[Token<'_>], at: usize, name: &str) -> bool {
    kind(tokens, at) == Some(Kind::Name(name))
}

fn is_symbol(tokens: &[Token<'_>], at: usize, symbols: &[&str]) -> bool {
    matches!(kind(tokens, at), Some(Kind::Symbol(s) | Kind::Name(s)) if symbols.contains(&s))
}

/// The typed path assigned below the `output` at `at`, as a target of a plain or compound
/// assignment or of a multiple assignment (`output.A, output.B = …`); [`Assigned::Dynamic`]
/// when a key on the way is computed.
fn assigned_path(tokens: &[Token<'_>], at: usize) -> Option<Assigned> {
    let mut path = Some(TypedPath::default());
    let mut next = at + 1;
    loop {
        if is_symbol(tokens, next, &["."])
            && let Some(Kind::Name(key)) = kind(tokens, next + 1)
        {
            path = path.map(|p| p.join(&CanonKey::Str(key.to_owned())));
            next += 2;
        } else if is_symbol(tokens, next, &["["]) {
            let close = matching_bracket(tokens, next)?;
            let key = match (kind(tokens, next + 1), close == next + 2) {
                (Some(Kind::Str(text)), true) => literal(text).map(str::to_owned),
                _ => None,
            };
            path = path.zip(key).map(|(p, key)| p.join(&CanonKey::Str(key)));
            next = close + 1;
        } else {
            break;
        }
    }
    if next == at + 1 || !assignment_follows(tokens, at, next) {
        return None;
    }
    Some(path.map_or(Assigned::Dynamic, |p| Assigned::Path(p.as_str().to_owned())))
}

/// Whether the target ending before `next`, which starts at `start`, is assigned: an assignment
/// operator follows, or a `,` list of further targets ending in `=`, in a statement.
fn assignment_follows(tokens: &[Token<'_>], start: usize, mut next: usize) -> bool {
    if is_symbol(tokens, next, ASSIGNMENTS) {
        return true;
    }
    let mut first = start;
    while first > 0 && is_symbol(tokens, first - 1, &["."]) {
        first = first.saturating_sub(2);
    }
    if is_symbol(tokens, first.wrapping_sub(1), NOT_A_STATEMENT_START) {
        return false;
    }
    while is_symbol(tokens, next, &[","]) {
        let Some(end) = target_end(tokens, next + 1) else {
            return false;
        };
        next = end;
    }
    is_symbol(tokens, next, &["="])
}

/// The index after a variable starting at `at`: a name chain with any computed indexes
/// (`t[k].x`).
fn target_end(tokens: &[Token<'_>], at: usize) -> Option<usize> {
    let Some(Kind::Name(_)) = kind(tokens, at) else {
        return None;
    };
    let mut next = at + 1;
    loop {
        if is_symbol(tokens, next, &["."]) && matches!(kind(tokens, next + 1), Some(Kind::Name(_)))
        {
            next += 2;
        } else if is_symbol(tokens, next, &["["]) {
            next = matching_bracket(tokens, next)? + 1;
        } else {
            return Some(next);
        }
    }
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

/// Whether `at` starts a call of a raw function with a whole output table as its first argument,
/// or as any argument of one of [`EVERY_ARGUMENT`].
fn raw_call(tokens: &[Token<'_>], at: usize, names: &Names<'_>) -> bool {
    let Some(open) = names.raw_callee(tokens, at) else {
        return false;
    };
    let every =
        matches!(kind(tokens, at), Some(Kind::Name(name)) if EVERY_ARGUMENT.contains(&name));
    let read = if every { usize::MAX } else { 1 };
    is_symbol(tokens, open, &["("])
        && arguments(tokens, open)
            .into_iter()
            .take(read)
            .any(|arg| names.output_table(tokens, arg).is_some())
}

/// The start of each argument of the call whose `(` is at `open`.
pub(crate) fn arguments(tokens: &[Token<'_>], open: usize) -> Vec<usize> {
    let mut starts = vec![open + 1];
    let mut depth = 0_usize;
    for (at, token) in tokens.iter().enumerate().skip(open) {
        match token.kind {
            Kind::Symbol("(" | "[" | "{") => depth += 1,
            Kind::Symbol(")" | "]" | "}") => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    break;
                }
            }
            Kind::Symbol(",") if depth == 1 => starts.push(at + 1),
            _ => {}
        }
    }
    starts
}

/// Whether `at` is the `in` of a generic `for` whose iterator is a raw function given an output
/// table: `for k, v in next, output do`.
fn generic_for_over_output(tokens: &[Token<'_>], at: usize, names: &Names<'_>) -> bool {
    is_name(tokens, at, "in")
        && names.raw_function(tokens, at + 1).is_some_and(|end| {
            is_symbol(tokens, end, &[","]) && names.output_table(tokens, end + 1).is_some()
        })
}

/// Whether `at` is a `#` applied to a whole output table.
fn length_of_output(tokens: &[Token<'_>], at: usize, names: &Names<'_>) -> bool {
    is_symbol(tokens, at, &["#"]) && names.output_table(tokens, at + 1).is_some()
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

    fn assigned(findings: &Findings) -> Vec<(&str, Vec<&str>)> {
        findings
            .assigned
            .iter()
            .map(|(path, sites)| (path.as_str(), sites.iter().map(String::as_str).collect()))
            .collect()
    }

    #[test]
    fn scan_chunk_records_assigned_keys_with_their_sites() {
        let src = "output.Life = 1\nenv.player.output['Mana'] = 2\noutput.Life += 3\n\
                   output['a/b'] = 4\nx = output.Life == 1\nlocal t = { output = 1 }\n\
                   output.Minion.Life = 7\nf(output.Life, output.Mana)";
        let findings = scan(src);
        assert_eq!(
            assigned(&findings),
            [
                ("/Life", vec!["M.lua:1", "M.lua:3"]),
                ("/Mana", vec!["M.lua:2"]),
                ("/Minion/Life", vec!["M.lua:7"]),
                ("/a~1b", vec!["M.lua:4"]),
            ]
        );
        assert_eq!(findings.dynamic, 0);
        assert!(findings.raw_access.is_empty());
    }

    #[test]
    fn scan_chunk_records_every_target_of_a_multiple_assignment() {
        let findings = scan(
            "x = 1\noutput.A, output.B = 1, 2\nlocal t = { output.C, d = 1 }\n\
             output.D, t[k].x = 3, 4\nt[k], output.E = 5, 6",
        );
        assert_eq!(
            assigned(&findings),
            [
                ("/A", vec!["M.lua:2"]),
                ("/B", vec!["M.lua:2"]),
                ("/D", vec!["M.lua:4"]),
                ("/E", vec!["M.lua:5"]),
            ]
        );
    }

    #[test]
    fn scan_chunk_counts_computed_keys_as_dynamic() {
        let src = "output[k .. 'Min'] = 1\noutput[t[1]] = 2\noutput['a\\\\b'] = 3\n\
                   output.MainHand[k] = 4\nx = output[k]";
        let findings = scan(src);
        assert!(findings.assigned.is_empty());
        assert_eq!(findings.dynamic, 4);
    }

    /// Each snippet holds one iteration or raw access over an output table.
    const RAW_ACCESS: &[&str] = &[
        "for k in pairs(output) do end",
        "local t_insert = table.insert\nt_insert(env.player.output, 1)",
        "n = #actor.output.MainHand",
        "rawget(cfg.skillStats, 'x')",
        "table.sort(output?.OffHand)",
        "local p, q = next, 1\np(output['Minion'], k)",
        "copyTable(output)",
        "for k, v in next, output do end",
        "for k, v in pairs(output or {}) do end",
        "local out = env.player.output\nfor k in pairs(out) do end",
        "n = #(output)",
        "prettyPrintTable(output)",
        "for k in pairsSortByKey(output) do end",
        "x = tableDeepEquals(a, output)",
        "x = isValueInTable(output.MainHand, 1)",
        "for k in pairsYield(output) do end",
        "x = #output > 0",
        "local stats = cfg.skillStats\nfor k in pairs(stats) do end",
    ];

    #[test]
    fn scan_chunk_finds_iteration_and_raw_access_over_outputs() {
        for src in RAW_ACCESS {
            let findings = scan(src);
            assert_eq!(
                findings.raw_access.len(),
                1,
                "{src}: {:?}",
                findings.raw_access
            );
        }
    }

    #[test]
    fn scan_chunk_allows_access_through_an_output_and_unrelated_names() {
        let src = "t_insert(output[k .. 'WarningList'], v)\nfor _ in pairs(output.SkillDPS) do end\n\
                   n = #output.List\nfoo.pairs(output)\nself:pairs(output)\nlocal q = next(x)\n\
                   q(output)\nx = pairs(outputs)\nlocal out = output.List\nfor _ in pairs(out) do end\n\
                   for k, v in next, list do end\nt_insert(list, output)\n\
                   local skillStats = calc(x)\nfor k in pairs(skillStats) do end\nn = #MainHand";
        let findings = scan(src);
        assert!(findings.raw_access.is_empty(), "{:?}", findings.raw_access);
    }
}
