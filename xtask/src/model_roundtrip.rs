//! `cargo xtask model-roundtrip`: converts every mod of the data dump to the typed model and back,
//! and fails unless each one re-encodes to the dumped bytes (PLAN M1-02, design note 0001 §6).

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail, ensure};
use bitflags::Flags;
use serde::Deserialize;
use tc_core::canon::{self, CanonKey, CanonValue, IntKey, TypedPath};
use tc_core::model::{
    Fallback, KeywordFlags, LuaTable, ModFlags, ModValue, Modifier, TableKey, TagKind,
};
use tc_core::{Error, ModProblem};

use crate::schema::Schema;

/// Where `cargo xtask harness run dump_data` writes the dump, relative to the repository root.
pub const DEFAULT_DIR: &str = ".cache/harness/dump_data";

const SCHEMA: &str = "dump-data-manifest.v0";
const MANIFEST: &str = "manifest.json";
const ENUMS: &str = "enums.json";

/// The fallback reasons of a raw tag, in report order.
const RAW_REASONS: [&str; 3] = ["Deferred", "UnrecognisedType", "UnexpectedShape"];

/// Runs the round trip on the dump in `--dir`, or in [`DEFAULT_DIR`] under `root`, prints the
/// report and fails on any failure.
pub fn run(root: &Path, args: &[&str]) -> Result<()> {
    let dir = match args {
        [] => root.join(DEFAULT_DIR),
        ["--dir", dir] => PathBuf::from(dir),
        _ => bail!("usage: cargo xtask model-roundtrip [--dir <dump directory>]"),
    };
    let report = check(root, &dir)?;
    print!("{report}");
    ensure!(
        report.failures.is_empty(),
        "{} mod(s) do not round-trip",
        report.failures.len()
    );
    Ok(())
}

/// The outcome of a round trip over a whole dump.
#[derive(Debug, Default)]
pub struct Report {
    /// Mods found at the manifest's mod paths.
    pub mods: usize,
    /// Mods nested in the values and raw tags of the decoded mods, at any depth.
    pub nested: usize,
    /// Decoded mods, nested ones included, by PoB mod type.
    pub kinds: BTreeMap<&'static str, usize>,
    /// Typed tags by kind.
    pub typed_tags: BTreeMap<&'static str, usize>,
    /// Raw tags by fallback reason, then by the tag's `type`.
    pub raw_tags: BTreeMap<&'static str, BTreeMap<String, usize>>,
    /// The flag tables checked against PoB's, with their sizes.
    pub flags: BTreeMap<&'static str, usize>,
    /// Every mod that does not round-trip, in dump order.
    pub failures: Vec<Failure>,
}

/// A mod that does not round-trip.
#[derive(Debug, PartialEq)]
pub struct Failure {
    /// The dump file, relative to the dump directory.
    pub file: String,
    /// The one-based line of the file.
    pub line: usize,
    /// The typed path of the problem in the line.
    pub path: String,
    /// What is wrong there.
    pub problem: Problem,
}

/// Why a mod does not round-trip.
#[derive(Debug, PartialEq)]
pub enum Problem {
    /// The mod does not decode.
    Invalid(ModProblem),
    /// A tag falls back to its raw table because a field does not fit its typed shape.
    UnexpectedShape(Box<str>),
    /// The mod decodes, but re-encodes to other bytes.
    BytesDiffer,
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Invalid(problem) => write!(f, "{problem}"),
            Self::UnexpectedShape(field) => write!(f, "tag falls back on field {field:?}"),
            Self::BytesDiffer => f.write_str("re-encoded bytes differ"),
        }
    }
}

/// `manifest.json`, after it validates against its schema.
#[derive(Deserialize)]
struct Manifest {
    files: Vec<DumpFile>,
    mod_paths: BTreeMap<String, Vec<String>>,
}

#[derive(Deserialize)]
struct DumpFile {
    path: String,
    records: usize,
}

