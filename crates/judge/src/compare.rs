//! The comparator: one verdict per release-gate assertion, and advisory findings for every other
//! difference between PoB's output and ours (docs/design/crosscheck.md §9.2, §9.3).

use std::collections::{BTreeMap, BTreeSet};

use tc_canon::{CanonValue, TypedPath};

use crate::tolerance::{ConfigError, ConfigErrorKind, Level, Rule, Tolerance};

/// The applicable assertions of a slice (crosscheck §6): its `keys`, `exact_keys` and
/// `absent_keys`.
#[derive(Clone, Debug, Default)]
pub struct Applicable {
    assertions: BTreeMap<TypedPath, Assertion>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Assertion {
    /// A `keys` path: present, and equal within tolerance when both values are numbers.
    Present,
    /// An `exact_keys` path: present, and exactly equal.
    Exact,
    /// An `absent_keys` path: neither it nor any path under it in our output.
    Absent,
}

impl Applicable {
    /// The assertions of a slice's `keys`, `exact_keys` and `absent_keys`, each a typed path.
    ///
    /// # Errors
    ///
    /// [`crate::Error::Invalid`] for a string that is not a typed path, or a path listed twice,
    /// in one list or across them.
    pub fn new(
        keys: &[&str],
        exact_keys: &[&str],
        absent_keys: &[&str],
    ) -> Result<Self, crate::Error> {
        let lists = [
            (keys, Assertion::Present),
            (exact_keys, Assertion::Exact),
            (absent_keys, Assertion::Absent),
        ];
        let mut assertions = BTreeMap::new();
        for (paths, assertion) in lists {
            for text in paths {
                let path = parse(text, "applicable key")?;
                if assertions.insert(path, assertion).is_some() {
                    return Err(crate::Error::invalid("repeated applicable key", text));
                }
            }
        }
        let shadowed = assertions.iter().find(|(path, assertion)| {
            **assertion != Assertion::Absent
                && assertions
                    .iter()
                    .any(|(absent, other)| *other == Assertion::Absent && at_or_under(path, absent))
        });
        if let Some((path, _)) = shadowed {
            return Err(crate::Error::invalid(
                "applicable key under an absent key",
                path.as_str(),
            ));
        }
        Ok(Self { assertions })
    }

    /// Whether `path` is an absent key or under one.
    fn covers_absent(&self, path: &TypedPath) -> bool {
        self.assertions
            .iter()
            .any(|(key, assertion)| *assertion == Assertion::Absent && at_or_under(path, key))
    }
}

/// The output prefixes declared `closed` in `outputs.toml`: we may produce no path under them
/// that PoB does not.
#[derive(Clone, Debug, Default)]
pub struct ClosedPrefixes {
    prefixes: Vec<TypedPath>,
}

impl ClosedPrefixes {
    /// The closed prefixes, each a typed path.
    ///
    /// # Errors
    ///
    /// [`crate::Error::Invalid`] for a string that is not a typed path.
    pub fn new(prefixes: &[&str]) -> Result<Self, crate::Error> {
        let prefixes = prefixes
            .iter()
            .map(|text| parse(text, "closed prefix"))
            .collect::<Result<_, _>>()?;
        Ok(Self { prefixes })
    }

    fn cover(&self, path: &TypedPath) -> bool {
        self.prefixes.iter().any(|prefix| under(path, prefix))
    }
}

/// What one comparison runs against: the level, and the slice's assertions.
#[derive(Clone, Copy, Debug)]
pub struct Scope<'a> {
    /// The level compared at, which selects the overrides that apply.
    pub level: Level,
    /// The release-gate assertions.
    pub applicable: &'a Applicable,
    /// The closed output prefixes.
    pub closed: &'a ClosedPrefixes,
}

/// The release-gate verdict on one assertion (crosscheck §9.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// The values match.
    Pass,
    /// The values differ beyond their tolerance.
    Fail,
    /// A required path is missing from our output.
    Missing,
    /// A path that must be absent, or an extra path under a closed prefix, is in our output.
    Present,
    /// The path matches `[exclude]` and is not compared.
    Excluded,
}

/// A difference outside the release gate (crosscheck §9.3). It never enters the ratchet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Advisory {
    /// Both outputs have the path, and the values do not match.
    Differs,
    /// PoB has the path and we do not.
    Missing,
    /// We have the path, PoB does not, and the value is `false`.
    Extra,
    /// We have the path, PoB does not, and the value is truthy in Lua terms.
    TruthyExtra,
}

