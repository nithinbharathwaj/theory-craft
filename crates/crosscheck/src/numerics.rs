//! The L0 numerics runner (docs/design/crosscheck.md §8.1, eval kind `l0-numerics`): evaluates
//! corpus cases with `tc_core::calc::pob_math::lua` and scores typed results per function.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use serde::Deserialize;
use tc_core::calc::pob_math::lua::{self, Conversion, Radix, Scalar};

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
            ("f64", Some(serde_json::Value::String(hex))) => u64::from_str_radix(&hex, 16)
                .ok()
                .filter(|_| hex.len() == 16)
                .map(|bits| Self::F64(f64::from_bits(bits))),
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

/// An approved, measured finite exception (`numerics-exceptions.toml`).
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

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ExceptionsFile {
    schema: String,
    #[serde(default)]
    exception: Vec<Exception>,
}

/// The exceptions of a `numerics-exceptions.toml` document.
///
/// # Errors
///
/// [`crate::Error::Schema`] when the document is not schema `numerics-exceptions.v1`.
pub fn parse_exceptions(text: &str) -> Result<Vec<Exception>, crate::Error> {
    let schema_error = |source: Box<dyn std::error::Error + Send + Sync>| crate::Error::Schema {
        what: "numerics-exceptions.toml",
        source,
    };
    let file: ExceptionsFile = toml::from_str(text).map_err(|e| schema_error(e.into()))?;
    if file.schema != "numerics-exceptions.v1" {
        return Err(schema_error(format!("schema {:?}", file.schema).into()));
    }
    Ok(file.exception)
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
        .filter(|e| {
            e.function == case.function
                && (e.first.as_str()..=e.last.as_str()).contains(&case.id.as_str())
        })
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

/// Adds every case of `lines`, one JSON case per line, to the per-function `scores`.
///
/// # Errors
///
/// [`crate::Error::Schema`] for a line that is not a corpus case.
pub fn tally(
    lines: &str,
    exceptions: &[Exception],
    scores: &mut BTreeMap<String, Score>,
) -> Result<(), crate::Error> {
    for line in lines.lines() {
        let case: Case = serde_json::from_str(line).map_err(|source| crate::Error::Schema {
            what: "l0-numerics case",
            source: source.into(),
        })?;
        let verdict = score(&case, exceptions);
        let entry = scores.entry(case.function).or_default();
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

/// The corpus directory `cargo xtask harness run gen_numerics` writes, under the repository root.
pub const CORPUS_DIR: &str = ".cache/harness/gen_numerics";
/// The approved numerics exceptions, under the repository root.
pub const EXCEPTIONS: &str = "tests/crosscheck/numerics-exceptions.toml";
/// Failed ids a [`report`] line shows.
const SHOWN_FAILURES: usize = 10;

/// The per-function scores of every `*.jsonl` file in [`CORPUS_DIR`] under `root`, against
/// [`EXCEPTIONS`]. Files are read in name order.
///
/// # Errors
///
/// [`crate::Error::Io`] when a file cannot be read, and [`crate::Error::Schema`] for a malformed
/// exceptions file or corpus line.
pub fn score_repo(root: &Path) -> Result<BTreeMap<String, Score>, crate::Error> {
    let read = |path: &Path| {
        fs::read_to_string(path)
            .map_err(|e| crate::Error::io(format!("reading {}", path.display()), e))
    };
    let exceptions = parse_exceptions(&read(&root.join(EXCEPTIONS))?)?;
    let dir = root.join(CORPUS_DIR);
    let listing = |e| crate::Error::io(format!("listing {}", dir.display()), e);
    let mut files = fs::read_dir(&dir)
        .map_err(listing)?
        .map(|entry| entry.map(|entry| entry.path()))
        .collect::<Result<Vec<_>, _>>()
        .map_err(listing)?;
    files.retain(|path| path.extension().is_some_and(|ext| ext == "jsonl"));
    files.sort();
    let mut scores = BTreeMap::new();
    for path in files {
        tally(&read(&path)?, &exceptions, &mut scores)?;
    }
    Ok(scores)
}

/// The number of failed cases over all functions.
#[must_use]
pub fn failed(scores: &BTreeMap<String, Score>) -> usize {
    scores.values().map(|score| score.failures.len()).sum()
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
        "tostring" => Some(match args {
            [Typed::F64(x)] | [Typed::F64(x), _] => Some(vec![Typed::Str(lua::tostring(*x))]),
            _ => None,
        }),
        "string.format" => Some(match args {
            [Typed::Str(spec), Typed::F64(x)] => Conversion::parse(spec)
                .map(|conversion| vec![Typed::Str(lua::format(conversion, *x))]),
            _ => None,
        }),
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

    #[test]
    fn tally_reports_unknown_functions_as_unimplemented() {
        let lines = concat!(
            r#"{"args":[{"t":"f64","v":"3ff8000000000000"}],"fn":"round","id":"round#000001","results":[{"class":"finite","t":"f64","v":"4000000000000000"}]}"#,
            "\n",
            r#"{"args":[{"t":"f64","v":"3ff8000000000000"}],"fn":"math.floor","id":"math.floor#000001","results":[{"class":"finite","t":"f64","v":"4000000000000000"}]}"#,
            "\n"
        );
        let mut scores = BTreeMap::new();
        tally(lines, &[], &mut scores).unwrap();
        let round = &scores["round"];
        assert!(round.unimplemented && round.failures.is_empty() && round.exact == 0);
        assert_eq!(scores["math.floor"].failures, ["math.floor#000001"]);
        let err = tally("{}", &[], &mut scores).unwrap_err();
        assert!(matches!(err, crate::Error::Schema { .. }));
    }

    #[test]
    fn parse_exceptions_checks_the_schema() {
        assert!(
            parse_exceptions("schema = \"numerics-exceptions.v1\"\n")
                .unwrap()
                .is_empty()
        );
        let one = parse_exceptions(
            "schema = \"numerics-exceptions.v1\"\n[[exception]]\nfn = \"math.pow\"\nmax_ulps = 1\nfirst = \"a\"\nlast = \"b\"\nreason = \"r\"\nissue = \"#1\"\n",
        )
        .unwrap();
        assert_eq!(one[0].max_ulps, 1);
        for bad in [
            "schema = \"numerics-exceptions.v2\"\n",
            "schema = \"numerics-exceptions.v1\"\nextra = 1\n",
            "schema = \"numerics-exceptions.v1\"\n[[exception]]\nfn = \"math.pow\"\n",
        ] {
            assert!(matches!(
                parse_exceptions(bad),
                Err(crate::Error::Schema { .. })
            ));
        }
    }

    #[test]
    fn score_repo_reads_jsonl_files_and_report_lists_each_fn() {
        let root = std::env::temp_dir().join(format!("tc-l0-numerics-{}", std::process::id()));
        let corpus = root.join(CORPUS_DIR);
        fs::create_dir_all(&corpus).unwrap();
        fs::create_dir_all(root.join("tests/crosscheck")).unwrap();
        fs::write(
            root.join(EXCEPTIONS),
            "schema = \"numerics-exceptions.v1\"\n",
        )
        .unwrap();
        let floor = r#"{"args":[{"t":"f64","v":"3ff8000000000000"}],"fn":"math.floor","id":"math.floor#000001","results":[{"class":"finite","t":"f64","v":"4000000000000000"}]}"#;
        fs::write(corpus.join("math.floor.jsonl"), format!("{floor}\n")).unwrap();
        fs::write(corpus.join("notes.txt"), "not a corpus file").unwrap();
        let scores = score_repo(&root).unwrap();
        fs::remove_dir_all(&root).unwrap();
        assert_eq!(failed(&scores), 1);
        let report = report(&scores);
        let lines: Vec<&str> = report.lines().collect();
        assert_eq!(lines.len(), 2);
        assert!(lines[0].starts_with("fn "));
        assert!(lines[1].starts_with("math.floor "));
        assert!(lines[1].ends_with("FAIL math.floor#000001"));
        assert!(matches!(
            score_repo(Path::new("/nonexistent")),
            Err(crate::Error::Io { .. })
        ));
    }

    #[test]
    fn typed_values_reject_malformed_encodings() {
        for bad in [
            r#"{"t":"f64","v":"3ff"}"#,
            r#"{"t":"f64","v":"zzzzzzzzzzzzzzzz"}"#,
            r#"{"t":"nil","v":"x"}"#,
            r#"{"t":"bool","v":"true"}"#,
            r#"{"t":"int","v":1}"#,
        ] {
            assert!(serde_json::from_str::<Typed>(bad).is_err(), "{bad}");
        }
    }
}