/// Checks the dump in `dir`: every declared file is canonical with its declared record count,
/// the flag tables in `enums.json` equal the model's constants both ways, and every mod at the mod paths round-trips byte-identically. `root`
/// holds the manifest schema.
///
/// Spec: crosscheck.md §15 (data dump v0), design note 0001 §6 (dump acceptance).
pub fn check(root: &Path, dir: &Path) -> Result<Report> {
    let manifest = read_manifest(root, dir)?;
    let mut report = Report::default();
    let mut found: BTreeSet<(&str, &str)> = BTreeSet::new();
    for file in &manifest.files {
        let records = read_records(dir, file)?;
        if file.path == ENUMS {
            let [enums] = records.as_slice() else {
                bail!("{ENUMS} must hold one record");
            };
            report.flags = check_flags(enums)?;
        }
        let globs = file
            .path
            .split_once('/')
            .and_then(|(group, _)| manifest.mod_paths.get_key_value(group));
        let Some((group, globs)) = globs else {
            continue;
        };
        for (line, record) in (1..).zip(&records) {
            for glob in globs {
                for (path, value) in tc_datagen::values_at(record, glob) {
                    found.insert((group, glob));
                    report.check_mod(value, &path, &file.path, line)?;
                }
            }
        }
    }
    ensure!(!report.flags.is_empty(), "the manifest declares no {ENUMS}");
    for (group, globs) in &manifest.mod_paths {
        for glob in globs {
            ensure!(
                found.contains(&(group.as_str(), glob.as_str())),
                "mod path {glob} of {group} finds no mod"
            );
        }
    }
    Ok(report)
}

fn read_manifest(root: &Path, dir: &Path) -> Result<Manifest> {
    let path = dir.join(MANIFEST);
    let text = fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))?;
    let manifest: serde_json::Value =
        serde_json::from_str(&text).with_context(|| format!("{MANIFEST} is not JSON"))?;
    Schema::load(root, SCHEMA)?
        .validate(&manifest)
        .with_context(|| format!("checking {MANIFEST}"))?;
    Ok(serde_json::from_value(manifest)?)
}

/// The records of `file`, one per line, each in canonical form so that re-encoding a value
/// gives back the dumped bytes.
fn read_records(dir: &Path, file: &DumpFile) -> Result<Vec<CanonValue>> {
    let path = dir.join(&file.path);
    let text = fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))?;
    let records = (1..)
        .zip(text.split_terminator('\n'))
        .map(|(line, text)| {
            let value = canon::decode(text.as_bytes())
                .with_context(|| format!("{}:{line} is not canon", file.path))?;
            ensure!(
                canon::encode(&value) == text,
                "{}:{line} is not in canonical form",
                file.path
            );
            Ok(value)
        })
        .collect::<Result<Vec<_>>>()?;
    ensure!(
        records.len() == file.records,
        "{} has {} records; the manifest declares {}",
        file.path,
        records.len(),
        file.records
    );
    Ok(records)
}

/// The keys `#1`, `#2`, … of a sequence. A table cannot hold 2^53 items, so every index it
/// needs has a key.
fn index_keys() -> impl Iterator<Item = CanonKey> {
    (1..).map_while(|index| IntKey::try_from(index).ok().map(CanonKey::Int))
}

impl Report {
    /// Round-trips the mod `value` at `path` of `file:line`, recording any failure.
    pub(crate) fn check_mod(
        &mut self,
        value: &CanonValue,
        path: &TypedPath,
        file: &str,
        line: usize,
    ) -> Result<()> {
        self.mods += 1;
        let mut problems = Vec::new();
        match Modifier::try_from(value) {
            Ok(modifier) => {
                if canon::encode(&CanonValue::from(&modifier)) != canon::encode(value) {
                    problems.push((path.to_string(), Problem::BytesDiffer));
                }
                self.tally(&modifier, path, &mut problems);
            }
            Err(Error::InvalidMod {
                path: inner,
                problem,
            }) => {
                problems.push((format!("{path}{inner}"), Problem::Invalid(problem)));
            }
            Err(err) => return Err(err).with_context(|| format!("{file}:{line} {path}")),
        }
        self.failures
            .extend(problems.into_iter().map(|(path, problem)| Failure {
                file: file.to_owned(),
                line,
                path,
                problem,
            }));
        Ok(())
    }