/// The result of one comparison.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Comparison {
    /// One verdict per applicable assertion, and one `Present` per extra path under a closed
    /// prefix. These become records.
    pub gate: BTreeMap<TypedPath, Verdict>,
    /// One finding per other path whose values do not match.
    pub advisory: BTreeMap<TypedPath, Advisory>,
}

/// Compares our flattened output, `actual`, with PoB's, `expected`, under `scope`.
///
/// Spec: crosscheck.md §9.2, §9.3.
///
/// # Errors
///
/// [`ConfigErrorKind::StaleSlice`] for an applicable or exact key that PoB's output lacks, or a
/// path PoB writes at or under an absent key, and [`ConfigErrorKind::AmbiguousOverride`] or
/// [`ConfigErrorKind::ExcludedOverride`] for any compared path the tolerance cannot resolve.
/// Every path of either output resolves its tolerance, exact keys and extras under a closed
/// prefix included, so a tie there is an error too. Each error names the path, and aborts the
/// whole comparison.
pub fn compare(
    tolerance: &Tolerance,
    scope: &Scope<'_>,
    expected: &BTreeMap<TypedPath, &CanonValue>,
    actual: &BTreeMap<TypedPath, &CanonValue>,
) -> Result<Comparison, ConfigError> {
    let mut comparison = Comparison::default();
    for (path, assertion) in &scope.applicable.assertions {
        let verdict = match assertion {
            Assertion::Absent => absent(tolerance, scope.level, path, expected, actual)?,
            Assertion::Present | Assertion::Exact => {
                let exact = *assertion == Assertion::Exact;
                gate_value(tolerance, scope.level, path, exact, expected, actual)?
            }
        };
        comparison.gate.insert(path.clone(), verdict);
    }
    let others: BTreeSet<&TypedPath> = expected.keys().chain(actual.keys()).collect();
    for path in others {
        let ours_under_absent =
            !expected.contains_key(path) && scope.applicable.covers_absent(path);
        if ours_under_absent || scope.applicable.assertions.contains_key(path) {
            continue;
        }
        let Some(rule) = tolerance.resolve(path, scope.level)? else {
            continue;
        };
        let finding = match (expected.get(path), actual.get(path)) {
            (Some(theirs), Some(ours)) => {
                (!matches(theirs, ours, Some(rule))).then_some(Advisory::Differs)
            }
            (Some(_), None) => Some(Advisory::Missing),
            (None, Some(_)) if scope.closed.cover(path) => {
                comparison.gate.insert(path.clone(), Verdict::Present);
                None
            }
            (None, Some(CanonValue::Bool(false))) => Some(Advisory::Extra),
            (None, Some(_)) => Some(Advisory::TruthyExtra),
            (None, None) => None,
        };
        if let Some(finding) = finding {
            comparison.advisory.insert(path.clone(), finding);
        }
    }
    Ok(comparison)
}

/// The verdict on an `absent_keys` path. Excluded paths count on neither side.
fn absent(
    tolerance: &Tolerance,
    level: Level,
    key: &TypedPath,
    expected: &BTreeMap<TypedPath, &CanonValue>,
    actual: &BTreeMap<TypedPath, &CanonValue>,
) -> Result<Verdict, ConfigError> {
    if tolerance.resolve(key, level)?.is_none() {
        return Ok(Verdict::Excluded);
    }
    for path in expected.keys().filter(|path| at_or_under(path, key)) {
        if tolerance.resolve(path, level)?.is_some() {
            return Err(ConfigError::new(ConfigErrorKind::StaleSlice, path.as_str()));
        }
    }
    let mut present = false;
    for path in actual.keys().filter(|path| at_or_under(path, key)) {
        present |= tolerance.resolve(path, level)?.is_some();
    }
    Ok(if present {
        Verdict::Present
    } else {
        Verdict::Pass
    })
}

/// The verdict on a `keys` path, or on an `exact_keys` path when `exact`.
fn gate_value(
    tolerance: &Tolerance,
    level: Level,
    path: &TypedPath,
    exact: bool,
    expected: &BTreeMap<TypedPath, &CanonValue>,
    actual: &BTreeMap<TypedPath, &CanonValue>,
) -> Result<Verdict, ConfigError> {
    let Some(rule) = tolerance.resolve(path, level)? else {
        return Ok(Verdict::Excluded);
    };
    let Some(theirs) = expected.get(path) else {
        return Err(ConfigError::new(ConfigErrorKind::StaleSlice, path.as_str()));
    };
    let Some(ours) = actual.get(path) else {
        return Ok(Verdict::Missing);
    };
    let rule = (!exact).then_some(rule);
    Ok(if matches(theirs, ours, rule) {
        Verdict::Pass
    } else {
        Verdict::Fail
    })
}

