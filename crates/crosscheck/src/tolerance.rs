//! Release-gate tolerances: the `tolerance.v1` document and the tolerance it resolves for each
//! compared path (docs/design/crosscheck.md §9.4).

#![cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "resolution is read by the comparator, which lands next"
    )
)]

use std::cmp::Reverse;
use std::fmt;
use std::str::FromStr;

use tc_core::canon::TypedPath;
use toml::{Table, Value};

use crate::driver::excerpt;

/// A crosscheck level (crosscheck §9.4 `levels`), parsed from `"L1"` to `"L6"`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Level {
    /// Level 1.
    L1,
    /// Level 2.
    L2,
    /// Level 3.
    L3,
    /// Level 4.
    L4,
    /// Level 5.
    L5,
    /// Level 6.
    L6,
}

impl FromStr for Level {
    type Err = ConfigError;

    /// Fails with [`ConfigErrorKind::InvalidValue`] for anything but `"L1"` to `"L6"`.
    fn from_str(text: &str) -> Result<Self, ConfigError> {
        match text {
            "L1" => Ok(Self::L1),
            "L2" => Ok(Self::L2),
            "L3" => Ok(Self::L3),
            "L4" => Ok(Self::L4),
            "L5" => Ok(Self::L5),
            "L6" => Ok(Self::L6),
            _ => Err(ConfigError::new(ConfigErrorKind::InvalidValue, "level")),
        }
    }
}

/// Why a tolerance document, or the comparison that uses it, is rejected.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum ConfigErrorKind {
    /// The text is not TOML.
    Syntax,
    /// `schema` is not `"tolerance.v1"`.
    UnsupportedSchema,
    /// A field §9.4 does not define, `abs` included.
    UnknownField,
    /// `rel` in `[default]`.
    RelInDefault,
    /// A required field is absent, or an override sets neither `ulps` nor `rel`.
    MissingField,
    /// A field has the wrong type or range, is an empty list or string, or an override sets both
    /// `ulps` and `rel`.
    InvalidValue,
    /// A glob outside the §9.4 grammar.
    MalformedGlob,
    /// Two equally specific overrides are the most specific match for one compared path.
    AmbiguousOverride,
    /// A compared path matches both `[exclude]` and an override.
    ExcludedOverride,
    /// An applicable key or exact key is missing from PoB's output (§9.3).
    StaleSlice,
}

impl fmt::Display for ConfigErrorKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Syntax => "tolerance document is not TOML",
            Self::UnsupportedSchema => "unsupported tolerance schema",
            Self::UnknownField => "unknown tolerance field",
            Self::RelInDefault => "rel is not allowed in [default]",
            Self::MissingField => "missing tolerance field",
            Self::InvalidValue => "invalid tolerance value",
            Self::MalformedGlob => "malformed tolerance glob",
            Self::AmbiguousOverride => "equally specific tolerance overrides",
            Self::ExcludedOverride => "path matches both [exclude] and an override",
            Self::StaleSlice => "stale slice: PoB's output lacks an applicable key",
        })
    }
}

/// A rejected tolerance document or comparison: its [kind](ConfigErrorKind), and where the
/// problem is, a field such as `override.0.rel` or a typed path, as an [`excerpt`].
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{kind} at {at}")]
pub struct ConfigError {
    kind: ConfigErrorKind,
    at: String,
}

impl ConfigError {
    pub(crate) fn new(kind: ConfigErrorKind, at: &str) -> Self {
        Self {
            kind,
            at: excerpt(at),
        }
    }

    /// What is wrong.
    #[must_use]
    pub fn kind(&self) -> ConfigErrorKind {
        self.kind
    }
}

/// A loaded `tolerance.v1` document (crosscheck §9.4).
#[derive(Clone, Debug)]
pub struct Tolerance {
    default_ulps: u64,
    overrides: Vec<Override>,
    exclude: Vec<Glob>,
}

