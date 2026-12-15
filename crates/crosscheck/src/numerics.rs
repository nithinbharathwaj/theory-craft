//! The L0 numerics runner (docs/design/crosscheck.md §8.1): evaluates corpus cases with
//! `tc_core::calc::pob_math` and scores typed results per function. Eval kind `l0-numerics`
//! scores the Lua primitives and operators, `pairs` order included, `l0-helpers` PoB's own
//! helpers.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use serde::Deserialize;
use tc_core::calc::pob_math::helpers;
use tc_core::calc::pob_math::lua::{self, Conversion, Radix, Scalar};
use tc_core::calc::pob_math::lua_table::LuaTable;

use crate::compare::ulp_distance;

/// One typed argument or result of a corpus case.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(try_from = "RawTyped")]
pub enum Typed {
    /// A number.
    F64(f64),
    /// A string.
    Str(String),
    /// A boolean.
    Bool(bool),
    /// `nil`.
    Nil,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawTyped {
    t: String,
    v: Option<serde_json::Value>,
    #[serde(rename = "class")]
    _class: Option<String>,
}

impl TryFrom<RawTyped> for Typed {
    type Error = String;

    fn try_from(raw: RawTyped) -> Result<Self, String> {
        let typed = match (raw.t.as_str(), raw.v) {
            ("f64", Some(serde_json::Value::String(hex)))
                if hex.len() == 16 && hex.bytes().all(|b| b.is_ascii_hexdigit()) =>
            {
                u64::from_str_radix(&hex, 16)
                    .ok()
                    .map(|bits| Self::F64(f64::from_bits(bits)))
            }
            ("str", Some(serde_json::Value::String(text))) => Some(Self::Str(text)),
            ("bool", Some(serde_json::Value::Bool(value))) => Some(Self::Bool(value)),
            ("nil", None) => Some(Self::Nil),
            _ => None,
        };
        typed.ok_or_else(|| format!("malformed typed value of type {:?}", raw.t))
    }
}

/// One line of the corpus.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Case {
    /// `<fn>#<6 digits>`.
    pub id: String,
    /// The function or operator called.
    #[serde(rename = "fn")]
    pub function: String,
    /// The arguments.
    pub args: Vec<Typed>,
    /// PoB's results.
    pub results: Vec<Typed>,
}

/// An approved, measured finite exception (`numerics-exceptions.toml`). Exceptions cover only
/// the `l0-numerics` functions and operators: the helpers' contract is exact, with no ULP
/// allowance.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Exception {
    /// The function it covers.
    #[serde(rename = "fn")]
    pub function: String,
    /// The largest ULP distance accepted for a finite, non-zero result.
    pub max_ulps: u64,
    /// The first case id it covers.
    pub first: String,
    /// The last case id it covers.
    pub last: String,
    /// Why the difference is accepted, with the measurement.
    pub reason: String,
    /// The issue that approved it.
    pub issue: String,
}

impl Exception {
    fn covers(&self, case: &Case) -> bool {
        self.function == case.function
            && (self.first.as_str()..=self.last.as_str()).contains(&case.id.as_str())
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ExceptionsFile {
    schema: String,
    #[serde(default)]
    exception: Vec<Exception>,
}

/// The exceptions of a `numerics-exceptions.toml` document, each checked against `inventory`.
fn parse_exceptions(text: &str, inventory: &Inventory) -> Result<Vec<Exception>, crate::Error> {
    let schema_error = |source: Box<dyn std::error::Error + Send + Sync>| crate::Error::Schema {
        what: "numerics-exceptions.toml",
        source,
    };
    let file: ExceptionsFile = toml::from_str(text).map_err(|e| schema_error(e.into()))?;
    if file.schema != "numerics-exceptions.v1" {
        return Err(schema_error(format!("schema {:?}", file.schema).into()));
    }
    for exception in &file.exception {
        let function = exception.function.as_str();
        if !inventory.scored().any(|name| name == function) {
            return Err(crate::Error::invalid("numerics exception fn", function));
        }
        let first = case_number(function, &exception.first);
        let last = case_number(function, &exception.last);
        if !matches!((first, last), (Some(first), Some(last)) if first <= last) {
            let range = format!("{}..={}", exception.first, exception.last);
            return Err(crate::Error::invalid("numerics exception range", &range));
        }
        if !(1..=4).contains(&exception.max_ulps) {
            let max_ulps = exception.max_ulps.to_string();
            return Err(crate::Error::invalid(
                "numerics exception max_ulps",
                &max_ulps,
            ));
        }
        if exception.reason.trim().is_empty() {
            return Err(crate::Error::invalid("numerics exception reason", function));
        }
        if exception.issue.trim().is_empty() {
            return Err(crate::Error::invalid("numerics exception issue", function));
        }
    }
    Ok(file.exception)
}

/// The number of case id `id` of `function`, when it is `<function>#NNNNNN`.
fn case_number(function: &str, id: &str) -> Option<u32> {
    let digits = id.strip_prefix(function)?.strip_prefix('#')?;
    if digits.len() != 6 || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    digits.parse().ok()
}

/// `tests/crosscheck/meta/numerics_inventory.toml`: what PoB calls, and so what the corpus must
/// cover.
#[derive(Deserialize)]
struct Inventory {
    schema: String,
    #[serde(default)]
    function: Vec<Named>,
    #[serde(default)]
    operator: Vec<Named>,
    #[serde(default)]
    format: Vec<Format>,
    #[serde(default)]
    defined: Vec<Named>,
}

#[derive(Deserialize)]
struct Named {
    name: String,
}

#[derive(Deserialize)]
struct Format {
    specifier: String,
}

impl Inventory {
    fn parse(text: &str) -> Result<Self, crate::Error> {
        let schema_error =
            |source: Box<dyn std::error::Error + Send + Sync>| crate::Error::Schema {
                what: "numerics_inventory.toml",
                source,
            };
        let inventory: Self = toml::from_str(text).map_err(|e| schema_error(e.into()))?;
        if inventory.schema != "numerics-inventory.v1" {
            return Err(schema_error(
                format!("schema {:?}", inventory.schema).into(),
            ));
        }
        Ok(inventory)
    }

    /// The functions and operators `l0-numerics` scores.
    fn scored(&self) -> impl Iterator<Item = &str> {
        self.function
            .iter()
            .chain(&self.operator)
            .map(|named| named.name.as_str())
    }

    /// Whether `name` is a helper PoB defines itself.
    fn is_helper(&self, name: &str) -> bool {
        self.defined.iter().any(|named| named.name == name)
    }

    /// Every inventoried name the corpus must have cases for: the scored functions and
    /// operators, and the helpers outside [`HELPERS_WITHOUT_CORPUS`].
    fn required(&self) -> impl Iterator<Item = &str> {
        let helpers = self
            .defined
            .iter()
            .map(|named| named.name.as_str())
            .filter(|name| {
                !HELPERS_WITHOUT_CORPUS
                    .iter()
                    .any(|(exempt, _)| exempt == name)
            });
        self.scored().chain(helpers)
    }
}

/// The helpers PoB defines that the corpus need not cover, each with the reason.
const HELPERS_WITHOUT_CORPUS: &[(&str, &str)] = &[(
    "math.average",
    "takes a table argument, which has no typed form in l0-numerics.v1",
)];

/// The eval kinds the runner scores; both read the one corpus.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// `l0-numerics`: the inventoried functions and operators.
    Numerics,
    /// `l0-helpers`: the helpers PoB defines itself (`[[defined]]`).
    Helpers,
}

impl Kind {
    /// The kind named `name`, if the runner scores it.
    #[must_use]
    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "l0-numerics" => Some(Self::Numerics),
            "l0-helpers" => Some(Self::Helpers),
            _ => None,
        }
    }

    /// The kind's name, as in `kinds.toml`.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Numerics => "l0-numerics",
            Self::Helpers => "l0-helpers",
        }
    }

    fn includes(self, inventory: &Inventory, function: &str) -> bool {
        inventory.is_helper(function) == (self == Self::Helpers)
    }
}