    /// Counts `modifier`, its tags and the mods nested in it; an `UnexpectedShape` tag is a
    /// problem (design note 0001 §6).
    fn tally(
        &mut self,
        modifier: &Modifier,
        at: &TypedPath,
        problems: &mut Vec<(String, Problem)>,
    ) {
        *self.kinds.entry(modifier.kind.pob_name()).or_default() += 1;
        for (key, tag) in index_keys().zip(&modifier.tags) {
            let tag_path = at.join(&key);
            let TagKind::Unknown(raw) = &tag.kind else {
                *self.typed_tags.entry(typed_name(&tag.kind)).or_default() += 1;
                continue;
            };
            let reason = match &raw.reason {
                Fallback::Deferred => "Deferred",
                Fallback::UnrecognisedType => "UnrecognisedType",
                Fallback::UnexpectedShape { field } => {
                    problems.push((
                        tag_path.to_string(),
                        Problem::UnexpectedShape(field.clone()),
                    ));
                    "UnexpectedShape"
                }
            };
            let tag_type = match raw.table.get(&TableKey::Str("type".into())) {
                Some(ModValue::Str(name)) => name.to_string(),
                _ => "(no type)".to_owned(),
            };
            *self
                .raw_tags
                .entry(reason)
                .or_default()
                .entry(tag_type)
                .or_default() += 1;
            self.tally_table(&raw.table, &tag_path, problems);
        }
        if let ModValue::Table(table) = &modifier.value {
            self.tally_table(table, &at.join(&CanonKey::Str("value".into())), problems);
        }
    }

    fn tally_table(
        &mut self,
        table: &LuaTable,
        at: &TypedPath,
        problems: &mut Vec<(String, Problem)>,
    ) {
        if let Some(nested) = table.nested_mod() {
            self.nested += 1;
            self.tally(nested, &at.join(&CanonKey::Str("mod".into())), problems);
        }
        for (key, value) in table.iter() {
            if let ModValue::Table(inner) = value {
                let key = match key {
                    TableKey::Int(index) => CanonKey::Int(*index),
                    TableKey::Str(name) => CanonKey::Str(name.to_string()),
                };
                self.tally_table(inner, &at.join(&key), problems);
            }
        }
    }
}

fn typed_name(kind: &TagKind) -> &'static str {
    match kind {
        TagKind::Condition(_) => "Condition",
        TagKind::ActorCondition(_) => "ActorCondition",
        TagKind::Multiplier(_) => "Multiplier",
        TagKind::MultiplierThreshold(_) => "MultiplierThreshold",
        TagKind::PerStat(_) => "PerStat",
        TagKind::PercentStat(_) => "PercentStat",
        TagKind::StatThreshold(_) => "StatThreshold",
        TagKind::SkillType(_) => "SkillType",
        TagKind::SkillName(_) => "SkillName",
        TagKind::SkillId(_) => "SkillId",
        TagKind::SkillPart(_) => "SkillPart",
        TagKind::SlotName(_) => "SlotName",
        TagKind::GemTag(_) => "GemTag",
        TagKind::MonsterTag(_) => "MonsterTag",
        TagKind::BaseFlag(_) => "BaseFlag",
        TagKind::ModFlagOr(_) => "ModFlagOr",
        TagKind::KeywordFlagAnd(_) => "KeywordFlagAnd",
        TagKind::Limit(_) => "Limit",
        TagKind::DistanceRamp(_) => "DistanceRamp",
        TagKind::SocketedIn(_) => "SocketedIn",
        TagKind::ItemCondition(_) => "ItemCondition",
        TagKind::Global => "Global",
        TagKind::GlobalEffect(_) => "GlobalEffect",
        TagKind::IgnoreCond => "IgnoreCond",
        TagKind::Unknown(_) => "Unknown",
    }
}

/// Checks the `ModFlag` and `KeywordFlag` tables of `enums.json` against the model's constants,
/// both ways, and returns each table's size.
///
/// Spec: design note 0001 §6, §8 Q4 (flags checked against the dump both ways).
fn check_flags(enums: &CanonValue) -> Result<BTreeMap<&'static str, usize>> {
    let CanonValue::Object(tables) = enums else {
        bail!("{ENUMS} is not a table");
    };
    let table = |name: &str| {
        tables
            .get(&CanonKey::Str(name.to_owned()))
            .with_context(|| format!("{ENUMS} has no {name}"))
    };
    let mod_flags = same_flags::<ModFlags>("ModFlag", table("ModFlag")?, &ModFlags::RENAMED)?;
    let keyword_flags = same_flags::<KeywordFlags>("KeywordFlag", table("KeywordFlag")?, &[])?;
    Ok(BTreeMap::from([
        ("ModFlag", mod_flags),
        ("KeywordFlag", keyword_flags),
    ]))
}