/// The tolerance resolved for one compared path: a value passes within `ulps`, or within `rel`
/// when an override sets it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Rule {
    pub(crate) ulps: u64,
    pub(crate) rel: Option<f64>,
}

#[derive(Clone, Debug)]
struct Override {
    globs: Vec<Glob>,
    levels: Option<Vec<Level>>,
    bound: Bound,
}

#[derive(Clone, Copy, Debug)]
enum Bound {
    Ulps(u64),
    Rel(f64),
}

impl Tolerance {
    /// Loads a `tolerance.v1` document.
    ///
    /// Two overrides that tie, or an override that overlaps `[exclude]`, are found per compared
    /// path when outputs are compared, not here.
    ///
    /// # Errors
    ///
    /// A [`ConfigError`] for every rule of §9.4 the document breaks, naming the field.
    pub fn from_toml(text: &str) -> Result<Self, ConfigError> {
        let doc: Table = text
            .parse()
            .map_err(|_| ConfigError::new(ConfigErrorKind::Syntax, "document"))?;
        let mut doc = Fields::new(doc, "");
        match doc.take("schema")? {
            Value::String(schema) if schema == "tolerance.v1" => {}
            Value::String(_) => {
                return Err(ConfigError::new(
                    ConfigErrorKind::UnsupportedSchema,
                    "schema",
                ));
            }
            _ => return Err(doc.invalid("schema")),
        }
        let mut default = doc.table("default")?;
        if default.fields.contains_key("rel") {
            return Err(default.error(ConfigErrorKind::RelInDefault, "rel"));
        }
        let default_ulps = default.ulps("ulps")?;
        default.finish()?;
        let overrides = match doc.optional("override") {
            None => Vec::new(),
            Some(Value::Array(items)) => items
                .into_iter()
                .enumerate()
                .map(|(at, item)| Override::load(item, &format!("override.{at}")))
                .collect::<Result<_, _>>()?,
            Some(_) => return Err(doc.invalid("override")),
        };
        let exclude = match doc.optional("exclude") {
            None => Vec::new(),
            Some(Value::Table(table)) => {
                let mut exclude = Fields::new(table, "exclude.");
                let globs = exclude.globs("keys")?;
                exclude.finish()?;
                globs
            }
            Some(_) => return Err(doc.invalid("exclude")),
        };
        doc.finish()?;
        Ok(Self {
            default_ulps,
            overrides,
            exclude,
        })
    }

    /// Whether `path` matches `[exclude]`.
    pub(crate) fn excludes(&self, path: &TypedPath) -> bool {
        self.exclude.iter().any(|glob| glob.matches(path))
    }

    /// The tolerance of `path` at `level`, or `None` when `path` is excluded.
    ///
    /// Spec: crosscheck.md §9.4 (resolution and errors).
    pub(crate) fn resolve(
        &self,
        path: &TypedPath,
        level: Level,
    ) -> Result<Option<Rule>, ConfigError> {
        let mut candidates = self.overrides.iter().filter_map(|candidate| {
            candidate
                .specificity(path, level)
                .map(|rank| (rank, candidate.bound))
        });
        if self.excludes(path) {
            return match candidates.next() {
                Some(_) => Err(ConfigError::new(
                    ConfigErrorKind::ExcludedOverride,
                    path.as_str(),
                )),
                None => Ok(None),
            };
        }
        let mut best: Option<(Specificity, Bound, bool)> = None;
        for (rank, bound) in candidates {
            best = match best {
                Some((top, _, _)) if rank < top => best,
                Some((top, top_bound, _)) if rank == top => Some((top, top_bound, true)),
                _ => Some((rank, bound, false)),
            };
        }
        let ulps = self.default_ulps;
        match best {
            None => Ok(Some(Rule { ulps, rel: None })),
            Some((_, _, true)) => Err(ConfigError::new(
                ConfigErrorKind::AmbiguousOverride,
                path.as_str(),
            )),
            Some((_, Bound::Ulps(ulps), false)) => Ok(Some(Rule { ulps, rel: None })),
            Some((_, Bound::Rel(rel), false)) => Ok(Some(Rule {
                ulps,
                rel: Some(rel),
            })),
        }
    }
}

