//! The comparator case table (docs/design/crosscheck.md §9.2–§9.4, PLAN M0-07), in
//! `data/compare_cases.toml`.
//!
//! # Pinned API
//!
//! The comparator lands in `crates/crosscheck/src/{compare,tolerance}.rs`. These tests need
//! exactly this much of it; anything else is the implementer's choice.
//!
//! ```text
//! // tolerance.rs
//! pub enum Level { L1, L2, L3, L4, L5, L6 }           // FromStr ("L1" ..= "L6"), Err: Debug
//! pub struct Tolerance { .. }                          // a loaded tolerance.v1 document
//! impl Tolerance {
//!     pub fn from_toml(text: &str) -> Result<Tolerance, ToleranceError>;
//! }
//! pub struct ToleranceError { .. }                     // std::error::Error + Debug
//! impl ToleranceError {
//!     pub fn kind(&self) -> ToleranceErrorKind;
//! }
//! #[derive(Clone, Copy, Debug, PartialEq, Eq)]
//! #[non_exhaustive]
//! pub enum ToleranceErrorKind {
//!     Syntax,             // not TOML
//!     UnsupportedSchema,  // `schema` other than "tolerance.v1"
//!     UnknownField,       // any field §9.4 does not define (`abs` included)
//!     RelInDefault,       // `rel` in `[default]`
//!     MissingField,       // `schema`, or an override's `reason` or `issue`
//!     InvalidValue,       // a negative `ulps`, a level outside L1..=L6
//!     MalformedGlob,      // a glob that is not a typed path with `*` inside keys
//!     AmbiguousOverride,  // two equally specific overrides match one compared path
//!     ExcludedOverride,   // one path matches both `[exclude]` and an override
//! }
//!
//! // compare.rs
//! pub struct Applicable { .. }                         // keys, exact_keys, absent_keys of a slice
//! impl Applicable {
//!     pub fn new(keys: &[&str], exact_keys: &[&str], absent_keys: &[&str])
//!         -> Result<Applicable, crate::Error>;
//! }
//! pub struct ClosedPrefixes { .. }                     // prefixes declared closed in outputs.toml
//! impl ClosedPrefixes {
//!     pub fn new(prefixes: &[&str]) -> Result<ClosedPrefixes, crate::Error>;
//! }
//! pub struct Scope<'a> {
//!     pub level: Level,
//!     pub applicable: &'a Applicable,
//!     pub closed: &'a ClosedPrefixes,
//! }
//! pub fn compare(
//!     tolerance: &Tolerance,
//!     scope: &Scope<'_>,
//!     expected: &BTreeMap<TypedPath, &CanonValue>,      // PoB's, from tc_core::canon::flatten
//!     actual: &BTreeMap<TypedPath, &CanonValue>,        // ours
//! ) -> Result<Comparison, ToleranceError>;
//! pub struct Comparison {
//!     pub gate: BTreeMap<TypedPath, Verdict>,           // release-gate tier, becomes records
//!     pub advisory: BTreeMap<TypedPath, Advisory>,      // never enters the ratchet
//! }
//! #[derive(Clone, Copy, Debug, PartialEq, Eq)]
//! pub enum Verdict { Pass, Fail, Missing, Present, Excluded }
//! #[derive(Clone, Copy, Debug, PartialEq, Eq)]
//! pub enum Advisory { Differs, Missing, Extra, TruthyExtra }
//! ```
//!
//! Semantics the table pins, beyond the text of §9:
//!
//! - `gate` has one entry per applicable key, exact key and absent key, and one `Present` per
//!   path we produce under a closed prefix that PoB does not produce, whatever its value.
//! - `advisory` has entries only for differences outside the applicable set: `Differs` (both
//!   present and the §9.2/§9.3 rule fails, with the same tolerance), `Missing` (PoB has it, we do
//!   not), `Extra` (we have it, PoB does not, the value is `false`) and `TruthyExtra` (the §9.3
//!   warning: any other value, by Lua truthiness, so `0` and `""` count). Paths under an absent
//!   key are covered by that key's verdict and are not reported again.
//! - `[exclude]` paths are never compared: an applicable one is `Excluded`, even when missing,
//!   and any other one produces nothing.
//! - Exact means equal canonical encodings: NaN equals NaN, `0` differs from `-0`.
//! - A glob `*` matches any run of characters inside one path segment, never `/`. A prefix
//!   covers whole segments: `/MinionCount` is not under `/Minion`.
//! - Specificity is ranked per glob: an override competes with its most specific glob that
//!   matches the path.
//! - `AmbiguousOverride` and `ExcludedOverride` are raised by `from_toml` or by `compare`; the
//!   runner accepts either. All other kinds come from `from_toml`.
//!
//! # Enabling
//!
//! Until `compare` and `tolerance` exist, the module `comparator` below is compiled out with
//! `#[cfg(any())]`. Enabling it is the implementer's first step: delete that attribute and add
//! `tc-core` to this crate's `[dev-dependencies]` (or `[dependencies]`). The corpus checks
//! above it run today.

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic)]

