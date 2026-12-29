//! Eval kind `l1-parser` (docs/design/crosscheck.md §8.3, §8.4, §9.7): parses every L1 line with
//! the cold parser, the oracle fallback compiled out, and scores each answer against PoB's: `PASS`
//! when it is PoB's answer, `DIVERGENCE` when it is the record's `uncached` answer or one of its
//! `tie_results`, otherwise `FAIL`. Scores are kept overall and by origin, form, handler group and
//! synthetic case.
//!
//! The corpora (`.cache/harness/gen_l1/parse.jsonl` and
//! `.cache/harness/gen_l1_synth/synthetic.jsonl`) are not committed: `cargo xtask harness run
//! gen_l1 L4` and `cargo xtask harness run gen_l1_synth` generate them.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs;
use std::path::Path;

use serde::Deserialize;
use serde_json::Value;
use tc_core::canon::{self, CanonKey, CanonValue};
use tc_core::model::{JewelFuncStage, ModValue, Modifier};
use tc_core::{ModSource, ParseResult, RequestBudget};
use tc_data::{Entry, ParserTables};
use tc_modparser::{ORACLE_FALLBACK, Rules, RustModParser, handler_group};

use crate::Error;

/// The corpora, relative to the repository root.
pub const CORPORA: [&str; 2] = [
    ".cache/harness/gen_l1/parse.jsonl",
    ".cache/harness/gen_l1_synth/synthetic.jsonl",
];

/// The handler-group sections, relative to the repository root.
pub const SECTIONS: &str = "tests/crosscheck/meta/parser_sections.toml";

/// The group of a record whose line no `specialModList` entry ends.
const NO_SPECIAL: &str = "none";

/// The group of a record a `specialModList` value, not a function, ends.
const STATIC_SPECIAL: &str = "static";

/// At most this many unanswered and wrongly answered lines are listed.
const SHOWN_FAILURES: usize = 10;

/// One L1 record (schema `l1-parse.v1`).
#[derive(Debug, Deserialize)]
struct Record {
    line: String,
    origin: Vec<String>,
    mods: Option<Vec<Value>>,
    extra: Option<String>,
    special_pattern: Option<String>,
    form: Option<String>,
    #[serde(default)]
    tie_results: Vec<Answer>,
    uncached: Option<Answer>,
    case: Option<String>,
    jewel: Option<Jewel>,
}

/// The `jewelFuncList` entry a record's `JewelFunc` answer comes from, and the captures PoB
/// passed its function.
#[derive(Debug, Deserialize)]
struct Jewel {
    entry: String,
    #[serde(default)]
    captures: Vec<String>,
}

/// An allowed answer of a record: `{mods, extra}`.
#[derive(Debug, Deserialize)]
struct Answer {
    mods: Option<Vec<Value>>,
    extra: Option<String>,
}

/// How a record scored.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    /// Our answer is PoB's.
    Pass,
    /// Our answer is one the record allows besides PoB's: its uncached answer or a tie result.
    Divergence,
    /// We give no answer.
    Unanswered,
    /// The request fails, as when the budget runs out: in production it ends the whole
    /// calculation.
    Errored,
    /// We give an answer the record does not allow.
    Wrong,
}

/// The records of one row of the report, by status.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Tally {
    /// Records that pass.
    pub pass: usize,
    /// Records that diverge as allowed.
    pub divergence: usize,
    /// Records we leave unanswered.
    pub unanswered: usize,
    /// Records whose request fails.
    pub errored: usize,
    /// Records we answer wrongly.
    pub wrong: usize,
}

impl Tally {
    fn add(&mut self, status: Status) {
        let count = match status {
            Status::Pass => &mut self.pass,
            Status::Divergence => &mut self.divergence,
            Status::Unanswered => &mut self.unanswered,
            Status::Errored => &mut self.errored,
            Status::Wrong => &mut self.wrong,
        };
        *count += 1;
    }

    /// All records of the row.
    #[must_use]
    pub fn records(&self) -> usize {
        self.pass + self.divergence + self.unanswered + self.errored + self.wrong
    }
}

/// The scores of a run.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Scores {
    /// Every record.
    pub overall: Tally,
    /// By origin; a record counts under each of its origins.
    pub origins: BTreeMap<String, Tally>,
    /// By the form PoB's parse ended in, `none` for none.
    pub forms: BTreeMap<String, Tally>,
    /// By the handler group of the `specialModList` function that ended PoB's parse; `static`
    /// for a value entry and `none` when no special ended it.
    pub groups: BTreeMap<String, Tally>,
    /// By synthetic case.
    pub cases: BTreeMap<String, Tally>,
    /// The lines we leave unanswered.
    pub unanswered: Vec<String>,
    /// Each line whose request fails, with the error.
    pub errored: Vec<String>,
    /// The lines we answer wrongly.
    pub wrong: Vec<String>,
}