/// How a case scored.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// Every result matches under the exact contract.
    Exact,
    /// A finite result differs within an approved exception, by this many ULPs at most.
    Excepted(u64),
    /// A result differs, or the counts or types differ; the ULP distance when both are finite.
    Fail(Option<u64>),
    /// No implementation exists for the function.
    Unimplemented,
}

/// Scores one case against the exceptions that cover it.
#[must_use]
pub fn score(case: &Case, exceptions: &[Exception]) -> Verdict {
    let Some(actual) = evaluate(&case.function, &case.args) else {
        return Verdict::Unimplemented;
    };
    let Some(actual) = actual else {
        return Verdict::Fail(None);
    };
    if actual.len() != case.results.len() {
        return Verdict::Fail(None);
    }
    let bound = exceptions
        .iter()
        .filter(|e| e.covers(case))
        .map(|e| e.max_ulps)
        .max();
    let mut worst = 0;
    for (expected, actual) in case.results.iter().zip(&actual) {
        match result_distance(expected, actual) {
            Some(0) => {}
            Some(ulps) if bound.is_some_and(|bound| ulps <= bound) => worst = worst.max(ulps),
            distance => return Verdict::Fail(distance),
        }
    }
    if worst == 0 {
        Verdict::Exact
    } else {
        Verdict::Excepted(worst)
    }
}

/// `Some(0)` for a match under the exact contract, `Some(ulps)` for two finite non-zero doubles
/// of one sign that differ, `None` for anything else.
fn result_distance(expected: &Typed, actual: &Typed) -> Option<u64> {
    match (expected, actual) {
        (Typed::F64(e), Typed::F64(a)) if e.is_nan() => a.is_nan().then_some(0),
        (Typed::F64(e), Typed::F64(a)) if e.to_bits() == a.to_bits() => Some(0),
        (Typed::F64(e), Typed::F64(a)) => {
            let comparable = e.is_finite()
                && a.is_finite()
                && *e != 0.0
                && *a != 0.0
                && e.is_sign_negative() == a.is_sign_negative();
            comparable.then(|| u64::try_from(ulp_distance(*e, *a)).unwrap_or(u64::MAX))
        }
        _ => (expected == actual).then_some(0),
    }
}

/// The per-function tally of a run.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Score {
    /// Cases scored.
    pub cases: u64,
    /// Cases matching exactly.
    pub exact: u64,
    /// Cases matching within an approved exception.
    pub excepted: u64,
    /// The largest ULP distance seen, over excepted and failed finite results.
    pub max_ulps: u64,
    /// Ids of failed cases.
    pub failures: Vec<String>,
    /// Whether the function has no implementation; then nothing else is counted.
    pub unimplemented: bool,
}

/// A run in progress: the scores so far, and what the corpus has covered.
struct Run<'a> {
    exceptions: &'a [Exception],
    used: Vec<bool>,
    formats: BTreeSet<String>,
    last_case: BTreeMap<String, u32>,
    scores: BTreeMap<String, Score>,
}

impl<'a> Run<'a> {
    fn new(exceptions: &'a [Exception]) -> Self {
        Self {
            exceptions,
            used: vec![false; exceptions.len()],
            formats: BTreeSet::new(),
            last_case: BTreeMap::new(),
            scores: BTreeMap::new(),
        }
    }

    /// Adds every case of `lines`, one JSON case per line; each function's ids must be
    /// `<fn>#NNNNNN` and increase.
    fn tally(&mut self, lines: &str) -> Result<(), crate::Error> {
        for line in lines.lines() {
            let case: Case = serde_json::from_str(line).map_err(|source| crate::Error::Schema {
                what: "l0-numerics case",
                source: source.into(),
            })?;
            let number = case_number(&case.function, &case.id)
                .filter(|&number| self.last_case.get(&case.function) < Some(&number))
                .ok_or_else(|| crate::Error::invalid("numerics case id", &case.id))?;
            self.last_case.insert(case.function.clone(), number);
            for (used, exception) in self.used.iter_mut().zip(self.exceptions) {
                *used |= exception.covers(&case);
            }
            if case.function == "string.format"
                && let Some(Typed::Str(specifier)) = case.args.first()
            {
                self.formats.insert(specifier.clone());
            }
            let verdict = score(&case, self.exceptions);
            let entry = self.scores.entry(case.function).or_default();
            entry.cases += 1;
            match verdict {
                Verdict::Exact => entry.exact += 1,
                Verdict::Excepted(ulps) => {
                    entry.excepted += 1;
                    entry.max_ulps = entry.max_ulps.max(ulps);
                }
                Verdict::Fail(ulps) => {
                    entry.max_ulps = entry.max_ulps.max(ulps.unwrap_or(0));
                    entry.failures.push(case.id);
                }
                Verdict::Unimplemented => entry.unimplemented = true,
            }
        }
        Ok(())
    }

