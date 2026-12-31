//! `tests/crosscheck/meta/pin_divergences.toml`: what each stage and parser test measures to
//! differ from PoB at the pin, and the tallies it pins, so a pin bump re-measures them in one file.

use std::collections::{BTreeMap, BTreeSet, btree_map};
use std::fmt;
use std::fs;
use std::panic::{self, AssertUnwindSafe};
use std::path::Path;

use serde::Deserialize;
use sha2::{Digest, Sha256};

use crate::Error;
use crate::inventory::SliceName;

/// The file, from the repository root.
pub const PATH: &str = "tests/crosscheck/meta/pin_divergences.toml";

const SCHEMA: &str = "pin-divergences.v1";

const SLICES: &str = "tests/crosscheck/fixtures-inventory/slices";

/// The pin divergences of every check, measured at one PoB commit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PinDivergences {
    pob_commit: String,
    checks: BTreeMap<String, Check>,
    tests: BTreeMap<String, Entry>,
}

/// One check's pin divergences: the ids it finds differing from PoB, and its pinned tallies.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Check {
    owner: String,
    diverging: BTreeMap<String, Entry>,
    counts: BTreeMap<String, u64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Entry {
    catch_up: Vec<String>,
    count: u64,
    fails_with: Option<String>,
}

/// How a measurement differs from a [`Check`]. Empty when they agree.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Drift {
    /// Listed ids that no longer diverge.
    pub stale: Vec<String>,
    /// Diverging ids that are not listed.
    pub unlisted: Vec<String>,
    /// Each id measured a number of times other than listed (once, unless the entry gives a
    /// `count`): the id, the listed and the measured number.
    pub repeated: Vec<(String, u64, u64)>,
    /// The `catch_up` tags of each stale id that lists any.
    pub catch_up: BTreeMap<String, Vec<String>>,
    /// Each listed test that failed otherwise than listed, or whose entry gives no
    /// `fails_with`: its id and its panic message.
    pub failed_otherwise: Vec<(String, String)>,
    /// Each tally whose measured value is not the listed one: its name, the listed value and the
    /// measured value, `None` where one side lacks it.
    pub counts: Vec<(String, Option<u64>, Option<u64>)>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    schema: String,
    pob_commit: String,
    #[serde(default)]
    tests: Vec<RawEntry>,
    #[serde(default)]
    check: Vec<RawCheck>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawCheck {
    name: String,
    owner: String,
    #[serde(default)]
    diverging: Vec<RawEntry>,
    #[serde(default)]
    counts: BTreeMap<String, u64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawEntry {
    id: String,
    reason: String,
    #[serde(default)]
    catch_up: Vec<String>,
    #[serde(default = "one")]
    count: u64,
    fails_with: Option<String>,
    items: Option<Items>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Items {
    Listed(Vec<String>),
    Slices(SliceItems),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SliceItems {
    slices: Vec<String>,
    #[serde(default)]
    except: Vec<String>,
}

#[derive(Deserialize)]
struct SliceFixtures {
    #[serde(default)]
    fixtures: Vec<String>,
}

fn one() -> u64 {
    1
}

impl PinDivergences {
    /// Reads [`PATH`] of the repository at `root`.
    ///
    /// # Errors
    ///
    /// [`Error::Io`] when the file does not read; otherwise as [`Self::from_toml`].
    pub fn load(root: &Path) -> Result<Self, Error> {
        let read = |path: &str| {
            fs::read_to_string(root.join(path))
                .map_err(|source| Error::io(format!("read {path}"), source))
        };
        Self::from_toml(&read(PATH)?, read)
    }

    /// Parses the file's text. `read` returns the text of a repository-relative path; it is
    /// called only for the slice files an `items = { slices }` entry names.
    ///
    /// # Errors
    ///
    /// [`Error::Schema`] when `text` is not of the file's shape; [`Error::Invalid`] for a check
    /// listed twice, an id listed twice in one list, an empty name, owner, id, reason or
    /// `catch_up` tag, a zero `count`, a check entry with a `fails_with`, a test without one or with
    /// a `count` or `items`, or `items`, `slices` or `except` that the header of [`PATH`] rejects.
    /// Errors of `read` pass through.
    pub fn from_toml(
        text: &str,
        read: impl Fn(&str) -> Result<String, Error>,
    ) -> Result<Self, Error> {
        let schema_error = |source: Box<dyn std::error::Error + Send + Sync>| Error::Schema {
            what: "pin_divergences.toml",
            source,
        };
        let file: File = toml::from_str(text).map_err(|e| schema_error(e.into()))?;
        if file.schema != SCHEMA {
            return Err(schema_error(format!("schema {:?}", file.schema).into()));
        }
        let mut checks = BTreeMap::new();
        for raw in file.check {
            if raw.name.trim().is_empty() || raw.owner.trim().is_empty() {
                return Err(Error::invalid("pin divergence check name", &raw.name));
            }
            let diverging = entries(raw.diverging, Listing::Ids, &read)?;
            let check = Check {
                owner: raw.owner,
                diverging,
                counts: raw.counts,
            };
            if checks.insert(raw.name.clone(), check).is_some() {
                return Err(Error::invalid("pin divergence check name", &raw.name));
            }
        }
        Ok(Self {
            pob_commit: file.pob_commit,
            checks,
            tests: entries(file.tests, Listing::Tests, &read)?,
        })
    }

    /// Reads the file of the repository this crate is built from.
    ///
    /// # Errors
    ///
    /// As [`Self::load`].
    pub fn committed() -> Result<Self, Error> {
        Self::load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."))
    }

    /// The PoB commit the divergences were measured at.
    #[must_use]
    pub fn pob_commit(&self) -> &str {
        &self.pob_commit
    }

    /// Each check's name and the repository path of the test that reads it.
    pub fn owners(&self) -> impl Iterator<Item = (&str, &str)> {
        (self.checks.iter()).map(|(name, check)| (name.as_str(), check.owner.as_str()))
    }

    /// Whether the test source `source` reads the check `name`: it calls `check("<name>")`.
    #[must_use]
    pub fn reads(source: &str, name: &str) -> bool {
        source.contains(&format!("check(\"{name}\")"))
    }

    /// Whether `source` runs `<test>` through the list: it has a line `fn <test>() {` not directly
    /// under `#[test]`, and invokes `tc_crosscheck::at_pin!(<test>);`.
    #[must_use]
    pub fn runs(source: &str, test: &str) -> bool {
        let lines: Vec<&str> = source.lines().map(str::trim).collect();
        let signature = format!("fn {test}() {{");
        let Some(at) = lines.iter().position(|line| *line == signature) else {
            return false;
        };
        let attribute = at.checked_sub(1).and_then(|before| lines.get(before));
        let compact: String = source.split_whitespace().collect();
        attribute != Some(&"#[test]")
            && compact.contains(&format!("tc_crosscheck::at_pin!({test});"))
    }

    /// Whether the body of `fn <test>() {` in `source` holds at most one assertion macro (a name
    /// holding `assert`, or `panic`, `unreachable`, `todo` or `unimplemented`, called with `!`),
    /// none in a loop or a closure, outside strings and comments. Called functions are not read.
    #[must_use]
    pub fn asserts_once(source: &str, test: &str) -> bool {
        let tokens = tokens(source);
        let signature = [
            Token::Word("fn"),
            Token::Word(test),
            Token::Punct('('),
            Token::Punct(')'),
            Token::Punct('{'),
        ];
        let Some(start) = tokens.windows(5).position(|window| window == signature) else {
            return false;
        };
        let mut scan = Scan::default();
        for at in start + 4..tokens.len() {
            let token = |at: Option<usize>| at.and_then(|at| tokens.get(at));
            let (before, next) = (token(at.checked_sub(1)), token(Some(at + 1)));
            if let Some(verdict) = token(Some(at)).and_then(|now| scan.step(before, now, next)) {
                return verdict;
            }
        }
        false
    }

    /// The tests listed as failing, each as `<repository path>::<test function>`.
    pub fn failing_tests(&self) -> impl Iterator<Item = &str> {
        self.tests.keys().map(String::as_str)
    }

    /// Runs `test` as `id`, `<repository path>::<test function>`. An unlisted test runs as is.
    /// A listed one must panic with exactly its `fails_with`; nothing after that panic is checked.
    ///
    /// # Errors
    ///
    /// The [`Drift`] when a listed test passes, or panics with another message.
    pub fn run(&self, id: &str, test: impl FnOnce()) -> Result<(), Box<Drift>> {
        let Some(entry) = self.tests.get(id) else {
            test();
            return Ok(());
        };
        let message = match panic::catch_unwind(AssertUnwindSafe(test)) {
            Ok(()) => {
                let catch_up = (!entry.catch_up.is_empty())
                    .then(|| BTreeMap::from([(id.to_owned(), entry.catch_up.clone())]));
                return Drift {
                    stale: vec![id.to_owned()],
                    catch_up: catch_up.unwrap_or_default(),
                    ..Drift::default()
                }
                .into_result();
            }
            Err(payload) => (payload.downcast_ref::<String>().cloned()).or_else(|| {
                payload
                    .downcast_ref::<&str>()
                    .map(|text| (*text).to_owned())
            }),
        };
        let message = message.unwrap_or_default();
        if entry.fails_with.as_deref() == Some(message.as_str()) {
            return Ok(());
        }
        Drift {
            failed_otherwise: vec![(id.to_owned(), message)],
            ..Drift::default()
        }
        .into_result()
    }

    /// The check named `name`.
    ///
    /// # Errors
    ///
    /// [`Error::Invalid`] when the file lists no such check.
    pub fn check(&self, name: &str) -> Result<&Check, Error> {
        (self.checks.get(name)).ok_or_else(|| Error::invalid("pin divergence check", name))
    }
}

/// An id for a set of lines too long to list: `<n> sha256=<the first 16 hex digits of the sha256
/// of the lines in the given order, each ended by a newline>`.
#[must_use]
pub fn digest<L: AsRef<str>>(lines: &[L]) -> String {
    let mut hasher = Sha256::new();
    for line in lines {
        hasher.update(line.as_ref());
        hasher.update(b"\n");
    }
    let digest = hasher.finalize();
    let hex: String = digest.iter().take(8).map(|b| format!("{b:02x}")).collect();
    format!("{} sha256={hex}", lines.len())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Token<'s> {
    Word(&'s str),
    Punct(char),
}

/// The state of [`PinDivergences::asserts_once`] in a function body.
#[derive(Default)]
struct Scan {
    /// Each open `{`: whether its body may run more than once (a loop or a closure body).
    blocks: Vec<bool>,
    /// The open `(` and `[`.
    depth: usize,
    /// The `depth` of a `for`, `while` or `loop` whose body has not opened yet.
    pending_loop: Option<usize>,
    /// Inside the parameters of a closure.
    in_params: bool,
    /// The closure just closed its parameters with a `{` next: its body block repeats.
    closure_block: bool,
    /// Each open closure body without braces, as the `depth` and the number of `blocks` at it.
    closures: Vec<(usize, usize)>,
    assertions: usize,
}

impl Scan {
    /// Takes `now`, between `before` and `next`; the verdict once the body closes or repeats an
    /// assertion.
    fn step(
        &mut self,
        before: Option<&Token<'_>>,
        now: &Token<'_>,
        next: Option<&Token<'_>>,
    ) -> Option<bool> {
        if self.in_params {
            if *now == Token::Punct('|') {
                self.in_params = false;
                if next == Some(&Token::Punct('{')) {
                    self.closure_block = true;
                } else {
                    self.closures.push((self.depth, self.blocks.len()));
                }
            }
            return None;
        }
        match *now {
            Token::Punct('(' | '[') => self.depth += 1,
            Token::Punct(')' | ']') => {
                self.depth = self.depth.saturating_sub(1);
                self.close_closures();
            }
            Token::Punct(',' | ';') => {
                let here = (self.depth, self.blocks.len());
                while self.closures.last() == Some(&here) {
                    self.closures.pop();
                }
            }
            Token::Punct('{') => {
                let looped = self.pending_loop == Some(self.depth);
                if looped {
                    self.pending_loop = None;
                }
                let repeats = looped || std::mem::take(&mut self.closure_block) || self.repeats();
                self.blocks.push(repeats);
            }
            Token::Punct('}') => {
                self.blocks.pop();
                self.close_closures();
                if self.blocks.is_empty() {
                    return Some(self.assertions <= 1);
                }
            }
            Token::Punct('|') if opens_closure(before) => self.in_params = true,
            Token::Word("for" | "while" | "loop") => self.pending_loop = Some(self.depth),
            Token::Word(word) if next == Some(&Token::Punct('!')) && asserts(word) => {
                if self.repeats() || self.pending_loop.is_some() {
                    return Some(false);
                }
                self.assertions += 1;
            }
            _ => {}
        }
        None
    }

    fn repeats(&self) -> bool {
        self.blocks.last() == Some(&true) || !self.closures.is_empty()
    }

    fn close_closures(&mut self) {
        while let Some(&(depth, blocks)) = self.closures.last() {
            if depth <= self.depth && blocks <= self.blocks.len() {
                break;
            }
            self.closures.pop();
        }
    }
}

/// Whether a `|` after `before` starts a closure's parameters rather than an `or`.
fn opens_closure(before: Option<&Token<'_>>) -> bool {
    matches!(
        before,
        None | Some(Token::Punct('(' | '[' | '{' | ',' | ';' | '=' | '!' | ':'))
            | Some(Token::Word("move" | "return"))
    )
}

fn asserts(word: &str) -> bool {
    word.contains("assert") || matches!(word, "panic" | "unreachable" | "todo" | "unimplemented")
}

fn tokens(source: &str) -> Vec<Token<'_>> {
    let mut tokens = Vec::new();
    let mut rest = source;
    while let Some(c) = rest.chars().next() {
        let skipped = if rest.starts_with("//") {
            rest.find('\n').unwrap_or(rest.len())
        } else if rest.starts_with("/*") {
            rest.find("*/").map_or(rest.len(), |end| end + 2)
        } else if c == '"' {
            quoted(rest)
        } else if c == '\'' {
            character(rest)
        } else if c.is_alphabetic() || c == '_' {
            let len = rest
                .find(|c: char| !(c.is_alphanumeric() || c == '_'))
                .unwrap_or(rest.len());
            let (word, after) = rest.split_at(len);
            match (word, after.chars().next()) {
                ("r" | "br", _) if after.trim_start_matches('#').starts_with('"') => {
                    len + raw(after)
                }
                ("b", Some('"')) => len + quoted(after),
                ("b", Some('\'')) => len + character(after),
                _ => {
                    tokens.push(Token::Word(word));
                    len
                }
            }
        } else {
            if !c.is_whitespace() {
                tokens.push(Token::Punct(c));
            }
            c.len_utf8()
        };
        rest = rest.get(skipped.max(1)..).unwrap_or_default();
    }
    tokens
}

fn quoted(text: &str) -> usize {
    let mut escaped = false;
    for (at, c) in text.char_indices().skip(1) {
        match c {
            '"' if !escaped => return at + 1,
            '\\' => escaped = !escaped,
            _ => escaped = false,
        }
    }
    text.len()
}

fn raw(text: &str) -> usize {
    let hashes = text.len() - text.trim_start_matches('#').len();
    let close = format!("\"{}", "#".repeat(hashes));
    let open = hashes + 1;
    text.get(open..)
        .and_then(|body| body.find(&close))
        .map_or(text.len(), |end| open + end + close.len())
}

fn character(text: &str) -> usize {
    let mut chars = text.char_indices().skip(1);
    match (chars.next(), chars.next()) {
        (Some((_, '\\')), _) => text
            .get(3..)
            .and_then(|after| after.find('\''))
            .map_or(text.len(), |end| end + 4),
        (Some(_), Some((at, '\''))) => at + 1,
        _ => 1,
    }
}

/// Defines the test `<test>::at_pin`, which runs `fn <test>()` (no `#[test]` of its own) through
/// the committed list as [`PinDivergences::run`] does, with the id `<file!()>::<test>`.
#[macro_export]
macro_rules! at_pin {
    ($test:ident) => {
        mod $test {
            #[test]
            fn at_pin() {
                let known = $crate::pin_divergences::PinDivergences::committed();
                let known = known.unwrap_or_else(|err| panic!("{err}"));
                let id = concat!(file!(), "::", stringify!($test));
                if let Err(drift) = known.run(id, super::$test) {
                    panic!("{drift}");
                }
            }
        }
    };
}

/// What the entries of a list name: ids a check measures, or tests that must fail.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Listing {
    Ids,
    Tests,
}

fn entries(
    raw: Vec<RawEntry>,
    listing: Listing,
    read: &impl Fn(&str) -> Result<String, Error>,
) -> Result<BTreeMap<String, Entry>, Error> {
    let mut entries = BTreeMap::new();
    for entry in raw {
        let blank = |text: &String| text.trim().is_empty();
        let fits = match listing {
            Listing::Ids => {
                entry.fails_with.is_none() && (entry.items.is_none() || entry.count == 1)
            }
            Listing::Tests => {
                entry.count == 1
                    && entry.items.is_none()
                    && entry.fails_with.as_ref().is_some_and(|text| !blank(text))
            }
        };
        if blank(&entry.id)
            || blank(&entry.reason)
            || entry.catch_up.iter().any(blank)
            || !fits
            || entry.count == 0
        {
            return Err(Error::invalid("pin divergence entry", &entry.id));
        }
        let ids = match entry.items {
            None => vec![entry.id],
            Some(items) => (items.expand(read)?.iter())
                .map(|item| format!("{item} {}", entry.id))
                .collect(),
        };
        for id in ids {
            match entries.entry(id) {
                btree_map::Entry::Occupied(listed) => {
                    return Err(Error::invalid("pin divergence entry", listed.key()));
                }
                btree_map::Entry::Vacant(slot) => {
                    slot.insert(Entry {
                        catch_up: entry.catch_up.clone(),
                        count: entry.count,
                        fails_with: entry.fails_with.clone(),
                    });
                }
            }
        }
    }
    Ok(entries)
}

impl Items {
    fn expand(
        self,
        read: &impl Fn(&str) -> Result<String, Error>,
    ) -> Result<BTreeSet<String>, Error> {
        let invalid = |what: &str| Error::invalid("pin divergence items", what);
        match self {
            Self::Listed(items) => {
                let len = items.len();
                let set: BTreeSet<String> = items.into_iter().collect();
                if set.is_empty() || set.len() != len || set.iter().any(|i| i.trim().is_empty()) {
                    return Err(invalid(&set.into_iter().collect::<Vec<_>>().join(", ")));
                }
                Ok(set)
            }
            Self::Slices(SliceItems { slices, .. }) if slices.is_empty() => Err(invalid("slices")),
            Self::Slices(SliceItems { slices, except }) => {
                let mut fixtures = BTreeSet::new();
                for name in slices {
                    let name: SliceName = name.parse()?;
                    let path = format!("{SLICES}/{}.toml", name.as_str());
                    let slice: SliceFixtures =
                        toml::from_str(&read(&path)?).map_err(|_| invalid(&path))?;
                    if slice.fixtures.is_empty() {
                        return Err(invalid(&path));
                    }
                    fixtures.extend(slice.fixtures);
                }
                for fixture in except {
                    if !fixtures.remove(&fixture) {
                        return Err(invalid(&fixture));
                    }
                }
                if fixtures.is_empty() {
                    return Err(invalid("slices"));
                }
                Ok(fixtures)
            }
        }
    }
}

impl Check {
    /// Whether `id` is listed as diverging.
    #[must_use]
    pub fn lists(&self, id: &str) -> bool {
        self.diverging.contains_key(id)
    }

    /// Compares the ids a test measured diverging with the listed ones.
    ///
    /// # Errors
    ///
    /// The [`Drift`] when a listed id no longer diverges, an unlisted one does, or an id is
    /// measured a number of times other than listed.
    pub fn verify<I>(&self, diverging: I) -> Result<(), Box<Drift>>
    where
        I: IntoIterator,
        I::Item: AsRef<str>,
    {
        let mut measured = BTreeMap::<String, u64>::new();
        for id in diverging {
            *measured.entry(id.as_ref().to_owned()).or_default() += 1;
        }
        let listed = |id: &str| self.diverging.get(id).map_or(1, |entry| entry.count);
        let stale: Vec<String> = (self.diverging.keys())
            .filter(|id| !measured.contains_key(*id))
            .cloned()
            .collect();
        let drift = Drift {
            repeated: (measured.iter())
                .filter(|(id, times)| **times != listed(id))
                .map(|(id, times)| (id.clone(), listed(id), *times))
                .collect(),
            catch_up: (stale.iter())
                .filter_map(|id| {
                    let tags = &self.diverging.get(id)?.catch_up;
                    (!tags.is_empty()).then(|| (id.clone(), tags.clone()))
                })
                .collect(),
            stale,
            unlisted: (measured.into_keys())
                .filter(|id| !self.diverging.contains_key(id))
                .collect(),
            ..Drift::default()
        };
        drift.into_result()
    }

    /// Compares the tallies a test measured, by name, with the listed ones; every listed tally
    /// must be measured.
    ///
    /// # Errors
    ///
    /// The [`Drift`] when a tally differs, or is measured or listed only.
    pub fn verify_counts(&self, measured: &[(&str, u64)]) -> Result<(), Box<Drift>> {
        let measured: BTreeMap<&str, u64> = measured.iter().copied().collect();
        let names: BTreeSet<&str> = (self.counts.keys().map(String::as_str))
            .chain(measured.keys().copied())
            .collect();
        let counts = (names.into_iter())
            .map(|name| {
                (
                    name,
                    self.counts.get(name).copied(),
                    measured.get(name).copied(),
                )
            })
            .filter(|(_, listed, measured)| listed != measured)
            .map(|(name, listed, measured)| (name.to_owned(), listed, measured))
            .collect();
        Drift {
            counts,
            ..Drift::default()
        }
        .into_result()
    }
}

impl Drift {
    fn into_result(self) -> Result<(), Box<Self>> {
        if self == Self::default() {
            Ok(())
        } else {
            Err(Box::new(self))
        }
    }
}

impl fmt::Display for Drift {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(f, "measurement differs from {PATH}:")?;
        for id in &self.stale {
            match self.catch_up.get(id) {
                Some(tags) => writeln!(
                    f,
                    "  listed, no longer diverges: {id} (remove it in {})",
                    tags.join(", ")
                )?,
                None => writeln!(f, "  listed, no longer diverges: {id}")?,
            }
        }
        for id in &self.unlisted {
            writeln!(f, "  diverges, not listed: {id}")?;
        }
        for (id, listed, measured) in &self.repeated {
            writeln!(f, "  measured {measured} times, listed {listed}: {id}")?;
        }
        for (id, message) in &self.failed_otherwise {
            writeln!(f, "  fails otherwise than its fails_with: {id}: {message}")?;
        }
        for (name, listed, measured) in &self.counts {
            writeln!(
                f,
                "  count {name}: listed {listed:?}, measured {measured:?}"
            )?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEAD: &str = "schema = \"pin-divergences.v1\"\npob_commit = \"0123\"\n";

    fn read(path: &str) -> Result<String, Error> {
        match path.strip_prefix("tests/crosscheck/fixtures-inventory/slices/") {
            Some("S.toml") => Ok("name = \"S\"\nfixtures = [\"a\", \"b\"]\n".into()),
            Some("T.toml") => Ok("name = \"T\"\nfixtures = [\"b\", \"c\"]\n".into()),
            Some("U.toml") => Ok("name = \"U\"\nlevel = \"L0\"\n".into()),
            _ => Err(Error::invalid("path", path)),
        }
    }

    fn parse(checks: &str) -> Result<PinDivergences, Error> {
        PinDivergences::from_toml(&format!("{HEAD}{checks}"), read)
    }

    fn check(entries: &str) -> Result<PinDivergences, Error> {
        parse(&format!(
            "[[check]]\nname = \"a\"\nowner = \"t.rs\"\ndiverging = [{entries}]\n"
        ))
    }

    fn known() -> PinDivergences {
        parse(
            "tests = [{ id = \"t.rs::t1\", reason = \"r\", fails_with = \"boom\", catch_up = [\"C3\"] }]\n\
             [[check]]\nname = \"a\"\nowner = \"t/a.rs\"\n\
             diverging = [{ id = \"x\", reason = \"r\" }, { id = \"y\", reason = \"r\" }]\n\
             counts = { passed = 3, blocked = 1 }\n\
             [[check]]\nname = \"c\"\nowner = \"t/c.rs\"\n\
             diverging = [{ id = \"k\", reason = \"r\", count = 2, catch_up = [\"C1\", \"C11\"] }]\n\
             [[check]]\nname = \"b\"\nowner = \"t/b.rs\"\n",
        )
        .unwrap()
    }

    #[test]
    fn from_toml_reads_the_commit_and_each_check() {
        let known = known();
        assert_eq!(known.pob_commit(), "0123");
        let a = known.check("a").unwrap();
        assert!(a.lists("x") && a.lists("y") && !a.lists("z"));
        assert_eq!(known.check("b").unwrap().verify::<[&str; 0]>([]), Ok(()));
        let owners: Vec<_> = known.owners().collect();
        let names: Vec<_> = owners.iter().map(|(name, _)| *name).collect();
        assert_eq!(names, ["a", "b", "c"]);
        assert_eq!(owners[0], ("a", "t/a.rs"));
        assert_eq!(known.failing_tests().collect::<Vec<_>>(), ["t.rs::t1"]);
    }

    #[test]
    fn check_rejects_an_unlisted_name() {
        assert!(matches!(
            known().check("d"),
            Err(Error::Invalid {
                field: "pin divergence check",
                ..
            })
        ));
    }

    #[test]
    fn from_toml_rejects_another_schema_and_an_unknown_field() {
        let other = "schema = \"pin-divergences.v0\"\npob_commit = \"0123\"\n";
        assert!(matches!(
            PinDivergences::from_toml(other, read),
            Err(Error::Schema { .. })
        ));
        let extra = parse("[[check]]\nname = \"a\"\nowner = \"t.rs\"\nblocked = []\n");
        assert!(matches!(extra, Err(Error::Schema { .. })));
        let no_reason =
            parse("[[check]]\nname = \"a\"\nowner = \"t.rs\"\ndiverging = [{ id = \"x\" }]\n");
        assert!(matches!(no_reason, Err(Error::Schema { .. })));
        let no_owner = parse("[[check]]\nname = \"a\"\n");
        assert!(matches!(no_owner, Err(Error::Schema { .. })));
    }

    #[test]
    fn from_toml_rejects_a_repeated_check_or_id_and_an_empty_reason() {
        for checks in [
            "[[check]]\nname = \"a\"\nowner = \"t.rs\"\n[[check]]\nname = \"a\"\nowner = \"t.rs\"\n",
            "[[check]]\nname = \" \"\nowner = \"t.rs\"\n",
            "[[check]]\nname = \"a\"\nowner = \"\"\n",
            "[[check]]\nname = \"a\"\nowner = \"t.rs\"\n\
             diverging = [{ id = \"x\", reason = \"r\" }, { id = \"x\", reason = \"s\" }]\n",
            "[[check]]\nname = \"a\"\nowner = \"t.rs\"\ndiverging = [{ id = \"x\", reason = \" \" }]\n",
            "[[check]]\nname = \"a\"\nowner = \"t.rs\"\n\
             diverging = [{ id = \"x\", reason = \"r\", count = 0 }]\n",
            "[[check]]\nname = \"a\"\nowner = \"t.rs\"\n\
             diverging = [{ id = \"x\", reason = \"r\", catch_up = [\"\"] }]\n",
            "[[check]]\nname = \"a\"\nowner = \"t.rs\"\n\
             diverging = [{ id = \"x\", reason = \"r\", fails_with = \"m\" }]\n",
            "tests = [{ id = \"t.rs::t\", reason = \"r\" }]\n",
            "tests = [{ id = \"t.rs::t\", reason = \"r\", fails_with = \"m\", count = 2 }]\n",
            "tests = [{ id = \"t.rs::t\", reason = \"r\", fails_with = \" \" }]\n",
            "tests = [{ id = \"t.rs::t\", reason = \"r\", fails_with = \"m\", items = [\"a\"] }]\n",
        ] {
            assert!(
                matches!(parse(checks), Err(Error::Invalid { .. })),
                "{checks}"
            );
        }
    }

    #[test]
    fn items_expand_to_one_id_per_listed_item_or_slice_fixture() {
        let known = check(
            "{ id = \"k\", reason = \"r\", items = [\"p\", \"q\"], catch_up = [\"C1\"] },\
             { id = \"j\", reason = \"r\", items = { slices = [\"S\", \"T\"] } },\
             { id = \"k\", reason = \"r\", items = { slices = [\"T\"] } },\
             { id = \"i\", reason = \"r\", items = { slices = [\"S\", \"T\"], except = [\"b\"] } }",
        )
        .unwrap();
        let a = known.check("a").unwrap();
        let ids = [
            "p k", "q k", "a j", "b j", "c j", "b k", "c k", "a i", "c i",
        ];
        assert_eq!(a.verify(ids), Ok(()));
        let drift = a.verify(&ids[1..]).unwrap_err();
        assert_eq!(drift.stale, ["p k"]);
        assert_eq!(drift.catch_up["p k"], ["C1"]);
    }

    #[test]
    fn items_reject_a_count_an_empty_or_repeated_list_a_bad_slice_or_a_repeated_id() {
        for entries in [
            "{ id = \"k\", reason = \"r\", items = [\"p\"], count = 2 }",
            "{ id = \"k\", reason = \"r\", items = [] }",
            "{ id = \"k\", reason = \"r\", items = [\"p\", \"p\"] }",
            "{ id = \"k\", reason = \"r\", items = [\" \"] }",
            "{ id = \"k\", reason = \"r\", items = { slices = [] } }",
            "{ id = \"k\", reason = \"r\", items = { slices = [\"V\"] } }",
            "{ id = \"k\", reason = \"r\", items = { slices = [\"U\"] } }",
            "{ id = \"k\", reason = \"r\", items = { slices = [\"../S\"] } }",
            "{ id = \"k\", reason = \"r\", items = { slices = [\"S\"], except = [\"c\"] } }",
            "{ id = \"k\", reason = \"r\", items = { slices = [\"S\"], except = [\"a\", \"b\"] } }",
            "{ id = \"k\", reason = \"r\", items = [\"a\"] }, \
             { id = \"k\", reason = \"r\", items = { slices = [\"S\"] } }",
            "{ id = \"a k\", reason = \"r\" }, { id = \"k\", reason = \"r\", items = [\"a\"] }",
        ] {
            assert!(
                matches!(check(entries), Err(Error::Invalid { .. })),
                "{entries}"
            );
        }
        let unknown = check("{ id = \"k\", reason = \"r\", items = { names = [\"S\"] } }");
        assert!(matches!(unknown, Err(Error::Schema { .. })));
    }

    #[test]
    fn verify_accepts_exactly_the_listed_ids_in_any_order() {
        let a = known();
        let a = a.check("a").unwrap();
        assert_eq!(a.verify(["y", "x"]), Ok(()));
    }

    #[test]
    fn verify_names_an_id_measured_twice() {
        let a = known();
        let drift = a.check("a").unwrap().verify(["x", "y", "x"]).unwrap_err();
        assert_eq!(drift.repeated, [("x".to_owned(), 1, 2)]);
        assert!(drift.stale.is_empty() && drift.unlisted.is_empty());
    }

    #[test]
    fn verify_accepts_an_id_measured_exactly_its_count_times() {
        let known = known();
        let c = known.check("c").unwrap();
        assert_eq!(c.verify(["k", "k"]), Ok(()));
        let drift = c.verify(["k", "k", "k"]).unwrap_err();
        assert_eq!(drift.repeated, [("k".to_owned(), 2, 3)]);
        assert_eq!(
            c.verify(["k"]).unwrap_err().repeated,
            [("k".to_owned(), 2, 1)]
        );
    }

    #[test]
    fn verify_names_the_catch_up_of_a_stale_id() {
        let known = known();
        let drift = known
            .check("c")
            .unwrap()
            .verify::<[&str; 0]>([])
            .unwrap_err();
        assert_eq!(drift.stale, ["k"]);
        let tags = BTreeMap::from([("k".to_owned(), vec!["C1".to_owned(), "C11".to_owned()])]);
        assert_eq!(drift.catch_up, tags);
        assert!(
            drift
                .to_string()
                .contains("no longer diverges: k (remove it in C1, C11)")
        );
        let drift = known.check("a").unwrap().verify(["x"]).unwrap_err();
        assert!(drift.catch_up.is_empty());
    }

    #[test]
    fn reads_needs_the_check_call_not_only_the_name() {
        assert!(PinDivergences::reads(
            "known.check(\"a.b\").unwrap()",
            "a.b"
        ));
        assert!(!PinDivergences::reads("match name { \"a.b\" => 1 }", "a.b"));
        assert!(!PinDivergences::reads("known.check(\"a.bc\")", "a.b"));
    }

    #[test]
    fn verify_names_stale_and_unlisted_ids() {
        let a = known();
        let drift = a.check("a").unwrap().verify(["x", "z"]).unwrap_err();
        assert_eq!(drift.stale, ["y"]);
        assert_eq!(drift.unlisted, ["z"]);
        assert!(drift.counts.is_empty());
    }

    #[test]
    fn verify_counts_accepts_exactly_the_listed_tallies() {
        let a = known();
        let a = a.check("a").unwrap();
        assert_eq!(a.verify_counts(&[("blocked", 1), ("passed", 3)]), Ok(()));
    }

    #[test]
    fn verify_counts_names_a_differing_missing_or_unlisted_tally() {
        let a = known();
        let drift = (a.check("a").unwrap())
            .verify_counts(&[("passed", 4), ("extra", 0)])
            .unwrap_err();
        assert_eq!(
            drift.counts,
            [
                ("blocked".to_owned(), Some(1), None),
                ("extra".to_owned(), None, Some(0)),
                ("passed".to_owned(), Some(3), Some(4)),
            ]
        );
        assert!(drift.stale.is_empty() && drift.unlisted.is_empty() && drift.repeated.is_empty());
    }

    #[test]
    fn run_runs_an_unlisted_test_as_it_is() {
        let known = known();
        let mut ran = false;
        assert_eq!(known.run("t.rs::t2", || ran = true), Ok(()));
        assert!(ran);
    }

    #[test]
    fn run_accepts_a_listed_test_that_fails_with_the_listed_message() {
        let known = known();
        assert_eq!(known.run("t.rs::t1", || panic!("boom")), Ok(()));
        let owned = String::from("boom");
        assert_eq!(
            known.run("t.rs::t1", || std::panic::panic_any(owned)),
            Ok(())
        );
    }

    #[test]
    fn run_names_a_listed_test_that_passes_with_its_catch_up() {
        let known = known();
        let drift = known.run("t.rs::t1", || ()).unwrap_err();
        assert_eq!(drift.stale, ["t.rs::t1"]);
        assert_eq!(drift.catch_up["t.rs::t1"], ["C3"]);
    }

    #[test]
    fn run_names_a_listed_test_that_fails_otherwise() {
        let known = known();
        let drift = known.run("t.rs::t1", || panic!("other")).unwrap_err();
        let failed = [("t.rs::t1".to_owned(), "other".to_owned())];
        assert_eq!(drift.failed_otherwise, failed);
        let text = drift.to_string();
        assert!(text.contains("fails otherwise than its fails_with: t.rs::t1: other"));
        let drift = known.run("t.rs::t1", || panic!("a boom here")).unwrap_err();
        assert_eq!(drift.failed_otherwise[0].1, "a boom here");
    }

    #[test]
    fn digest_counts_the_lines_and_hashes_them_in_order() {
        assert_eq!(digest::<&str>(&[]), "0 sha256=e3b0c44298fc1c14");
        assert_eq!(digest(&["a"]), "1 sha256=87428fc522803d31");
        assert_ne!(digest(&["a", "b"]), digest(&["b", "a"]));
    }

    #[test]
    fn asserts_once_accepts_one_assertion_or_none_outside_a_loop() {
        let once = "fn t() {\n    let x = f().unwrap();\n    assert_eq!(x, 1);\n}\n";
        assert!(PinDivergences::asserts_once(once, "t"));
        assert!(PinDivergences::asserts_once(
            "fn t() { f().unwrap(); }",
            "t"
        ));
        let blocks = "fn t() { let x = { g() }; if x { h() } insta::assert_snapshot!(x); }";
        assert!(PinDivergences::asserts_once(blocks, "t"));
        let around =
            "fn t() { let v: Vec<_> = xs.iter().map(|x| x | 1).collect(); assert!(a || b); }";
        assert!(PinDivergences::asserts_once(around, "t"));
    }

    #[test]
    fn asserts_once_rejects_a_second_assertion_or_one_in_a_loop() {
        for source in [
            "fn t() { assert!(a); assert_eq!(b, c); }",
            "fn t() { assert!(a); panic!(\"b\"); }",
            "fn t() { for x in xs { assert!(x); } }",
            "fn t() { while go() { if x { debug_assert!(x); } } }",
            "fn t() { xs.iter().for_each(|x| assert!(x)); }",
            "fn t() { for x in [0; 3] { assert!(x) } }",
            "fn t() { for x in xs.iter().filter(|x| { p(x) }) { assert!(x) } }",
            "fn t() { xs.iter().map(|x| assert!(x)).count(); }",
            "fn t() { let check = |x| assert_eq!(x, 1); check(a); }",
            "fn t() { let check = move || { assert!(a) }; check(); }",
            "fn t() { loop { unreachable!() } }",
            "fn u() {}",
        ] {
            assert!(!PinDivergences::asserts_once(source, "t"), "{source}");
        }
    }

    #[test]
    fn asserts_once_reads_only_the_function_and_skips_literals_and_comments() {
        let source = concat!(
            "fn t() {\n",
            "    // assert!(a); for x in xs {\n",
            "    /* panic!() */ let s = \"assert!(b) for { \\\" }\";\n",
            "    let r = r#\"panic!(\"c\")\"#;\n",
            "    let (c, d, e) = ('{', '\\'', b'}');\n",
            "    let l: &'static str = s;\n",
            "    assert!(l.is_empty());\n",
            "}\n",
            "fn u() { assert!(a); assert!(b); }\n",
        );
        assert!(PinDivergences::asserts_once(source, "t"));
        assert!(!PinDivergences::asserts_once(source, "u"));
    }

    #[test]
    fn runs_needs_the_macro_and_a_function_without_its_own_test_attribute() {
        let through = "fn t() {\n}\ntc_crosscheck::at_pin!(t);\n";
        assert!(PinDivergences::runs(through, "t"));
        let wrapped = "tc_crosscheck::at_pin!(\n    t\n);\nfn t() {\n}\n";
        assert!(PinDivergences::runs(wrapped, "t"));
        assert!(PinDivergences::runs(
            &format!("#[test]\nfn u() {{}}\n{through}"),
            "t"
        ));
        assert!(!PinDivergences::runs(
            &format!("    #[test]\n    {through}"),
            "t"
        ));
        assert!(!PinDivergences::runs(
            "fn t() {\n}\nat_pin(\"t\", t);\n",
            "t"
        ));
        assert!(!PinDivergences::runs(
            "fn t2() {\n}\ntc_crosscheck::at_pin!(t2);\n",
            "t"
        ));
    }
}