/// How specific a match is, greater is more specific: fewer `*`, then more literal characters,
/// then a `levels` restriction.
type Specificity = (Reverse<usize>, usize, bool);

impl Override {
    fn load(item: Value, at: &str) -> Result<Self, ConfigError> {
        let Value::Table(table) = item else {
            return Err(ConfigError::new(ConfigErrorKind::InvalidValue, at));
        };
        let mut fields = Fields::new(table, &format!("{at}."));
        let globs = fields.globs("keys")?;
        let levels = match fields.optional("levels") {
            None => None,
            Some(value) => Some(fields.list(value, "levels", |text| text.parse().ok())?),
        };
        let bound = match (fields.optional("ulps"), fields.optional("rel")) {
            (Some(ulps), None) => Bound::Ulps(fields.ulps_value(&ulps, "ulps")?),
            (None, Some(rel)) => Bound::Rel(fields.rel(&rel)?),
            (Some(_), Some(_)) => return Err(fields.invalid("rel")),
            (None, None) => return Err(fields.error(ConfigErrorKind::MissingField, "ulps")),
        };
        for name in ["reason", "issue"] {
            match fields.take(name)? {
                Value::String(text) if !text.is_empty() => {}
                _ => return Err(fields.invalid(name)),
            }
        }
        fields.finish()?;
        Ok(Self {
            globs,
            levels,
            bound,
        })
    }

    /// The rank of this override's most specific glob that matches `path`, or `None` when the
    /// override does not apply at `level` or no glob matches.
    fn specificity(&self, path: &TypedPath, level: Level) -> Option<Specificity> {
        if self
            .levels
            .as_ref()
            .is_some_and(|levels| !levels.contains(&level))
        {
            return None;
        }
        self.globs
            .iter()
            .filter(|glob| glob.matches(path))
            .map(|glob| (Reverse(glob.stars), glob.literals, self.levels.is_some()))
            .max()
    }
}

/// The fields of one TOML table, taken one at a time so that whatever is left is unknown.
struct Fields {
    fields: Table,
    prefix: String,
}

impl Fields {
    fn new(fields: Table, prefix: &str) -> Self {
        Self {
            fields,
            prefix: prefix.to_owned(),
        }
    }

    fn error(&self, kind: ConfigErrorKind, name: &str) -> ConfigError {
        ConfigError::new(kind, &format!("{}{name}", self.prefix))
    }

    fn invalid(&self, name: &str) -> ConfigError {
        self.error(ConfigErrorKind::InvalidValue, name)
    }

    fn optional(&mut self, name: &str) -> Option<Value> {
        self.fields.remove(name)
    }

    fn take(&mut self, name: &str) -> Result<Value, ConfigError> {
        self.optional(name)
            .ok_or_else(|| self.error(ConfigErrorKind::MissingField, name))
    }

    fn table(&mut self, name: &str) -> Result<Self, ConfigError> {
        match self.take(name)? {
            Value::Table(table) => Ok(Self::new(table, &format!("{}{name}.", self.prefix))),
            _ => Err(self.invalid(name)),
        }
    }

    fn ulps(&mut self, name: &str) -> Result<u64, ConfigError> {
        let value = self.take(name)?;
        self.ulps_value(&value, name)
    }

    fn ulps_value(&self, value: &Value, name: &str) -> Result<u64, ConfigError> {
        match value {
            Value::Integer(ulps) => u64::try_from(*ulps).map_err(|_| self.invalid(name)),
            _ => Err(self.invalid(name)),
        }
    }

    /// A finite `rel` with `0 ≤ rel < 1`. TOML has no integer in that range other than `0`.
    fn rel(&self, value: &Value) -> Result<f64, ConfigError> {
        match value {
            Value::Integer(0) => Ok(0.0),
            Value::Float(rel) if (0.0..1.0).contains(rel) => Ok(*rel),
            _ => Err(self.invalid("rel")),
        }
    }