    /// The scores of `kind`'s functions, once the corpus is checked against `inventory`: every
    /// scored function and operator, every helper but those in [`HELPERS_WITHOUT_CORPUS`] and
    /// every format conversion has cases, every corpus function is inventoried, only helpers
    /// are unimplemented, and every exception covers a case.
    fn finish(
        mut self,
        inventory: &Inventory,
        kind: Kind,
    ) -> Result<BTreeMap<String, Score>, crate::Error> {
        for (function, score) in &self.scores {
            let helper = inventory.is_helper(function);
            if !helper && !inventory.scored().any(|name| name == function) {
                return Err(crate::Error::invalid("numerics corpus fn", function));
            }
            if score.unimplemented && !helper {
                return Err(crate::Error::invalid("numerics implementation", function));
            }
        }
        if let Some(name) = inventory
            .required()
            .find(|name| !self.scores.contains_key(*name))
        {
            return Err(crate::Error::invalid("numerics coverage", name));
        }
        if let Some(format) = inventory
            .format
            .iter()
            .find(|format| !self.formats.contains(&format.specifier))
        {
            return Err(crate::Error::invalid(
                "numerics coverage",
                &format.specifier,
            ));
        }
        if let Some((_, exception)) = self
            .used
            .iter()
            .zip(self.exceptions)
            .find(|(used, _)| !**used)
        {
            let range = format!("{}..={}", exception.first, exception.last);
            return Err(crate::Error::invalid("numerics exception coverage", &range));
        }
        self.scores
            .retain(|function, _| kind.includes(inventory, function));
        Ok(self.scores)
    }
}

/// The per-function scores of `kind` in the corpus `files`, each one JSON case per line, against
/// the exceptions document `exceptions` and the inventory document `inventory`.
fn score_corpus(
    inventory: &str,
    exceptions: &str,
    files: &[String],
    kind: Kind,
) -> Result<BTreeMap<String, Score>, crate::Error> {
    let inventory = Inventory::parse(inventory)?;
    let exceptions = parse_exceptions(exceptions, &inventory)?;
    let mut run = Run::new(&exceptions);
    for file in files {
        run.tally(file)?;
    }
    run.finish(&inventory, kind)
}

/// The corpus directory `cargo xtask harness run gen_numerics` writes, under the repository root.
pub const CORPUS_DIR: &str = ".cache/harness/gen_numerics";
/// The approved numerics exceptions, under the repository root.
pub const EXCEPTIONS: &str = "tests/crosscheck/numerics-exceptions.toml";
/// The numerics inventory `cargo xtask numerics-scan` writes, under the repository root.
pub const INVENTORY: &str = "tests/crosscheck/meta/numerics_inventory.toml";
/// Failed ids a [`report`] line shows.
const SHOWN_FAILURES: usize = 10;

/// The per-function scores of `kind` over every `*.jsonl` file in [`CORPUS_DIR`] under `root`,
/// against [`EXCEPTIONS`]. The whole corpus is checked against [`INVENTORY`] whatever the kind.
/// Files are read in name order.
///
/// # Errors
///
/// [`crate::Error::Io`] when a file cannot be read, [`crate::Error::Schema`] for a malformed
/// document or corpus line, and [`crate::Error::Invalid`] for an exception, case id or corpus
/// that the inventory does not support.
pub fn score_repo(root: &Path, kind: Kind) -> Result<BTreeMap<String, Score>, crate::Error> {
    let read = |path: &Path| {
        fs::read_to_string(path)
            .map_err(|e| crate::Error::io(format!("reading {}", path.display()), e))
    };
    let dir = root.join(CORPUS_DIR);
    let listing = |e| crate::Error::io(format!("listing {}", dir.display()), e);
    let mut paths = fs::read_dir(&dir)
        .map_err(listing)?
        .map(|entry| entry.map(|entry| entry.path()))
        .collect::<Result<Vec<_>, _>>()
        .map_err(listing)?;
    paths.retain(|path| path.extension().is_some_and(|ext| ext == "jsonl"));
    paths.sort();
    let files = paths
        .iter()
        .map(|path| read(path))
        .collect::<Result<Vec<_>, _>>()?;
    score_corpus(
        &read(&root.join(INVENTORY))?,
        &read(&root.join(EXCEPTIONS))?,
        &files,
        kind,
    )
}

/// The number of cases that keep a run from passing: every failed case, and every case of an
/// unimplemented function.
#[must_use]
pub fn failed(scores: &BTreeMap<String, Score>) -> u64 {
    scores
        .values()
        .map(|score| {
            if score.unimplemented {
                score.cases
            } else {
                u64::try_from(score.failures.len()).unwrap_or(u64::MAX)
            }
        })
        .sum()
}

/// One line per function: cases, exact matches, excepted matches, max ULPs, failures and a
/// status (`pass`, `unimplemented`, or `FAIL` with the first failed ids), under a header line.
#[must_use]
pub fn report(scores: &BTreeMap<String, Score>) -> String {
    let mut out = format!(
        "{:<20} {:>6} {:>6} {:>8} {:>8} {:>6}  status\n",
        "fn", "cases", "exact", "excepted", "max_ulps", "failed"
    );
    for (function, score) in scores {
        let status = if score.unimplemented {
            "unimplemented".to_owned()
        } else if score.failures.is_empty() {
            "pass".to_owned()
        } else {
            let shown: Vec<&str> = score
                .failures
                .iter()
                .take(SHOWN_FAILURES)
                .map(String::as_str)
                .collect();
            format!("FAIL {}", shown.join(" "))
        };
        out.push_str(&format!(
            "{function:<20} {:>6} {:>6} {:>8} {:>8} {:>6}  {status}\n",
            score.cases,
            score.exact,
            score.excepted,
            score.max_ulps,
            score.failures.len()
        ));
    }
    out
}