/// Whether two leaves match: two numbers by §9.2 under `rule`, anything else (and numbers
/// without a rule) by equal canonical encodings.
fn matches(expected: &CanonValue, actual: &CanonValue, rule: Option<Rule>) -> bool {
    match (expected, actual, rule) {
        (CanonValue::Number(e), CanonValue::Number(a), Some(rule)) => numbers_match(*e, *a, rule),
        (CanonValue::Number(e), CanonValue::Number(a), None) => {
            e.to_bits() == a.to_bits() || (e.is_nan() && a.is_nan())
        }
        _ => expected == actual,
    }
}

/// The release-gate rule for two numbers.
///
/// Spec: crosscheck.md §9.2.
fn numbers_match(expected: f64, actual: f64, rule: Rule) -> bool {
    if expected.is_nan() || actual.is_nan() {
        return expected.is_nan() && actual.is_nan();
    }
    if expected.to_bits() == actual.to_bits() {
        return true;
    }
    if expected.is_infinite() || actual.is_infinite() {
        return false;
    }
    let zero = (expected == 0.0, actual == 0.0);
    let agree = match zero {
        (true, true) => true,
        (false, false) => expected.is_sign_negative() == actual.is_sign_negative(),
        _ => false,
    };
    agree
        && (ulp_distance(expected, actual) <= u128::from(rule.ulps)
            || rule.rel.is_some_and(|rel| {
                (actual - expected).abs() <= rel * actual.abs().max(expected.abs())
            }))
}

/// The distance between two doubles on the monotone integer mapping of their bits, in which
/// `+0` and `-0` are both 0.
pub fn ulp_distance(a: f64, b: f64) -> u128 {
    ordered(a).abs_diff(ordered(b))
}

fn ordered(x: f64) -> i128 {
    const SIGN: u64 = 1 << 63;
    let bits = x.to_bits();
    let magnitude = i128::from(bits & !SIGN);
    if bits & SIGN == 0 {
        magnitude
    } else {
        -magnitude
    }
}

fn parse(text: &str, field: &'static str) -> Result<TypedPath, crate::Error> {
    TypedPath::parse(text).map_err(|_| crate::Error::invalid(field, text))
}

/// Whether `path` starts with `prefix` and `/`.
fn under(path: &TypedPath, prefix: &TypedPath) -> bool {
    path.as_str()
        .strip_prefix(prefix.as_str())
        .is_some_and(|rest| rest.starts_with('/'))
}

/// Whether `path` is `prefix` or under it.
pub fn at_or_under(path: &TypedPath, prefix: &TypedPath) -> bool {
    path == prefix || under(path, prefix)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ulp_distance_counts_representable_values_and_ignores_the_sign_of_zero() {
        assert_eq!(ulp_distance(0.0, -0.0), 0);
        assert_eq!(ulp_distance(f64::from_bits(1), -f64::from_bits(1)), 2);
        assert_eq!(
            ulp_distance(-f64::MAX, f64::MAX),
            2 * u128::from(f64::MAX.to_bits())
        );
    }

    #[test]
    fn matches_compares_strings_exactly_and_never_as_numbers() {
        let rule = Some(Rule {
            ulps: u64::MAX,
            rel: Some(1.0),
        });
        let text = |s: &str| CanonValue::Str(s.into());
        assert!(matches(&text("Cannot chain"), &text("Cannot chain"), rule));
        assert!(!matches(&text("Cannot chain"), &text("cannot chain"), rule));
        assert!(!matches(&text("0"), &CanonValue::Number(0.0), rule));
        assert!(!matches(&CanonValue::Number(0.0), &text("0"), None));
    }

    #[test]
    fn applicable_rejects_bad_and_repeated_paths() {
        assert!(Applicable::new(&["Life"], &[], &[]).is_err());
        assert!(Applicable::new(&["/Life"], &["/Life"], &[]).is_err());
        assert!(Applicable::new(&["/Life", "/Life"], &[], &[]).is_err());
        assert!(Applicable::new(&[], &["/Minion"], &["/Minion"]).is_err());
        assert!(ClosedPrefixes::new(&["/a~9"]).is_err());
    }

    #[test]
    fn applicable_rejects_a_key_at_or_under_an_absent_key() {
        assert!(Applicable::new(&["/Minion/Life"], &[], &["/Minion"]).is_err());
        assert!(Applicable::new(&[], &["/Minion/#1/name"], &["/Minion"]).is_err());
        assert!(Applicable::new(&["/MinionCount"], &[], &["/Minion"]).is_ok());
        assert!(Applicable::new(&["/Minion"], &[], &["/Minion/Life"]).is_ok());
    }
}