    fn globs(&mut self, name: &str) -> Result<Vec<Glob>, ConfigError> {
        let value = self.take(name)?;
        let globs = self.list(value, name, |text| Some(text.to_owned()))?;
        globs
            .iter()
            .enumerate()
            .map(|(at, text)| {
                Glob::parse(text).ok_or_else(|| {
                    self.error(ConfigErrorKind::MalformedGlob, &format!("{name}.{at}"))
                })
            })
            .collect()
    }

    /// A non-empty list of strings, each converted by `item`.
    fn list<T>(
        &self,
        value: Value,
        name: &str,
        item: impl Fn(&str) -> Option<T>,
    ) -> Result<Vec<T>, ConfigError> {
        let Value::Array(values) = value else {
            return Err(self.invalid(name));
        };
        if values.is_empty() {
            return Err(self.invalid(name));
        }
        values
            .iter()
            .enumerate()
            .map(|(at, value)| {
                value
                    .as_str()
                    .and_then(&item)
                    .ok_or_else(|| self.invalid(&format!("{name}.{at}")))
            })
            .collect()
    }

    fn finish(self) -> Result<(), ConfigError> {
        match self.fields.keys().next() {
            Some(name) => Err(self.error(ConfigErrorKind::UnknownField, name)),
            None => Ok(()),
        }
    }
}

/// A compiled §9.4 glob: per path segment, the literal parts between its `*`s.
#[derive(Clone, Debug)]
struct Glob {
    segments: Vec<Vec<String>>,
    stars: usize,
    literals: usize,
}

impl Glob {
    /// Compiles `text`, or `None` when it is outside the grammar.
    ///
    /// Spec: crosscheck.md §9.4 (glob grammar).
    fn parse(text: &str) -> Option<Self> {
        let segments = text
            .strip_prefix('/')?
            .split('/')
            .map(|segment| {
                if segment.contains('*') {
                    starred(segment)
                } else {
                    literal(segment)
                }
            })
            .collect::<Option<_>>()?;
        let stars = text.matches('*').count();
        Some(Self {
            segments,
            stars,
            literals: text.chars().count() - stars,
        })
    }

    fn matches(&self, path: &TypedPath) -> bool {
        let Some(keys) = path.as_str().strip_prefix('/') else {
            return false;
        };
        let mut keys = keys.split('/');
        self.segments
            .iter()
            .all(|parts| keys.next().is_some_and(|key| segment_matches(parts, key)))
            && keys.next().is_none()
    }
}

/// A literal segment: one non-empty §3.2 encoded key.
fn literal(segment: &str) -> Option<Vec<String>> {
    let valid = !segment.is_empty() && TypedPath::parse(&format!("/{segment}")).is_ok();
    valid.then(|| vec![segment.to_owned()])
}

/// A starred segment, split at its `*`s. Escapes are those of §3.2: `~2`, `~3` and a raw `#`
/// only in first position, never a raw leading `$`, and no two adjacent `*`.
fn starred(segment: &str) -> Option<Vec<String>> {
    let mut chars = segment.chars().peekable();
    let mut first = true;
    while let Some(c) = chars.next() {
        let valid = match c {
            '~' => matches!(
                (chars.next(), first),
                (Some('0' | '1'), _) | (Some('2' | '3'), true)
            ),
            '$' => !first,
            '*' => chars.peek() != Some(&'*'),
            _ => true,
        };
        if !valid {
            return None;
        }
        first = false;
    }
    Some(segment.split('*').map(str::to_owned).collect())
}