/// Scores the corpora under the repository `root` with `rules`.
///
/// # Errors
///
/// [`Error::Invalid`] when this build has the oracle fallback, or for a malformed corpus or
/// sections file; [`Error::Io`] when one cannot be read.
pub fn score_repo(root: &Path, rules: &Rules) -> Result<Scores, Error> {
    let read = |path: &str| {
        let path = root.join(path);
        fs::read_to_string(&path).map_err(|e| Error::io(format!("reading {}", path.display()), e))
    };
    let sections = sections(&read(SECTIONS)?)?;
    let mut scores = Scores::default();
    let parser = RustModParser::new(rules);
    for corpus in CORPORA {
        score(
            &read(corpus)?,
            &parser,
            rules.tables(),
            &sections,
            &mut scores,
        )?;
    }
    Ok(scores)
}

/// Scores the JSON-lines corpus `text` into `scores` with `parser`, a parser over `tables`;
/// `sections` are the first and last lines of each handler-group section.
///
/// # Errors
///
/// [`Error::Invalid`] when this build has the oracle fallback, which parser mode never uses
/// (crosscheck §9.7), or for a malformed record.
pub fn score(
    text: &str,
    parser: &dyn ModSource,
    tables: &ParserTables,
    sections: &[(u64, u64)],
    scores: &mut Scores,
) -> Result<(), Error> {
    if ORACLE_FALLBACK {
        return Err(Error::invalid("l1-parser build", "has oracle-fallback"));
    }
    for line in text.lines() {
        let record: Record = serde_json::from_str(line)
            .map_err(|e| Error::invalid("l1-parser record", &e.to_string()))?;
        let status = match parser.parse(&record.line, &mut RequestBudget::default()) {
            Ok(answer) => status(&record, answer.as_ref())?,
            Err(error) => {
                scores.errored.push(format!("{}: {error}", record.line));
                Status::Errored
            }
        };
        scores.overall.add(status);
        for origin in &record.origin {
            scores
                .origins
                .entry(origin.clone())
                .or_default()
                .add(status);
        }
        let form = record.form.as_deref().unwrap_or(NO_SPECIAL);
        scores.forms.entry(form.to_owned()).or_default().add(status);
        let group = group(&record, tables, sections);
        scores
            .groups
            .entry(group.to_owned())
            .or_default()
            .add(status);
        if let Some(case) = &record.case {
            scores.cases.entry(case.clone()).or_default().add(status);
        }
        match status {
            Status::Unanswered => scores.unanswered.push(record.line),
            Status::Errored => {}
            Status::Wrong => scores.wrong.push(record.line),
            Status::Pass | Status::Divergence => {}
        }
    }
    Ok(())
}

/// The status of `record` when our answer is `got`.
fn status(record: &Record, got: Option<&ParseResult>) -> Result<Status, Error> {
    let Some(got) = got else {
        return Ok(Status::Unanswered);
    };
    if let Some(jewel) = &record.jewel
        && !same_jewel_func(jewel, got)
    {
        return Ok(Status::Wrong);
    }
    let got = compared(got);
    if !record.tie_results.is_empty() {
        for allowed in &record.tie_results {
            if decode(allowed.mods.as_deref(), allowed.extra.as_deref())? == got {
                return Ok(Status::Divergence);
            }
        }
        return Ok(Status::Wrong);
    }
    if decode(record.mods.as_deref(), record.extra.as_deref())? == got {
        return Ok(Status::Pass);
    }
    match &record.uncached {
        Some(uncached) if decode(uncached.mods.as_deref(), uncached.extra.as_deref())? == got => {
            Ok(Status::Divergence)
        }
        _ => Ok(Status::Wrong),
    }
}

/// An answer as compared (crosscheck §9.3): each mod as its canonical value, with the key of a
/// `JewelFunc` mod's function set aside, since it names a path in the record.
type Compared = (Option<Vec<CanonValue>>, Option<String>);

fn compared(answer: &ParseResult) -> Compared {
    let mods = (answer.mods.as_ref())
        .map(|mods| mods.iter().map(|m| without_jewel_key(m.into())).collect());
    (mods, answer.extra.as_deref().map(str::to_owned))
}

/// A recorded answer, decoded through the mod model as ours is built.
fn decode(mods: Option<&[Value]>, extra: Option<&str>) -> Result<Compared, Error> {
    let invalid = |e: &dyn std::fmt::Display| Error::invalid("l1-parser mod", &e.to_string());
    let mods = mods
        .map(|mods| {
            (mods.iter())
                .map(|value| {
                    let value =
                        canon::decode(value.to_string().as_bytes()).map_err(|e| invalid(&e))?;
                    let modifier = Modifier::try_from(&value).map_err(|e| invalid(&e))?;
                    Ok(without_jewel_key(CanonValue::from(&modifier)))
                })
                .collect::<Result<Vec<_>, Error>>()
        })
        .transpose()?;
    Ok((mods, extra.map(str::to_owned)))
}