/// Fails unless the PoB table `dumped` has exactly the constants of `F`, name for name and value
/// for value. Returns the number of constants in `dumped`.
fn same_flags<F: Flags<Bits = u64>>(
    name: &str,
    dumped: &CanonValue,
    renamed: &[(&str, &str)],
) -> Result<usize> {
    let CanonValue::Object(entries) = dumped else {
        bail!("{ENUMS} {name} is not a table");
    };
    let mut pob = BTreeMap::new();
    for (key, value) in entries {
        let (CanonKey::Str(flag), CanonValue::Number(bits)) = (key, value) else {
            bail!("{ENUMS} {name} holds an entry that is not a named number");
        };
        let bits = flag_bits(*bits)
            .with_context(|| format!("{ENUMS} {name}.{flag} is not an integer in [0, 2^53]"))?;
        let constant = constant_name(flag);
        ensure!(
            !pob.contains_key(&constant),
            "{ENUMS} {name} has two flags named {constant}"
        );
        pob.insert(constant, bits);
    }
    let mut ours: BTreeMap<String, u64> = F::FLAGS
        .iter()
        .map(|flag| (flag.name().to_owned(), flag.value().bits()))
        .collect();
    for &(old, new) in renamed {
        ours.remove(if pob.contains_key(new) { old } else { new });
    }
    let differ: BTreeSet<&str> = pob
        .keys()
        .chain(ours.keys())
        .filter(|flag| pob.get(*flag) != ours.get(*flag))
        .map(String::as_str)
        .collect();
    ensure!(
        differ.is_empty(),
        "{name} differs from PoB's table at {}",
        differ.into_iter().collect::<Vec<_>>().join(", ")
    );
    Ok(pob.len())
}

/// The model's name for a PoB flag: `MeleeHit` is `MELEE_HIT` and `Weapon1H` is `WEAPON_1H`.
fn constant_name(pob: &str) -> String {
    let mut name = String::with_capacity(pob.len() + 4);
    let mut previous: Option<char> = None;
    for c in pob.chars() {
        let boundary = previous.is_some_and(|p| {
            (c.is_ascii_uppercase() && p.is_ascii_lowercase())
                || (c.is_ascii_digit() && p.is_ascii_alphabetic())
        });
        if boundary {
            name.push('_');
        }
        name.push(c.to_ascii_uppercase());
        previous = Some(c);
    }
    name
}

/// The bits of a PoB flag number: an integer in `[0, 2^53]`, where `f64` is exact.
fn flag_bits(number: f64) -> Option<u64> {
    let exact = (0.0..=9_007_199_254_740_992.0).contains(&number)
        && number.is_sign_positive()
        && number.fract() == 0.0;
    if !exact {
        return None;
    }
    #[expect(
        clippy::cast_possible_truncation,
        reason = "number is an integer in [0, 2^53], checked above, so the cast is exact"
    )]
    let bits = number as u64;
    Some(bits)
}

impl fmt::Display for Report {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (mods, nested) = (self.mods, self.nested);
        let failures = self.failures.len();
        writeln!(
            f,
            "model-roundtrip: {mods} mods at the mod paths, {nested} nested in them, {failures} failures"
        )?;
        writeln!(f, "  mod types: {}", counts(&self.kinds))?;
        writeln!(f, "  typed tags: {}", counts(&self.typed_tags))?;
        for reason in RAW_REASONS {
            let by_type = self.raw_tags.get(reason).cloned().unwrap_or_default();
            writeln!(f, "  {reason} tags: {}", counts(&by_type))?;
        }
        writeln!(
            f,
            "  flag tables equal to PoB's both ways: {}",
            counts(&self.flags)
        )?;
        for Failure {
            file,
            line,
            path,
            problem,
        } in &self.failures
        {
            writeln!(f, "FAIL {file}:{line} {path}: {problem}")?;
        }
        Ok(())
    }
}