/// The results of `function` on `args`: `None` when there is no implementation, `Some(None)`
/// when the arguments do not fit it.
fn evaluate(function: &str, args: &[Typed]) -> Option<Option<Vec<Typed>>> {
    let unary = |op: fn(f64) -> f64| Some(numbers(args).and_then(|n| fold1(&n, op)));
    let binary = |op: fn(f64, f64) -> f64| Some(pair(args).and_then(|(a, b)| num(op(a, b))));
    let fold = |op: fn(f64, f64) -> f64| Some(numbers(args).and_then(|n| fold_left(&n, op)));
    let bits = |op: fn(i32, i32) -> i32| Some(numbers(args).and_then(|n| fold_bits(&n, op)));
    match function {
        "math.floor" => unary(lua::floor),
        "math.ceil" => unary(lua::ceil),
        "math.abs" => unary(lua::abs),
        "math.sqrt" => unary(lua::sqrt),
        "math.sin" => unary(lua::sin),
        "math.cos" => unary(lua::cos),
        "math.tan" => unary(lua::tan),
        "math.rad" => unary(lua::rad),
        "op.unm" => unary(|x| -x),
        "NOT64" => unary(lua::not64),
        "bit.bnot" => unary(|x| f64::from(!lua::tobit(x))),
        "bit.tobit" => unary(|x| f64::from(lua::tobit(x))),
        "math.modf" => Some(single(args).map(|x| {
            let (integral, fraction) = lua::modf(x);
            vec![Typed::F64(integral), Typed::F64(fraction)]
        })),
        "math.log" => Some(match args {
            [Typed::F64(x)] => num(lua::log(*x)),
            _ => pair(args).and_then(|(x, base)| num(lua::log_base(x, base))),
        }),
        "math.pow" | "op.pow" => binary(lua::pow),
        "math.atan2" => binary(lua::atan2),
        "op.add" => binary(|a, b| a + b),
        "op.sub" => binary(|a, b| a - b),
        "op.mul" => binary(|a, b| a * b),
        "op.div" => binary(|a, b| a / b),
        "op.mod" => binary(lua::modulo),
        "bit.lshift" => binary(|x, n| f64::from(lua::lshift(lua::tobit(x), lua::tobit(n)))),
        "bit.rshift" => binary(|x, n| f64::from(lua::rshift(lua::tobit(x), lua::tobit(n)))),
        "math.min" => fold(lua::min),
        "math.max" => fold(lua::max),
        "AND64" => fold(lua::and64),
        "OR64" => fold(lua::or64),
        "bit.band" => bits(|a, b| a & b),
        "bit.bor" => bits(|a, b| a | b),
        "bit.bxor" => bits(|a, b| a ^ b),
        "tonumber" => Some(tonumber(args)),
        "pairs" => Some(match args {
            [Typed::Str(ops)] => pairs_order(ops),
            _ => None,
        }),
        "tostring" => Some(match args {
            [Typed::F64(x)] | [Typed::F64(x), _] => Some(vec![Typed::Str(lua::tostring(*x))]),
            _ => None,
        }),
        "string.format" => Some(match args {
            [Typed::Str(spec), Typed::F64(x)] => Conversion::parse(spec)
                .map(|conversion| vec![Typed::Str(lua::format(conversion, *x))]),
            _ => None,
        }),
        _ => evaluate_helper(function, args),
    }
}

/// [`evaluate`] for the helpers PoB defines. A helper's optional second argument may be absent
/// or `nil`.
fn evaluate_helper(function: &str, args: &[Typed]) -> Option<Option<Vec<Typed>>> {
    let optional = optional_second(args);
    let places = |whole: fn(f64) -> f64, scaled: fn(f64, f64) -> f64| {
        Some(optional.and_then(|(x, places)| num(places.map_or(whole(x), |p| scaled(x, p)))))
    };
    let split = |whole: fn(f64) -> (f64, f64), scaled: fn(f64, f64) -> f64| {
        Some(optional.map(|(x, places)| match places {
            None => {
                let (integral, fraction) = whole(x);
                vec![Typed::F64(integral), Typed::F64(fraction)]
            }
            Some(p) => vec![Typed::F64(scaled(x, p))],
        }))
    };
    let step = |op: fn(f64, f64) -> f64| {
        Some(optional.and_then(|(x, base)| num(op(x, base.unwrap_or(1.0)))))
    };
    match function {
        "round" => places(helpers::round, helpers::round_to),
        "floor" => places(helpers::floor, helpers::floor_to),
        "roundSymmetric" => places(helpers::round_symmetric, helpers::round_symmetric_to),
        "ceilSymmetric" => places(helpers::ceil_symmetric, helpers::ceil_symmetric_to),
        "floorSymmetric" => split(helpers::floor_symmetric, helpers::floor_symmetric_to),
        "alwaysPositiveRound" => split(
            helpers::always_positive_round,
            helpers::always_positive_round_to,
        ),
        "ceil_b" => step(helpers::ceil_to_multiple),
        "floor_b" => step(helpers::floor_to_multiple),
        "triangular" => Some(single(args).and_then(|n| num(helpers::triangular(n)))),
        _ => None,
    }
}

/// The `pairs` case of `ops`: its stores applied to a fresh table, `k` storing `true` and `!k`
/// storing `nil`, then the keys in `pairs()` order and those of its `copyTable` copy.
fn pairs_order(ops: &str) -> Option<Vec<Typed>> {
    let mut table = LuaTable::new();
    for op in ops.split(' ').filter(|op| !op.is_empty()) {
        match op.strip_prefix('!') {
            Some(key) => table.store_nil(key.parse().ok()?),
            None => table.insert(op.parse().ok()?),
        }
        .ok()?;
    }
    let copy = table.copied().ok()?;
    let joined = |table: &LuaTable| {
        table
            .keys()
            .map(|key| key.to_string())
            .collect::<Vec<_>>()
            .join(" ")
    };
    Some(vec![Typed::Str(joined(&table)), Typed::Str(joined(&copy))])
}