/// Whether one encoded key matches a segment's parts, `*` standing between each two.
fn segment_matches(parts: &[String], key: &str) -> bool {
    let [head, middle @ .., tail] = parts else {
        return parts.first().is_some_and(|part| part == key);
    };
    let Some(rest) = key.strip_prefix(head.as_str()) else {
        return false;
    };
    let Some(mut rest) = rest.strip_suffix(tail.as_str()) else {
        return false;
    };
    for part in middle {
        match rest.split_once(part.as_str()) {
            Some((_, after)) => rest = after,
            None => return false,
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn path(text: &str) -> TypedPath {
        TypedPath::parse(text).unwrap()
    }

    #[test]
    fn glob_matches_within_one_segment_and_the_whole_path() {
        let cases = [
            ("/a*b*c", "/abc", true),
            ("/a*b*c", "/aXbYc", true),
            ("/a*b*c", "/acb", false),
            ("/xy*yx", "/xyx", false),
            ("/*", "/a/b", false),
            ("/*/b", "/a/b", true),
            ("/a", "/a/b", false),
            ("/a/b", "/a", false),
            ("/#*", "/#12", true),
            ("/~0*", "/~0x", true),
        ];
        for (glob, text, want) in cases {
            let glob = Glob::parse(glob).unwrap();
            assert_eq!(glob.matches(&path(text)), want, "{glob:?} {text}");
        }
    }

    #[test]
    fn glob_parse_follows_the_grammar() {
        for valid in ["/*", "/#*", "/~2*", "/a$*", "/*a~1*", "/#-3", "/~3x"] {
            assert!(Glob::parse(valid).is_some(), "{valid}");
        }
        for malformed in ["/a~2*", "/*~2", "/~*", "/a~", "/#", "/#a", "/*a**"] {
            assert!(Glob::parse(malformed).is_none(), "{malformed}");
        }
    }

    #[test]
    fn config_error_names_its_field() {
        let text = "schema = \"tolerance.v1\"\n[default]\nulps = 1.5\n";
        let error = Tolerance::from_toml(text).unwrap_err();
        assert_eq!(error.kind(), ConfigErrorKind::InvalidValue);
        assert_eq!(error.to_string(), "invalid tolerance value at default.ulps");
    }

    #[test]
    fn config_values_of_the_wrong_type_are_invalid() {
        let base = "schema = \"tolerance.v1\"\n[default]\nulps = 4\n";
        let cases = [
            "schema = 1\n[default]\nulps = 4\n".to_owned(),
            "schema = \"tolerance.v1\"\ndefault = 4\n".to_owned(),
            format!("override = 1\n{base}"),
            format!("override = [1]\n{base}"),
            format!("exclude = 1\n{base}"),
            format!("{base}[exclude]\nkeys = \"/a\"\n"),
            format!("{base}[exclude]\nkeys = [1]\n"),
            format!(
                "{base}[[override]]\nkeys = [\"/a\"]\nrel = 1\nreason = \"r\"\nissue = \"#1\"\n"
            ),
            format!("{base}[[override]]\nkeys = [\"/a\"]\nulps = 1\nreason = 1\nissue = \"#1\"\n"),
        ];
        for text in cases {
            let error = Tolerance::from_toml(&text).unwrap_err();
            assert_eq!(error.kind(), ConfigErrorKind::InvalidValue, "{text}");
        }
    }

    #[test]
    fn rel_zero_may_be_written_as_an_integer() {
        let text = "schema = \"tolerance.v1\"\n[default]\nulps = 4\n[[override]]\n\
                    keys = [\"/a\"]\nrel = 0\nreason = \"r\"\nissue = \"#1\"\n";
        let tolerance = Tolerance::from_toml(text).unwrap();
        let rule = tolerance.resolve(&path("/a"), Level::L1).unwrap();
        assert_eq!(
            rule,
            Some(Rule {
                ulps: 4,
                rel: Some(0.0)
            })
        );
    }

    #[test]
    fn level_parses_its_six_names_only() {
        assert_eq!("L6".parse::<Level>().unwrap(), Level::L6);
        let error = "L0".parse::<Level>().unwrap_err();
        assert_eq!(error.kind(), ConfigErrorKind::InvalidValue);
    }
}
