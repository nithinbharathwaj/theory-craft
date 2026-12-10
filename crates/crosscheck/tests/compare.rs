//! The comparator case table (docs/design/crosscheck.md §9.2–§9.4, PLAN M0-07), in
//! `data/compare_cases.toml`.
//!
//! # Pinned API
//!
//! The comparator lands in `crates/crosscheck/src/{compare,tolerance}.rs`, and the rules it
//! implements are normative in crosscheck.md §9.3 and §9.4. These tests need exactly this much of
//! the API; anything else is the implementer's choice.
//!
//! ```text
//! // tc_core::canon (crates/core/src/canon/path.rs), with its own tests in tc-core
//! impl TypedPath {
//!     /// Parses an encoded typed path (§3.4): `/` and a §3.2-encoded key, one or more times.
//!     pub fn parse(path: &str) -> Result<TypedPath, tc_core::Error>;
//! }
//!
//! // tolerance.rs
//! pub enum Level { L1, L2, L3, L4, L5, L6 }           // FromStr ("L1" ..= "L6"), Err: Debug
//! pub struct Tolerance { .. }                          // a loaded tolerance.v1 document
//! impl Tolerance {
//!     pub fn from_toml(text: &str) -> Result<Tolerance, ConfigError>;
//! }
//! pub struct ConfigError { .. }                        // std::error::Error + Debug; Display
//! impl ConfigError {                                   //   names the offending path, if any
//!     pub fn kind(&self) -> ConfigErrorKind;
//! }
//! #[derive(Clone, Copy, Debug, PartialEq, Eq)]
//! #[non_exhaustive]
//! pub enum ConfigErrorKind {
//!     Syntax,             // not TOML
//!     UnsupportedSchema,  // `schema` other than "tolerance.v1"
//!     UnknownField,       // any field §9.4 does not define (`abs` included)
//!     RelInDefault,       // `rel` in `[default]`
//!     MissingField,       // `schema`, `[default]`, its `ulps`, an override's `keys`, `reason`,
//!                         //   `issue`, or `ulps`/`rel` when an override sets neither
//!     InvalidValue,       // wrong type or range: `ulps` < 0, `rel` not in [0, 1), an unknown
//!                         //   level, an empty list or string, both `ulps` and `rel`
//!     MalformedGlob,      // a glob outside the §9.4 grammar
//!     AmbiguousOverride,  // two equally specific overrides match one compared path
//!     ExcludedOverride,   // one compared path matches both `[exclude]` and an override
//!     StaleSlice,         // an applicable key or exact key PoB's output lacks (§9.3)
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
//! ) -> Result<Comparison, ConfigError>;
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
//! `gate` has one entry per applicable key, exact key and absent key, and one `Present` per
//! extra path under a closed prefix. `advisory` has entries only for differences. Error kinds
//! `AmbiguousOverride`, `ExcludedOverride` and `StaleSlice` may come from `compare` (the first two
//! also from `from_toml`); all others come from `from_toml`.
//!
//! # Enabling
//!
//! Until the comparator exists, the module `comparator` below is compiled out with
//! `#[cfg(any())]`. The implementer's first step is to enable it:
//! 1. delete that attribute;
//! 2. add `tc-core = { path = "crates/core" }` to `[workspace.dependencies]` and
//!    `tc-core.workspace = true` to this crate's `[dependencies]` (`compare` takes `TypedPath`
//!    and `CanonValue`);
//! 3. add `TypedPath::parse` to `tc_core::canon`, with its own tests.
//!
//! The corpus checks above the module run today.

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic)]

use std::collections::{BTreeMap, BTreeSet};

use serde::Deserialize;

const CORPUS: &str = include_str!("data/compare_cases.toml");

/// Every category, each of which needs at least one case.
const CATEGORIES: [&str; 16] = [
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
    "stale",
    "config",
];

const VERDICTS: [&str; 5] = ["Pass", "Fail", "Missing", "Present", "Excluded"];
const ADVISORIES: [&str; 4] = ["Differs", "Missing", "Extra", "TruthyExtra"];
const ERROR_KINDS: [&str; 10] = [
    "Syntax",
    "UnsupportedSchema",
    "UnknownField",
    "RelInDefault",
    "MissingField",
    "InvalidValue",
    "MalformedGlob",
    "AmbiguousOverride",
    "ExcludedOverride",
    "StaleSlice",
];
/// The error kinds a correct implementation may raise from `compare` instead of `from_toml`.
const LAZY_ERROR_KINDS: [&str; 3] = ["AmbiguousOverride", "ExcludedOverride", "StaleSlice"];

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
    error_names: Option<String>,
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