/// Whether `got` is one `JewelFunc` mod of the entry `jewel` names, called with its captures
/// (crosscheck §9.3), which the compared encoding does not hold.
fn same_jewel_func(jewel: &Jewel, got: &ParseResult) -> bool {
    let Some([modifier]) = got.mods.as_deref() else {
        return false;
    };
    let ModValue::JewelFunc(func) = &modifier.value else {
        return false;
    };
    let captures: Vec<&str> = match &func.stage {
        JewelFuncStage::Entry => Vec::new(),
        JewelFuncStage::Called { captures } => {
            captures.iter().map_while(Option::as_deref).collect()
        }
    };
    let called = matches!(func.stage, JewelFuncStage::Called { .. });
    *func.entry == jewel.entry && called != jewel.captures.is_empty() && captures == jewel.captures
}

fn without_jewel_key(mut modifier: CanonValue) -> CanonValue {
    let field = |name: &str| CanonKey::Str(name.to_owned());
    if let CanonValue::Object(fields) = &mut modifier
        && fields.get(&field("name")) == Some(&CanonValue::Str("JewelFunc".to_owned()))
        && let Some(CanonValue::Object(value)) = fields.get_mut(&field("value"))
        && let Some(CanonValue::Function { key, .. }) = value.get_mut(&field("func"))
    {
        key.clear();
    }
    modifier
}

/// The handler group of the `specialModList` entry that ended PoB's parse of `record`.
fn group(record: &Record, tables: &ParserTables, sections: &[(u64, u64)]) -> &'static str {
    let Some(pattern) = &record.special_pattern else {
        return NO_SPECIAL;
    };
    let Some(Entry::Function(function)) = tables.specials.get(pattern) else {
        return STATIC_SPECIAL;
    };
    let site = function
        .site
        .rsplit_once(':')
        .and_then(|(_, line)| line.parse::<u64>().ok());
    let section = site.and_then(|site| {
        sections
            .iter()
            .position(|&(first, last)| (first..=last).contains(&site))
    });
    handler_group(section)
}

/// The first and last lines of each section of `parser_sections.toml`, in order.
///
/// # Errors
///
/// [`Error::Invalid`] when the file is malformed.
pub fn sections(text: &str) -> Result<Vec<(u64, u64)>, Error> {
    #[derive(Deserialize)]
    struct File {
        section: Vec<Section>,
    }
    #[derive(Deserialize)]
    struct Section {
        first: u64,
        last: u64,
    }
    let file: File =
        toml::from_str(text).map_err(|e| Error::invalid("parser sections", &e.to_string()))?;
    Ok(file.section.iter().map(|s| (s.first, s.last)).collect())
}

/// The number of records answered wrongly.
#[must_use]
pub fn wrong(scores: &Scores) -> usize {
    scores.overall.wrong
}

/// The number of records whose request failed.
#[must_use]
pub fn errored(scores: &Scores) -> usize {
    scores.overall.errored
}

/// The report: the overall row, then one row per origin, form, group and case, then the first
/// lines left unanswered, whose request failed and answered wrongly.
#[must_use]
pub fn report(scores: &Scores) -> String {
    let mut out = format!(
        "{:<40} {:>7} {:>7} {:>8} {:>6} {:>6} {:>6} {:>6}\n",
        "row", "records", "pass", "pass %", "diverg", "none", "error", "wrong"
    );
    row(&mut out, "overall", &scores.overall);
    let tables = [
        ("origin", &scores.origins),
        ("form", &scores.forms),
        ("group", &scores.groups),
        ("case", &scores.cases),
    ];
    for (kind, rows) in tables {
        for (name, tally) in rows {
            row(&mut out, &format!("{kind} {name}"), tally);
        }
    }
    for line in scores.unanswered.iter().take(SHOWN_FAILURES) {
        let _ = writeln!(out, "none: {line}");
    }
    for line in scores.errored.iter().take(SHOWN_FAILURES) {
        let _ = writeln!(out, "error: {line}");
    }
    for line in scores.wrong.iter().take(SHOWN_FAILURES) {
        let _ = writeln!(out, "wrong: {line}");
    }
    out
}

fn row(out: &mut String, name: &str, tally: &Tally) {
    let _ = writeln!(
        out,
        "{name:<40} {:>7} {:>7} {:>8} {:>6} {:>6} {:>6} {:>6}",
        tally.records(),
        tally.pass,
        percent(tally.pass, tally.records()),
        tally.divergence,
        tally.unanswered,
        tally.errored,
        tally.wrong
    );
}

/// `part` of `whole` in percent, to two places.
fn percent(part: usize, whole: usize) -> String {
    let hundredths = part.saturating_mul(10_000) / whole.max(1);
    format!("{}.{:02}%", hundredths / 100, hundredths % 100)
}