use std::collections::{BTreeMap, BTreeSet};

use serde::Deserialize;

const CORPUS: &str = include_str!("data/compare_cases.toml");

/// Every category, each of which needs at least one case.
const CATEGORIES: [&str; 15] = [
    "ulps",
    "zero",
    "nonfinite",
    "override-ulps",
    "rel",
    "inherit",
    "precedence",
    "tie",
    "exclude",
    "exact",
    "presence",
    "absent",
    "closure",
    "advisory",
    "config",
];

const VERDICTS: [&str; 5] = ["Pass", "Fail", "Missing", "Present", "Excluded"];
const ADVISORIES: [&str; 4] = ["Differs", "Missing", "Extra", "TruthyExtra"];
const ERROR_KINDS: [&str; 9] = [
    "Syntax",
    "UnsupportedSchema",
    "UnknownField",
    "RelInDefault",
    "MissingField",
    "InvalidValue",
    "MalformedGlob",
    "AmbiguousOverride",
    "ExcludedOverride",
];
/// The error kinds a correct implementation may raise from `compare` instead of `from_toml`.
const LAZY_ERROR_KINDS: [&str; 2] = ["AmbiguousOverride", "ExcludedOverride"];

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Corpus {
    config: BTreeMap<String, SharedConfig>,
    case: Vec<Case>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SharedConfig {
    text: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Case {
    name: String,
    category: String,
    config: Option<String>,
    config_text: Option<String>,
    #[serde(default = "default_level")]
    level: String,
    #[serde(default)]
    keys: Vec<String>,
    #[serde(default)]
    exact_keys: Vec<String>,
    #[serde(default)]
    absent_keys: Vec<String>,
    #[serde(default)]
    closed: Vec<String>,
    #[serde(default)]
    expected: BTreeMap<String, toml::Value>,
    #[serde(default)]
    actual: BTreeMap<String, toml::Value>,
    #[serde(default)]
    gate: BTreeMap<String, String>,
    #[serde(default)]
    advisory: BTreeMap<String, String>,
    error: Option<String>,
    ulps: Option<UlpCheck>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct UlpCheck {
    path: String,
    distance: u64,
}

fn default_level() -> String {
    "L4".to_owned()
}

fn corpus() -> Corpus {
    toml::from_str(CORPUS).unwrap()
}

impl Case {
    fn config_text<'a>(&'a self, corpus: &'a Corpus) -> &'a str {
        match (&self.config, &self.config_text) {
            (Some(name), None) => &corpus.config[name].text,
            (None, Some(text)) => text,
            _ => panic!("{}: needs exactly one of config and config_text", self.name),
        }
    }

    /// Whether the case runs `compare`, so it needs non-empty outputs.
    fn compares(&self) -> bool {
        self.error
            .as_deref()
            .is_none_or(|kind| LAZY_ERROR_KINDS.contains(&kind))
    }
}

/// The double a numeric leaf stands for, or `None` for any other leaf.
fn number(leaf: &toml::Value) -> Option<f64> {
    match leaf {
        #[expect(clippy::cast_precision_loss, reason = "corpus integers are small")]
        toml::Value::Integer(int) => Some(*int as f64),
        toml::Value::Float(float) => Some(*float),
        toml::Value::Table(table) => {
            let bits = table.get("bits")?.as_str()?;
            let hex = bits.strip_prefix("0x").unwrap();
            Some(f64::from_bits(u64::from_str_radix(hex, 16).unwrap()))
        }
        _ => None,
    }
}

/// The leaf in canonical JSON (crosscheck §3.1), not necessarily in canonical spelling.
fn leaf_json(leaf: &toml::Value) -> String {
    if let Some(value) = number(leaf) {
        return if value.is_nan() {
            r#"{"$f":"nan"}"#.to_owned()
        } else if value == f64::INFINITY {
            r#"{"$f":"inf"}"#.to_owned()
        } else if value == f64::NEG_INFINITY {
            r#"{"$f":"-inf"}"#.to_owned()
        } else if value == 0.0 && value.is_sign_negative() {
            r#"{"$f":"-0"}"#.to_owned()
        } else {
            serde_json::to_string(&value).unwrap()
        };
    }
    match leaf {
        toml::Value::Boolean(flag) => flag.to_string(),
        toml::Value::String(text) => serde_json::to_string(text).unwrap(),
        toml::Value::Table(table) if table.get("empty") == Some(&toml::Value::Boolean(true)) => {
            r#"{"$t":"empty"}"#.to_owned()
        }
        toml::Value::Table(table) => {
            let site = table["function"].as_str().unwrap();
            let key = table["key"].as_str().unwrap();
            serde_json::json!({ "$fn": site, "key": key }).to_string()
        }
        other => panic!("unsupported leaf {other:?}"),
    }
}

/// The flattened output as a §3.4 document.
fn flat_json(output: &BTreeMap<String, toml::Value>) -> String {
    let entries: Vec<String> = output
        .iter()
        .map(|(path, leaf)| {
            format!(
                "{}:{}",
                serde_json::to_string(path).unwrap(),
                leaf_json(leaf)
            )
        })
        .collect();
    format!("{{{}}}", entries.join(","))
}

/// Position on the monotone integer mapping of the bits (both zeros map to 0).
fn monotone(value: f64) -> i128 {
    let bits = value.to_bits();
    let magnitude = i128::from(bits & 0x7FFF_FFFF_FFFF_FFFF);
    if bits >> 63 == 1 {
        -magnitude
    } else {
        magnitude
    }
}

#[test]
fn compare_cases_every_case_is_well_formed() {
    let corpus = corpus();
    assert!(corpus.case.len() >= 60, "{} cases", corpus.case.len());
    let mut names = BTreeSet::new();
    let mut seen = BTreeSet::new();
    for case in &corpus.case {
        let name = &case.name;
        assert!(names.insert(name.clone()), "{name}: duplicate name");
        assert!(
            CATEGORIES.contains(&case.category.as_str()),
            "{name}: unknown category"
        );
        seen.insert(case.category.as_str());
        assert!(
            !case.config_text(&corpus).is_empty(),
            "{name}: empty config"
        );
        assert!(
            ["L1", "L2", "L3", "L4", "L5", "L6"].contains(&case.level.as_str()),
            "{name}: level"
        );
        if let Some(kind) = &case.error {
            assert!(
                ERROR_KINDS.contains(&kind.as_str()),
                "{name}: unknown error kind"
            );
            assert!(
                case.gate.is_empty() && case.advisory.is_empty(),
                "{name}: an error case has no verdicts"
            );
        }
        if case.compares() {
            assert!(
                !case.expected.is_empty() && !case.actual.is_empty(),
                "{name}: outputs are non-empty tables"
            );
        } else {
            assert!(
                case.expected.is_empty() && case.actual.is_empty(),
                "{name}: a load error compares nothing"
            );
        }
        for prefix in &case.closed {
            assert!(prefix.starts_with('/'), "{name}: closed prefix {prefix}");
        }
        for output in [&case.expected, &case.actual] {
            let json = flat_json(output);
            serde_json::from_str::<serde_json::Value>(&json).unwrap();
        }
        for verdict in case.gate.values() {
            assert!(
                VERDICTS.contains(&verdict.as_str()),
                "{name}: verdict {verdict}"
            );
        }
        for finding in case.advisory.values() {
            assert!(
                ADVISORIES.contains(&finding.as_str()),
                "{name}: advisory {finding}"
            );
        }
        let assertions: BTreeSet<&String> = case
            .keys
            .iter()
            .chain(&case.exact_keys)
            .chain(&case.absent_keys)
            .collect();
        for path in &assertions {
            assert!(
                case.error.is_some() || case.gate.contains_key(*path),
                "{name}: no verdict for applicable {path}"
            );
            assert!(
                !case.advisory.contains_key(*path),
                "{name}: {path} is in both tiers"
            );
        }
    }
    for category in CATEGORIES {
        assert!(seen.contains(category), "no case in category {category}");
    }
}

#[test]
fn compare_cases_ulp_annotations_equal_bit_pattern_distances() {
    let corpus = corpus();
    let mut checked = 0;
    for case in &corpus.case {
        let Some(check) = &case.ulps else { continue };
        let expected = number(&case.expected[&check.path]).unwrap();
        let actual = number(&case.actual[&check.path]).unwrap();
        let distance = (monotone(actual) - monotone(expected)).unsigned_abs();
        assert_eq!(distance, u128::from(check.distance), "{}", case.name);
        checked += 1;
    }
    assert!(checked >= 40, "{checked} annotated boundaries");
}

#[cfg(any())]
mod comparator {
    use std::collections::BTreeMap;

    use tc_core::canon::{self, CanonValue, TypedPath};
    use tc_crosscheck::compare::{
        self, Advisory, Applicable, ClosedPrefixes, Comparison, Scope, Verdict,
    };
    use tc_crosscheck::tolerance::{Level, Tolerance, ToleranceError, ToleranceErrorKind};

    use super::{Case, corpus, flat_json};

    fn error_kind(name: &str) -> ToleranceErrorKind {
        match name {
            "Syntax" => ToleranceErrorKind::Syntax,
            "UnsupportedSchema" => ToleranceErrorKind::UnsupportedSchema,
            "UnknownField" => ToleranceErrorKind::UnknownField,
            "RelInDefault" => ToleranceErrorKind::RelInDefault,
            "MissingField" => ToleranceErrorKind::MissingField,
            "InvalidValue" => ToleranceErrorKind::InvalidValue,
            "MalformedGlob" => ToleranceErrorKind::MalformedGlob,
            "AmbiguousOverride" => ToleranceErrorKind::AmbiguousOverride,
            "ExcludedOverride" => ToleranceErrorKind::ExcludedOverride,
            other => panic!("unknown error kind {other}"),
        }
    }

    fn verdict(name: &str) -> Verdict {
        match name {
            "Pass" => Verdict::Pass,
            "Fail" => Verdict::Fail,
            "Missing" => Verdict::Missing,
            "Present" => Verdict::Present,
            "Excluded" => Verdict::Excluded,
            other => panic!("unknown verdict {other}"),
        }
    }

    fn advisory(name: &str) -> Advisory {
        match name {
            "Differs" => Advisory::Differs,
            "Missing" => Advisory::Missing,
            "Extra" => Advisory::Extra,
            "TruthyExtra" => Advisory::TruthyExtra,
            other => panic!("unknown advisory {other}"),
        }
    }

    fn strs(paths: &[String]) -> Vec<&str> {
        paths.iter().map(String::as_str).collect()
    }

    fn keyed<T: Copy>(map: &BTreeMap<TypedPath, T>) -> BTreeMap<String, T> {
        map.iter()
            .map(|(path, value)| (path.as_str().to_owned(), *value))
            .collect()
    }

    /// The case's outcome: the comparison, or the error with the stage that raised it.
    fn run(case: &Case, config: &str) -> Result<Comparison, (&'static str, ToleranceError)> {
        let tolerance = Tolerance::from_toml(config).map_err(|error| ("from_toml", error))?;
        let applicable = Applicable::new(
            &strs(&case.keys),
            &strs(&case.exact_keys),
            &strs(&case.absent_keys),
        )
        .unwrap();
        let closed = ClosedPrefixes::new(&strs(&case.closed)).unwrap();
        let scope = Scope {
            level: case.level.parse::<Level>().unwrap(),
            applicable: &applicable,
            closed: &closed,
        };
        let expected: CanonValue =
            canon::decode_flat(flat_json(&case.expected).as_bytes()).unwrap();
        let actual: CanonValue = canon::decode_flat(flat_json(&case.actual).as_bytes()).unwrap();
        compare::compare(
            &tolerance,
            &scope,
            &canon::flatten(&expected).unwrap(),
            &canon::flatten(&actual).unwrap(),
        )
        .map_err(|error| ("compare", error))
    }

    /// Why the case's outcome differs from its row, or `None` when it matches.
    fn mismatch(case: &Case, config: &str) -> Option<String> {
        let outcome = run(case, config);
        match (&case.error, outcome) {
            (Some(want), Err((stage, error))) => {
                let lazy_ok =
                    stage == "from_toml" || super::LAZY_ERROR_KINDS.contains(&want.as_str());
                (error.kind() != error_kind(want) || !lazy_ok)
                    .then(|| format!("want {want}, got {:?} from {stage}: {error}", error.kind()))
            }
            (Some(want), Ok(comparison)) => Some(format!(
                "want {want}, got gate {:?} advisory {:?}",
                keyed(&comparison.gate),
                keyed(&comparison.advisory)
            )),
            (None, Err((stage, error))) => Some(format!(
                "want verdicts, got {:?} from {stage}: {error}",
                error.kind()
            )),
            (None, Ok(comparison)) => {
                let gate: BTreeMap<String, Verdict> = case
                    .gate
                    .iter()
                    .map(|(path, name)| (path.clone(), verdict(name)))
                    .collect();
                let findings: BTreeMap<String, Advisory> = case
                    .advisory
                    .iter()
                    .map(|(path, name)| (path.clone(), advisory(name)))
                    .collect();
                let (got_gate, got_findings) =
                    (keyed(&comparison.gate), keyed(&comparison.advisory));
                (got_gate != gate || got_findings != findings).then(|| {
                    format!(
                        "want gate {gate:?} advisory {findings:?}, got gate {got_gate:?} advisory {got_findings:?}"
                    )
                })
            }
        }
    }

    #[test]
    fn compare_every_corpus_case_yields_its_expected_verdicts() {
        let corpus = corpus();
        let failures: Vec<String> = corpus
            .case
            .iter()
            .filter_map(|case| {
                mismatch(case, case.config_text(&corpus))
                    .map(|why| format!("[{}] {}: {why}", case.category, case.name))
            })
            .collect();
        assert!(
            failures.is_empty(),
            "{} of {} cases:\n{}",
            failures.len(),
            corpus.case.len(),
            failures.join("\n")
        );
    }
}