/// Checks one row's shape: its category, config, level, error, outputs and verdict names.
fn check_row(case: &Case, corpus: &Corpus) {
    let name = &case.name;
    assert!(
        CATEGORIES.contains(&case.category.as_str()),
        "{name}: unknown category"
    );
    assert!(!case.config_text(corpus).is_empty(), "{name}: empty config");
    assert!(
        ["L1", "L2", "L3", "L4", "L5", "L6"].contains(&case.level.as_str()),
        "{name}: level"
    );
    assert!(
        case.error.is_some() || case.error_names.is_none(),
        "{name}: error_names needs error"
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

#[test]
fn compare_cases_every_case_is_well_formed() {
    let corpus = corpus();
    assert!(corpus.case.len() >= 60, "{} cases", corpus.case.len());
    let mut names = BTreeSet::new();
    let mut seen = BTreeSet::new();
    for case in &corpus.case {
        assert!(
            names.insert(case.name.clone()),
            "{}: duplicate name",
            case.name
        );
        seen.insert(case.category.as_str());
        check_row(case, &corpus);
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
    use tc_crosscheck::tolerance::{ConfigError, ConfigErrorKind, Level, Tolerance};

    use super::{Case, corpus, flat_json};

    fn error_kind(name: &str) -> ConfigErrorKind {
        match name {
            "Syntax" => ConfigErrorKind::Syntax,
            "UnsupportedSchema" => ConfigErrorKind::UnsupportedSchema,
            "UnknownField" => ConfigErrorKind::UnknownField,
            "RelInDefault" => ConfigErrorKind::RelInDefault,
            "MissingField" => ConfigErrorKind::MissingField,
            "InvalidValue" => ConfigErrorKind::InvalidValue,
            "MalformedGlob" => ConfigErrorKind::MalformedGlob,
            "AmbiguousOverride" => ConfigErrorKind::AmbiguousOverride,
            "ExcludedOverride" => ConfigErrorKind::ExcludedOverride,
            "StaleSlice" => ConfigErrorKind::StaleSlice,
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

    /// The row's expectations, keyed by parsed typed path.
    fn wanted<T>(row: &BTreeMap<String, String>, value: fn(&str) -> T) -> BTreeMap<TypedPath, T> {
        row.iter()
            .map(|(path, name)| (TypedPath::parse(path).unwrap(), value(name)))
            .collect()
    }

    /// The case's outcome: the comparison (`None` for a row that only loads its config), or the
    /// error with the stage that raised it.
    fn run(case: &Case, config: &str) -> Result<Option<Comparison>, (&'static str, ConfigError)> {
        let tolerance = Tolerance::from_toml(config).map_err(|error| ("from_toml", error))?;
        if !case.compares() {
            return Ok(None);
        }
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
        .map(Some)
        .map_err(|error| ("compare", error))
    }

    /// Why the case's outcome differs from its row, or `None` when it matches.
    fn mismatch(case: &Case, config: &str) -> Option<String> {
        let outcome = run(case, config);
        match (&case.error, outcome) {
            (Some(want), Err((stage, error))) => {
                let lazy_ok =
                    stage == "from_toml" || super::LAZY_ERROR_KINDS.contains(&want.as_str());
                let named = case
                    .error_names
                    .as_ref()
                    .is_none_or(|path| error.to_string().contains(path.as_str()));
                (error.kind() != error_kind(want) || !lazy_ok || !named).then(|| {
                    format!(
                        "want {want} naming {:?}, got {:?} from {stage}: {error}",
                        case.error_names,
                        error.kind()
                    )
                })
            }
            (Some(want), Ok(None)) => Some(format!("want {want}, the config loaded")),
            (Some(want), Ok(Some(comparison))) => Some(format!(
                "want {want}, got gate {:?} advisory {:?}",
                comparison.gate, comparison.advisory
            )),
            (None, Err((stage, error))) => Some(format!(
                "want verdicts, got {:?} from {stage}: {error}",
                error.kind()
            )),
            (None, Ok(None)) => unreachable!("a row without an error always compares"),
            (None, Ok(Some(comparison))) => {
                let gate = wanted(&case.gate, verdict);
                let findings = wanted(&case.advisory, advisory);
                let (got_gate, got_findings) = (comparison.gate, comparison.advisory);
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
