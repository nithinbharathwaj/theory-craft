//! Eval kind `l0-luapat` (docs/design/crosscheck.md §8.3): replays the L0 luapat corpus against
//! `tc-luapat` and compares every recorded `string.find` result with ours: the match, its
//! captures, or the error message. It also holds `analyse` to LuaJIT's results: a pattern
//! LuaJIT raised on is rejected, every LuaJIT match contains the pattern's literal, and every
//! pattern from a parser list is accepted.
//!
//! The corpus (`.cache/harness/gen_luapat/luapat.jsonl`) is not committed:
//! `cargo xtask harness run gen_luapat` generates it.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use serde::Deserialize;
use tc_core::RequestBudget;
use tc_luapat::{Capture, LuaPatterns, PatternMatcher, Search, analyse, init_offset};

use crate::Error;

const CORPUS: &str = ".cache/harness/gen_luapat/luapat.jsonl";

/// The sources of generated patterns; every other source is a parser list.
const GENERATED_SOURCES: [&str; 2] = ["targeted", "random"];

/// At most this many failed record ids are shown per report row.
const SHOWN_FAILURES: usize = 10;

/// One corpus record.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    id: String,
    pattern: String,
    subject: String,
    init: i64,
    plain: bool,
    result: Option<Outcome>,
}

/// A recorded or computed `string.find` result other than no match.
#[derive(Debug, PartialEq, Deserialize)]
#[serde(untagged)]
enum Outcome {
    Found {
        start: usize,
        end: usize,
        caps: Vec<Cap>,
    },
    Error {
        error: String,
    },
}

#[derive(Debug, PartialEq, Deserialize)]
#[serde(untagged)]
enum Cap {
    Position(usize),
    Text(String),
}

/// How one source of records scored.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Score {
    /// Records from the source.
    pub records: usize,
    /// One `<id>: <our result>` per record whose result differs, or `<id>: analyse <why>` per
    /// record `analyse` disagrees with.
    pub failures: Vec<String>,
}

/// The scores keyed by source: a pattern list, `targeted` or `random`.
pub type Scores = BTreeMap<String, Score>;

/// Scores the corpus under the repository `root`.
///
/// # Errors
///
/// [`Error::Io`] when the corpus cannot be read and [`Error::Invalid`] for a malformed record.
pub fn score_repo(root: &Path) -> Result<Scores, Error> {
    let path = root.join(CORPUS);
    let text = fs::read_to_string(&path)
        .map_err(|e| Error::io(format!("reading {}", path.display()), e))?;
    score(&text)
}

/// Scores the JSON-lines corpus `text`.
///
/// # Errors
///
/// [`Error::Invalid`] for a malformed record.
pub fn score(text: &str) -> Result<Scores, Error> {
    let mut scores = Scores::new();
    for line in text.lines() {
        let record: Record = serde_json::from_str(line)
            .map_err(|e| Error::invalid("l0-luapat record", &e.to_string()))?;
        let source = record.id.split('#').next().unwrap_or_default();
        let score = scores.entry(source.to_owned()).or_default();
        score.records += 1;
        let ours = replay(&record);
        if ours != record.result {
            score.failures.push(format!("{}: {ours:?}", record.id));
        } else if let Some(why) = analysis_failure(source, &record) {
            score.failures.push(format!("{}: analyse {why}", record.id));
        }
    }
    Ok(scores)
}

fn search(record: &Record) -> Search {
    if record.plain {
        Search::Plain
    } else {
        Search::Pattern
    }
}

/// How `analyse` contradicts LuaJIT's result for `record`, if it does.
fn analysis_failure(source: &str, record: &Record) -> Option<String> {
    let analysis = analyse(record.pattern.as_bytes(), search(record));
    match (&analysis, &record.result) {
        (Ok(_), Some(Outcome::Error { error })) => Some(format!("accepted, LuaJIT raised {error}")),
        (Ok(analysis), Some(Outcome::Found { start, end, .. })) => {
            let literal = analysis.literal();
            let matched = (start.checked_sub(1))
                .and_then(|start| record.subject.as_bytes().get(start..*end))
                .unwrap_or_default();
            let contains = literal.is_empty()
                || matched
                    .windows(literal.len())
                    .any(|window| window == literal);
            (!contains).then(|| {
                format!(
                    "literal {:?} not in the match",
                    String::from_utf8_lossy(literal)
                )
            })
        }
        (Err(error), _) if !GENERATED_SOURCES.contains(&source) => {
            Some(format!("rejected a list pattern: {error}"))
        }
        _ => None,
    }
}