/// `(x)`, `(x, nil)` or `(x, y)`, as `x` and the optional `y`.
fn optional_second(args: &[Typed]) -> Option<(f64, Option<f64>)> {
    match args {
        [Typed::F64(x)] | [Typed::F64(x), Typed::Nil] => Some((*x, None)),
        [Typed::F64(x), Typed::F64(y)] => Some((*x, Some(*y))),
        _ => None,
    }
}

fn tonumber(args: &[Typed]) -> Option<Vec<Typed>> {
    let result = match args {
        [value] | [value, Typed::F64(10.0)] => lua::tonumber(scalar(value)),
        [Typed::Str(text), Typed::F64(base)] => {
            let radix = Radix::new(integer(*base)?)?;
            lua::tonumber_in_base(text.as_bytes(), radix)
        }
        _ => return None,
    };
    Some(vec![result.map_or(Typed::Nil, Typed::F64)])
}

fn scalar(value: &Typed) -> Scalar<'_> {
    match value {
        Typed::F64(x) => Scalar::Number(*x),
        Typed::Str(text) => Scalar::String(text.as_bytes()),
        Typed::Bool(value) => Scalar::Boolean(*value),
        Typed::Nil => Scalar::Nil,
    }
}

/// `x` as a `u32` when it is one exactly.
fn integer(x: f64) -> Option<u32> {
    if x.fract() != 0.0 || !(0.0..=f64::from(u32::MAX)).contains(&x) {
        return None;
    }
    #[expect(
        clippy::cast_possible_truncation,
        reason = "x is an integer in the u32 range, checked above"
    )]
    let n = x as u32;
    Some(n)
}

fn num(x: f64) -> Option<Vec<Typed>> {
    Some(vec![Typed::F64(x)])
}

fn numbers(args: &[Typed]) -> Option<Vec<f64>> {
    args.iter()
        .map(|arg| match arg {
            Typed::F64(x) => Some(*x),
            _ => None,
        })
        .collect()
}

fn single(args: &[Typed]) -> Option<f64> {
    match args {
        [Typed::F64(x)] => Some(*x),
        _ => None,
    }
}

fn pair(args: &[Typed]) -> Option<(f64, f64)> {
    match args {
        [Typed::F64(a), Typed::F64(b)] => Some((*a, *b)),
        _ => None,
    }
}

fn fold1(args: &[f64], op: fn(f64) -> f64) -> Option<Vec<Typed>> {
    match args {
        [x] => num(op(*x)),
        _ => None,
    }
}

fn fold_left(args: &[f64], op: fn(f64, f64) -> f64) -> Option<Vec<Typed>> {
    let (first, rest) = args.split_first()?;
    num(rest.iter().fold(*first, |acc, &x| op(acc, x)))
}