/// `total (name count, …)`.
pub(crate) fn counts<K: fmt::Display>(by_name: &BTreeMap<K, usize>) -> String {
    let total: usize = by_name.values().sum();
    let parts: Vec<String> = by_name
        .iter()
        .map(|(name, n)| format!("{name} {n}"))
        .collect();
    format!("{total} ({})", parts.join(", "))
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE: &str = "tests/fixtures/model-roundtrip";
    const NODES: &str = "nodes/part-000.jsonl";

    fn root() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .to_path_buf()
    }

    /// A copy of the fixture dump in which `from` is replaced by `to` in `file`.
    fn edited(file: &str, from: &str, to: &str) -> tempfile::TempDir {
        let source = Path::new(env!("CARGO_MANIFEST_DIR")).join(FIXTURE);
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("nodes")).unwrap();
        for name in [MANIFEST, ENUMS, NODES] {
            fs::copy(source.join(name), dir.path().join(name)).unwrap();
        }
        let path = dir.path().join(file);
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains(from), "{from} not in {file}");
        fs::write(&path, text.replacen(from, to, 1)).unwrap();
        dir
    }

    fn check_edited(file: &str, from: &str, to: &str) -> Result<Report> {
        check(&root(), edited(file, from, to).path())
    }

    #[test]
    fn check_fixture_dump_counts_every_mod_and_tag() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join(FIXTURE);
        let report = check(&root(), &dir).unwrap();
        assert_eq!((report.mods, report.nested), (8, 2));
        let want = BTreeMap::from([("BASE", 3), ("INC", 3), ("LIST", 2), ("MORE", 2)]);
        assert_eq!(report.kinds, want);
        let want = BTreeMap::from([("Condition", 2), ("Global", 1), ("PercentStat", 2)]);
        assert_eq!(report.typed_tags, want);
        assert_eq!(report.raw_tags, BTreeMap::new());
        let want = BTreeMap::from([("KeywordFlag", 30), ("ModFlag", 34)]);
        assert_eq!(report.flags, want);
        assert_eq!(report.failures, []);
    }

    #[test]
    fn check_mods_that_do_not_round_trip_are_listed_where_they_are() {
        let failure = |line, path: &str, problem| Failure {
            file: NODES.to_owned(),
            line,
            path: path.to_owned(),
            problem,
        };
        let cases = [
            (
                r#""type":"BASE","value":1}"#,
                r#""type":"Base","value":1}"#,
                vec![failure(
                    2,
                    "/options/Abyssal Lich/modList/#1/type",
                    Problem::Invalid(ModProblem::UnknownModKind),
                )],
            ),
            (
                r#"{"flags":0,"keywordFlags":0,"name":"Life","type":"MORE""#,
                r#"{"keywordFlags":0,"name":"Life","type":"MORE""#,
                vec![failure(
                    1,
                    "/modList/#2/value/mod/flags",
                    Problem::Invalid(ModProblem::MissingField),
                )],
            ),
            (
                r#"{"type":"Condition","var":"FullLife"}"#,
                r#"{"neg":false,"type":"Condition","var":"FullLife"}"#,
                vec![failure(
                    1,
                    "/modList/#1/#1",
                    Problem::UnexpectedShape("neg".into()),
                )],
            ),
            (
                r#"{"mod":{"flags":0"#,
                r##"{"mod":{"#1":{"neg":false,"type":"Condition","var":"X"},"flags":0"##,
                vec![failure(
                    1,
                    "/modList/#2/value/mod/#1",
                    Problem::UnexpectedShape("neg".into()),
                )],
            ),
        ];
        for (from, to, want) in cases {
            let report = check_edited(NODES, from, to).unwrap();
            assert_eq!(report.failures, want, "{to}");
            assert_eq!(report.mods, 8, "{to}");
        }
    }

    #[test]
    fn check_condition_with_an_actor_in_an_enemy_modifier_round_trips() {
        let report = check_edited(
            NODES,
            r#"{"mod":{"flags":0"#,
            r##"{"mod":{"#1":{"actor":"enemy","type":"Condition","var":"HaveTotem"},"flags":0"##,
        )
        .unwrap();
        assert_eq!(report.failures, []);
        let want = BTreeMap::from([("Condition", 3), ("Global", 1), ("PercentStat", 2)]);
        assert_eq!(report.typed_tags, want);
    }

    #[test]
    fn check_dump_that_breaks_its_manifest_is_an_error() {
        let globs = r#""/options/*/mods/*/list/*"]"#;
        let cases = [
            (
                MANIFEST,
                r#""records":2"#,
                r#""records":0"#,
                "invalid against",
            ),
            (
                MANIFEST,
                r#""records":2"#,
                r#""records":3"#,
                "has 2 records",
            ),
            (
                MANIFEST,
                r#""path":"enums.json""#,
                r#""path":"x.json""#,
                "x.json",
            ),
            (
                MANIFEST,
                globs,
                r#""/options/*/mods/*/list/*","/x/*"]"#,
                "/x/*",
            ),
            (NODES, r#"{"id":2,"#, r#"{"id":2, "#, "canonical form"),
        ];
        for (file, from, to, message) in cases {
            let err = check_edited(file, from, to).unwrap_err();
            assert!(format!("{err:#}").contains(message), "{to}: {err:#}");
        }
    }

    #[test]
    fn check_flag_tables_holding_the_new_name_of_a_renamed_flag_pass() {
        let renamed = edited(ENUMS, r#""Warstaff":536870912,"#, "");
        let path = renamed.path().join(ENUMS);
        let text = fs::read_to_string(&path).unwrap();
        let text = text.replacen(
            r#""Projectile":1024,"#,
            r#""Projectile":1024,"Quarterstaff":536870912,"#,
            1,
        );
        fs::write(&path, text).unwrap();
        let report = check(&root(), renamed.path()).unwrap();
        let want = BTreeMap::from([("KeywordFlag", 30), ("ModFlag", 34)]);
        assert_eq!((report.flags, report.failures), (want, Vec::new()));
    }

    #[test]
    fn check_flag_tables_unlike_the_model_are_an_error() {
        let cases = [
            (
                ENUMS,
                r#""MeleeHit":4096"#,
                r#""MeleeHit":4097"#,
                "MELEE_HIT",
            ),
            (ENUMS, r#""MatchAll":1073741824,"#, "", "MATCH_ALL"),
            (ENUMS, r#""Trap":2147483648,"#, r#""Trap":4096,"#, "TRAP"),
            (
                ENUMS,
                r#""Trap":2147483648,"#,
                "",
                "ModFlag differs from PoB's table at TRAP",
            ),
            (
                ENUMS,
                r#""Trap":4096,"#,
                "",
                "KeywordFlag differs from PoB's table at TRAP",
            ),
            (
                ENUMS,
                r#""Projectile":1024,"#,
                r#""Projectile":1024,"Quarterstaff":536870912,"#,
                "ModFlag differs from PoB's table at WARSTAFF",
            ),
            (
                ENUMS,
                r#""Warstaff":536870912,"#,
                "",
                "ModFlag differs from PoB's table at WARSTAFF",
            ),
            (ENUMS, r#""Aura":1"#, r#""Aura":-1"#, "Aura"),
            (
                ENUMS,
                r#""Aura":1,"Bleed""#,
                r#""Aura":1,"BOW":1024,"Bleed""#,
                "two flags named BOW",
            ),
            (
                MANIFEST,
                r#"{"path":"enums.json","records":1},"#,
                "",
                "no enums.json",
            ),
        ];
        for (file, from, to, message) in cases {
            let err = check_edited(file, from, to).unwrap_err();
            assert!(format!("{err:#}").contains(message), "{from}: {err:#}");
        }
    }

    #[test]
    fn constant_name_splits_words_and_digits() {
        let cases = [
            ("Aura", "AURA"),
            ("MeleeHit", "MELEE_HIT"),
            ("Weapon1H", "WEAPON_1H"),
            ("SourceMask", "SOURCE_MASK"),
        ];
        for (pob, want) in cases {
            assert_eq!(constant_name(pob), want);
        }
    }

    #[test]
    fn run_with_unknown_arguments_is_a_usage_error() {
        let err = run(&root(), &["--dump", "x"]).unwrap_err();
        assert!(err.to_string().starts_with("usage:"), "{err}");
    }
}