fn replay(record: &Record) -> Option<Outcome> {
    let subject = record.subject.as_bytes();
    let search = search(record);
    let from = init_offset(record.init, subject.len());
    let budget = &mut RequestBudget::default();
    match LuaPatterns.find(subject, record.pattern.as_bytes(), from, search, budget) {
        Ok(found) => found.map(|found| Outcome::Found {
            start: found.range.start + 1,
            end: found.range.end,
            caps: (found.captures.into_iter())
                .map(|capture| match capture {
                    Capture::Position(at) => Cap::Position(at + 1),
                    Capture::Text(range) => Cap::Text(
                        String::from_utf8_lossy(subject.get(range).unwrap_or_default())
                            .into_owned(),
                    ),
                })
                .collect(),
        }),
        Err(error) => Some(Outcome::Error {
            error: error.to_string(),
        }),
    }
}

/// The number of failed records.
#[must_use]
pub fn failed(scores: &Scores) -> usize {
    scores.values().map(|score| score.failures.len()).sum()
}

/// One line per source: records, failures and the first failed ids.
#[must_use]
pub fn report(scores: &Scores) -> String {
    let mut out = format!(
        "{:<18} {:>7} {:>6}  status\n",
        "source", "records", "failed"
    );
    for (source, score) in scores {
        let shown: Vec<&str> = (score.failures.iter().take(SHOWN_FAILURES))
            .map(String::as_str)
            .collect();
        let status = match shown.as_slice() {
            [] => "pass".to_owned(),
            shown => format!("FAIL {}", shown.join(" | ")),
        };
        let failed = score.failures.len();
        out.push_str(&format!(
            "{source:<18} {:>7} {failed:>6}  {status}\n",
            score.records
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn score_counts_matching_results_and_lists_the_others_by_source() {
        let corpus = [
            r#"{"id":"formList#000001","init":1,"pattern":"(%d+)%","plain":false,"result":{"error":"malformed pattern (ends with '%')"},"subject":"5%"}"#,
            r#"{"id":"targeted#000001","init":-2,"pattern":"()(o)","plain":false,"result":{"caps":[5,"o"],"end":5,"start":5},"subject":"hello"}"#,
            r#"{"id":"targeted#000002","init":1,"pattern":"x","plain":true,"result":{"caps":[],"end":1,"start":1},"subject":"y"}"#,
        ];
        let scores = score(&corpus.join("\n")).unwrap();
        assert_eq!(scores["formList"].records, 1);
        assert_eq!(
            scores["formList"].failures,
            ["formList#000001: analyse rejected a list pattern: malformed pattern (ends with '%')"]
        );
        let targeted = &scores["targeted"];
        assert_eq!(targeted.records, 2);
        assert_eq!(targeted.failures, ["targeted#000002: None"]);
        assert_eq!(failed(&scores), 2);
        assert!(report(&scores).contains("FAIL targeted#000002: None"));
    }

    fn analysis_failure_of(line: &str) -> Option<String> {
        let record: Record = serde_json::from_str(line).unwrap();
        let source = record.id.split('#').next().unwrap_or_default().to_owned();
        analysis_failure(&source, &record)
    }

    #[test]
    fn analysis_failure_flags_each_contradiction_with_luajit() {
        let cases = [
            (
                r#"{"id":"random#1","init":1,"pattern":"a.","plain":false,"result":{"error":"unfinished capture"},"subject":"ab"}"#,
                Some("accepted, LuaJIT raised unfinished capture"),
            ),
            (
                r#"{"id":"random#2","init":1,"pattern":"ab.","plain":false,"result":{"caps":[],"end":3,"start":2},"subject":"xabc"}"#,
                None,
            ),
            (
                r#"{"id":"random#3","init":1,"pattern":"ab.","plain":false,"result":{"caps":[],"end":4,"start":3},"subject":"xabc"}"#,
                Some(r#"literal "ab" not in the match"#),
            ),
            (
                r#"{"id":"formList#1","init":1,"pattern":"(a","plain":false,"result":{"error":"unfinished capture"},"subject":"a"}"#,
                Some("rejected a list pattern: unfinished capture"),
            ),
            (
                r#"{"id":"targeted#1","init":1,"pattern":"(a","plain":false,"result":{"error":"unfinished capture"},"subject":"a"}"#,
                None,
            ),
            (
                r#"{"id":"formList#2","init":1,"pattern":"(%d+)%%","plain":false,"result":null,"subject":"x"}"#,
                None,
            ),
        ];
        for (line, want) in cases {
            assert_eq!(analysis_failure_of(line).as_deref(), want, "{line}");
        }
    }
}