fn fold_bits(args: &[f64], op: fn(i32, i32) -> i32) -> Option<Vec<Typed>> {
    let (first, rest) = args.split_first()?;
    let folded = rest
        .iter()
        .fold(lua::tobit(*first), |acc, &x| op(acc, lua::tobit(x)));
    num(f64::from(folded))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn case(line: &str) -> Case {
        serde_json::from_str(line).unwrap()
    }

    fn pow_case(result: &str) -> Case {
        case(&format!(
            r#"{{"args":[{{"t":"f64","v":"4000000000000000"}},{{"t":"f64","v":"4008000000000000"}}],"fn":"math.pow","id":"math.pow#000007","results":[{{"class":"finite","t":"f64","v":"{result}"}}]}}"#
        ))
    }

    fn exception(max_ulps: u64, first: &str, last: &str) -> Exception {
        Exception {
            function: "math.pow".to_owned(),
            max_ulps,
            first: first.to_owned(),
            last: last.to_owned(),
            reason: "measured".to_owned(),
            issue: "#1".to_owned(),
        }
    }

    #[test]
    fn score_exact_results_pass() {
        let modf = case(
            r#"{"args":[{"t":"f64","v":"c004000000000000"}],"fn":"math.modf","id":"math.modf#000001","results":[{"class":"finite","t":"f64","v":"c000000000000000"},{"class":"finite","t":"f64","v":"bfe0000000000000"}]}"#,
        );
        assert_eq!(score(&modf, &[]), Verdict::Exact);
        let nil = case(
            r#"{"args":[{"t":"str","v":"abc"}],"fn":"tonumber","id":"tonumber#000001","results":[{"t":"nil"}]}"#,
        );
        assert_eq!(score(&nil, &[]), Verdict::Exact);
        assert_eq!(score(&pow_case("4020000000000000"), &[]), Verdict::Exact);
    }

    #[test]
    fn score_nan_matches_any_nan_and_zero_sign_is_exact() {
        let nan = case(
            r#"{"args":[{"t":"f64","v":"fff8000000000000"}],"fn":"math.sqrt","id":"math.sqrt#000001","results":[{"class":"nan","t":"f64","v":"7ff8000000000001"}]}"#,
        );
        assert_eq!(score(&nan, &[]), Verdict::Exact);
        let zero = case(
            r#"{"args":[{"t":"f64","v":"8000000000000000"}],"fn":"op.unm","id":"op.unm#000001","results":[{"class":"zero","t":"f64","v":"8000000000000000"}]}"#,
        );
        assert_eq!(score(&zero, &[]), Verdict::Fail(None));
    }

    #[test]
    fn score_result_count_and_type_mismatches_fail() {
        let one_result = case(
            r#"{"args":[{"t":"f64","v":"4004000000000000"}],"fn":"math.modf","id":"math.modf#000001","results":[{"class":"finite","t":"f64","v":"4000000000000000"}]}"#,
        );
        assert_eq!(score(&one_result, &[]), Verdict::Fail(None));
        let string_result = case(
            r#"{"args":[{"t":"str","v":"1"}],"fn":"tonumber","id":"tonumber#000001","results":[{"t":"str","v":"1"}]}"#,
        );
        assert_eq!(score(&string_result, &[]), Verdict::Fail(None));
        let bad_args = case(
            r#"{"args":[{"t":"bool","v":true}],"fn":"math.floor","id":"math.floor#000001","results":[{"class":"zero","t":"f64","v":"0000000000000000"}]}"#,
        );
        assert_eq!(score(&bad_args, &[]), Verdict::Fail(None));
    }

    /// A case of helper `function` on `args`, with PoB's results `results`, as typed JSON.
    fn helper_case(function: &str, args: &str, results: &str) -> Case {
        case(&format!(
            r#"{{"args":[{args}],"fn":"{function}","id":"{function}#000001","results":[{results}]}}"#
        ))
    }

    const MINUS_2_5: &str = r#"{"t":"f64","v":"c004000000000000"}"#;
    const MINUS_2: &str = r#"{"t":"f64","v":"c000000000000000"}"#;
    const MINUS_HALF: &str = r#"{"t":"f64","v":"bfe0000000000000"}"#;
    const ONE: &str = r#"{"t":"f64","v":"3ff0000000000000"}"#;
    const NIL: &str = r#"{"t":"nil"}"#;

    #[test]
    fn score_helpers_treat_a_nil_second_argument_as_absent() {
        for args in [MINUS_2_5.to_owned(), format!("{MINUS_2_5},{NIL}")] {
            let round = helper_case("round", &args, MINUS_2);
            assert_eq!(score(&round, &[]), Verdict::Exact, "{args}");
            let floor_b = helper_case("floor_b", &args, r#"{"t":"f64","v":"c008000000000000"}"#);
            assert_eq!(score(&floor_b, &[]), Verdict::Exact, "{args}");
            let split = helper_case("floorSymmetric", &args, &format!("{MINUS_2},{MINUS_HALF}"));
            assert_eq!(score(&split, &[]), Verdict::Exact, "{args}");
        }
    }

    #[test]
    fn score_split_helpers_give_one_result_with_places() {
        let args = format!("{MINUS_2_5},{ONE}");
        let one = helper_case(
            "floorSymmetric",
            &args,
            r#"{"t":"f64","v":"c004000000000000"}"#,
        );
        assert_eq!(score(&one, &[]), Verdict::Exact);
        let two = helper_case("alwaysPositiveRound", &args, &format!("{MINUS_2_5},{NIL}"));
        assert_eq!(score(&two, &[]), Verdict::Fail(None));
    }

    #[test]
    fn score_helpers_reject_arguments_they_do_not_take() {
        let text = r#"{"t":"str","v":"2"}"#;
        for (function, args) in [
            ("round", format!("{MINUS_2_5},{text}")),
            ("ceil_b", format!("{MINUS_2_5},{ONE},{ONE}")),
            ("triangular", format!("{MINUS_2_5},{NIL}")),
            ("ceilSymmetric", String::new()),
        ] {
            let case = helper_case(function, &args, MINUS_2);
            assert_eq!(score(&case, &[]), Verdict::Fail(None), "{function}({args})");
        }
    }

    fn pairs_case(ops: &str, order: &str, copied: &str) -> Case {
        helper_case(
            "pairs",
            &format!(r#"{{"t":"str","v":"{ops}"}}"#),
            &format!(r#"{{"t":"str","v":"{order}"}},{{"t":"str","v":"{copied}"}}"#),
        )
    }

    // Orders from the harness LuaJIT.
    #[test]
    fn score_pairs_passes_luajit_order_and_fails_another() {
        let exact = pairs_case("54447 4203 9485", "4203 54447 9485", "54447 4203 9485");
        assert_eq!(score(&exact, &[]), Verdict::Exact);
        let cleared = pairs_case("1 !1 !2", "", "");
        assert_eq!(score(&cleared, &[]), Verdict::Exact);
        let sorted = pairs_case("54447 4203 9485", "4203 9485 54447", "54447 4203 9485");
        assert_eq!(score(&sorted, &[]), Verdict::Fail(None));
    }

    #[test]
    fn score_pairs_rejects_malformed_stores() {
        for ops in ["x", "!", "1.5", "2147483648"] {
            assert_eq!(
                score(&pairs_case(ops, "", ""), &[]),
                Verdict::Fail(None),
                "{ops}"
            );
        }
    }

    #[test]
    fn score_finite_difference_passes_only_inside_an_exception() {
        let off_by_one = pow_case("4020000000000001");
        assert_eq!(score(&off_by_one, &[]), Verdict::Fail(Some(1)));
        let covering = exception(1, "math.pow#000001", "math.pow#000007");
        assert_eq!(score(&off_by_one, &[covering]), Verdict::Excepted(1));
        let too_tight = exception(0, "math.pow#000001", "math.pow#000007");
        assert_eq!(score(&off_by_one, &[too_tight]), Verdict::Fail(Some(1)));
        let other_ids = exception(1, "math.pow#000008", "math.pow#000009");
        assert_eq!(score(&off_by_one, &[other_ids]), Verdict::Fail(Some(1)));
        let infinite = pow_case("7ff0000000000000");
        let wide = exception(u64::MAX, "math.pow#000001", "math.pow#000009");
        assert_eq!(score(&infinite, &[wide]), Verdict::Fail(None));
    }

    const INVENTORY_DOC: &str = "schema = \"numerics-inventory.v1\"\n\
        [[function]]\nname = \"math.floor\"\nreferences = 1\n\
        [[function]]\nname = \"string.format\"\n\
        [[format]]\nspecifier = \"%d\"\n\
        [[defined]]\nname = \"round\"\n\
        [[defined]]\nname = \"math.average\"\n";
    const NO_EXCEPTIONS: &str = "schema = \"numerics-exceptions.v1\"\n";

    /// `math.floor(1.5)` as case `id`, with PoB's result `result`.
    fn floor_line(id: &str, result: &str) -> String {
        format!(
            r#"{{"args":[{{"t":"f64","v":"3ff8000000000000"}}],"fn":"math.floor","id":"{id}","results":[{{"class":"finite","t":"f64","v":"{result}"}}]}}"#
        )
    }

    /// A corpus covering `INVENTORY_DOC`: two exact `math.floor` cases, `%d`, and a helper.
    fn corpus() -> Vec<String> {
        let format = r#"{"args":[{"t":"str","v":"%d"},{"t":"f64","v":"3ff0000000000000"}],"fn":"string.format","id":"string.format#000001","results":[{"t":"str","v":"1"}]}"#;
        let round = r#"{"args":[{"t":"f64","v":"3ff8000000000000"}],"fn":"round","id":"round#000001","results":[{"class":"finite","t":"f64","v":"4000000000000000"}]}"#;
        vec![
            format!(
                "{}\n{}\n",
                floor_line("math.floor#000001", "3ff0000000000000"),
                floor_line("math.floor#000003", "3ff0000000000000")
            ),
            format!("{format}\n{round}\n"),
        ]
    }

    fn exceptions(entry: &str) -> String {
        format!("{NO_EXCEPTIONS}[[exception]]\n{entry}")
    }

    fn invalid_field<T: std::fmt::Debug>(result: Result<T, crate::Error>) -> &'static str {
        match result {
            Err(crate::Error::Invalid { field, .. }) => field,
            other => panic!("expected an Invalid error, got {other:?}"),
        }
    }

    #[test]
    fn score_corpus_numerics_kind_scores_each_fn_except_helpers() {
        let scores = score_corpus(INVENTORY_DOC, NO_EXCEPTIONS, &corpus(), Kind::Numerics).unwrap();
        let functions: Vec<&str> = scores.keys().map(String::as_str).collect();
        assert_eq!(functions, ["math.floor", "string.format"]);
        assert_eq!(scores["math.floor"].exact, 2);
        assert_eq!(scores["string.format"].exact, 1);
        assert_eq!(failed(&scores), 0);
    }

    #[test]
    fn score_corpus_helpers_kind_scores_helpers_and_fails_unimplemented_ones() {
        let scores = score_corpus(INVENTORY_DOC, NO_EXCEPTIONS, &corpus(), Kind::Helpers).unwrap();
        let functions: Vec<&str> = scores.keys().map(String::as_str).collect();
        assert_eq!(functions, ["round"]);
        assert_eq!(scores["round"].exact, 1);
        assert_eq!(failed(&scores), 0);
        let mut files = corpus();
        files.push(
            r#"{"args":[{"t":"f64","v":"3ff8000000000000"}],"fn":"math.average","id":"math.average#000001","results":[{"class":"finite","t":"f64","v":"3ff8000000000000"}]}"#.to_owned(),
        );
        let scores = score_corpus(INVENTORY_DOC, NO_EXCEPTIONS, &files, Kind::Helpers).unwrap();
        let average = &scores["math.average"];
        assert!(average.unimplemented && average.failures.is_empty() && average.exact == 0);
        assert_eq!(failed(&scores), 1);
        let report = report(&scores);
        assert!(report.lines().nth(1).unwrap().ends_with("unimplemented"));
    }

    #[test]
    fn score_corpus_rejects_an_inventoried_fn_or_format_without_cases() {
        let mut no_floor = corpus();
        no_floor[0] = String::new();
        let result = score_corpus(INVENTORY_DOC, NO_EXCEPTIONS, &no_floor, Kind::Numerics);
        assert_eq!(invalid_field(result), "numerics coverage");
        let operator = format!("{INVENTORY_DOC}[[operator]]\nname = \"op.add\"\nsymbol = \"+\"\n");
        let result = score_corpus(&operator, NO_EXCEPTIONS, &corpus(), Kind::Numerics);
        assert_eq!(invalid_field(result), "numerics coverage");
        let format = format!("{INVENTORY_DOC}[[format]]\nspecifier = \"%g\"\n");
        let result = score_corpus(&format, NO_EXCEPTIONS, &corpus(), Kind::Numerics);
        assert_eq!(invalid_field(result), "numerics coverage");
    }

    #[test]
    fn score_corpus_rejects_a_helper_without_cases_unless_exempt() {
        let mut files = corpus();
        files[1] = files[1].lines().next().unwrap().to_owned();
        for kind in [Kind::Numerics, Kind::Helpers] {
            let result = score_corpus(INVENTORY_DOC, NO_EXCEPTIONS, &files, kind);
            assert_eq!(invalid_field(result), "numerics coverage", "{kind:?}");
        }
        let missing = match score_corpus(INVENTORY_DOC, NO_EXCEPTIONS, &files, Kind::Helpers) {
            Err(crate::Error::Invalid { value, .. }) => value,
            other => panic!("expected an Invalid error, got {other:?}"),
        };
        assert_eq!(missing, "round");
    }

    #[test]
    fn score_corpus_rejects_an_unimplemented_fn_that_is_not_a_helper() {
        let inventory = format!("{INVENTORY_DOC}[[function]]\nname = \"math.exp\"\n");
        let mut files = corpus();
        files.push(
            r#"{"args":[{"t":"f64","v":"0000000000000000"}],"fn":"math.exp","id":"math.exp#000001","results":[{"class":"zero","t":"f64","v":"0000000000000000"}]}"#.to_owned(),
        );
        let result = score_corpus(&inventory, NO_EXCEPTIONS, &files, Kind::Numerics);
        assert_eq!(invalid_field(result), "numerics implementation");
    }

    #[test]
    fn score_corpus_rejects_a_corpus_fn_missing_from_the_inventory() {
        let mut files = corpus();
        files.push(
            r#"{"args":[{"t":"f64","v":"3ff8000000000000"}],"fn":"math.ceil","id":"math.ceil#000001","results":[{"class":"finite","t":"f64","v":"4000000000000000"}]}"#.to_owned(),
        );
        let result = score_corpus(INVENTORY_DOC, NO_EXCEPTIONS, &files, Kind::Numerics);
        assert_eq!(invalid_field(result), "numerics corpus fn");
    }

    #[test]
    fn score_corpus_rejects_duplicate_out_of_order_and_malformed_case_ids() {
        let exact = "3ff0000000000000";
        for ids in [
            ["math.floor#000002", "math.floor#000001"],
            ["math.floor#000001", "math.floor#000001"],
            ["math.floor#000001", "math.floor#2"],
            ["math.floor#000001", "math.ceil#000002"],
        ] {
            let mut files = corpus();
            files[0] = format!(
                "{}\n{}\n",
                floor_line(ids[0], exact),
                floor_line(ids[1], exact)
            );
            let result = score_corpus(INVENTORY_DOC, NO_EXCEPTIONS, &files, Kind::Numerics);
            assert_eq!(invalid_field(result), "numerics case id", "{ids:?}");
        }
        let mut later_file = corpus();
        later_file.push(floor_line("math.floor#000002", exact));
        let result = score_corpus(INVENTORY_DOC, NO_EXCEPTIONS, &later_file, Kind::Numerics);
        assert_eq!(invalid_field(result), "numerics case id");
        let malformed = score_corpus(
            INVENTORY_DOC,
            NO_EXCEPTIONS,
            &["{}".to_owned()],
            Kind::Numerics,
        );
        assert!(matches!(malformed, Err(crate::Error::Schema { .. })));
    }

    #[test]
    fn exceptions_must_be_well_formed_and_cover_a_case() {
        let valid = "fn = \"math.floor\"\nmax_ulps = 1\nfirst = \"math.floor#000001\"\n\
                     last = \"math.floor#000002\"\nreason = \"measured\"\nissue = \"#1\"\n";
        assert!(score_corpus(INVENTORY_DOC, &exceptions(valid), &corpus(), Kind::Numerics).is_ok());
        let gap = valid.replace("000001", "000002");
        let result = score_corpus(INVENTORY_DOC, &exceptions(&gap), &corpus(), Kind::Numerics);
        assert_eq!(invalid_field(result), "numerics exception coverage");
        let inventory = Inventory::parse(INVENTORY_DOC).unwrap();
        for (bad, field) in [
            (
                valid.replace("\"math.floor\"", "\"math.pow\""),
                "numerics exception fn",
            ),
            (
                valid.replace("\"math.floor\"", "\"round\""),
                "numerics exception fn",
            ),
            (valid.replace("#000001", "#1"), "numerics exception range"),
            (
                valid.replace("\"math.floor#000002", "\"math.ceil#000002"),
                "numerics exception range",
            ),
            (
                valid.replace("000001", "000003"),
                "numerics exception range",
            ),
            (
                valid.replace("max_ulps = 1", "max_ulps = 0"),
                "numerics exception max_ulps",
            ),
            (
                valid.replace("max_ulps = 1", "max_ulps = 5"),
                "numerics exception max_ulps",
            ),
            (
                valid.replace("\"measured\"", "\" \""),
                "numerics exception reason",
            ),
            (valid.replace("\"#1\"", "\"\""), "numerics exception issue"),
        ] {
            let result = parse_exceptions(&exceptions(&bad), &inventory);
            assert_eq!(invalid_field(result), field, "{bad}");
        }
        for bad in [
            "schema = \"numerics-exceptions.v2\"\n".to_owned(),
            format!("{NO_EXCEPTIONS}extra = 1\n"),
            exceptions("fn = \"math.floor\"\n"),
        ] {
            assert!(matches!(
                parse_exceptions(&bad, &inventory),
                Err(crate::Error::Schema { .. })
            ));
        }
    }

    #[test]
    fn the_checked_in_inventory_parses() {
        let inventory = Inventory::parse(include_str!(
            "../../../tests/crosscheck/meta/numerics_inventory.toml"
        ))
        .unwrap();
        assert!(inventory.scored().any(|name| name == "math.floor"));
        assert!(inventory.is_helper("round") && !inventory.is_helper("math.floor"));
        assert!(!inventory.format.is_empty());
        assert!(Inventory::parse("schema = \"numerics-inventory.v2\"\n").is_err());
    }

    #[test]
    fn score_repo_reads_jsonl_files_and_report_lists_each_fn() {
        let root = std::env::temp_dir().join(format!("tc-l0-numerics-{}", std::process::id()));
        let corpus_dir = root.join(CORPUS_DIR);
        fs::create_dir_all(&corpus_dir).unwrap();
        fs::create_dir_all(root.join("tests/crosscheck/meta")).unwrap();
        fs::write(root.join(EXCEPTIONS), NO_EXCEPTIONS).unwrap();
        fs::write(root.join(INVENTORY), INVENTORY_DOC).unwrap();
        let mut files = corpus();
        files[0] = format!("{}\n", floor_line("math.floor#000001", "4000000000000000"));
        for (name, text) in ["math.floor.jsonl", "rest.jsonl"].iter().zip(&files) {
            fs::write(corpus_dir.join(name), text).unwrap();
        }
        fs::write(corpus_dir.join("notes.txt"), "not a corpus file").unwrap();
        let scores = score_repo(&root, Kind::Numerics).unwrap();
        fs::remove_dir_all(&root).unwrap();
        assert_eq!(failed(&scores), 1);
        let report = report(&scores);
        let lines: Vec<&str> = report.lines().collect();
        assert_eq!(lines.len(), 3);
        assert!(lines[0].starts_with("fn "));
        assert!(lines[1].starts_with("math.floor "));
        assert!(lines[1].ends_with("FAIL math.floor#000001"));
        assert!(lines[2].ends_with("pass"));
        assert!(matches!(
            score_repo(Path::new("/nonexistent"), Kind::Numerics),
            Err(crate::Error::Io { .. })
        ));
    }

    #[test]
    fn typed_values_reject_malformed_encodings() {
        for bad in [
            r#"{"t":"f64","v":"3ff"}"#,
            r#"{"t":"f64","v":"zzzzzzzzzzzzzzzz"}"#,
            r#"{"t":"f64","v":"+3ff000000000000"}"#,
            r#"{"t":"nil","v":"x"}"#,
            r#"{"t":"bool","v":"true"}"#,
            r#"{"t":"int","v":1}"#,
        ] {
            assert!(serde_json::from_str::<Typed>(bad).is_err(), "{bad}");
        }
    }
}
