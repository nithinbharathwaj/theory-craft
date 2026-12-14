//! The parser dump that `harness/lua/dump_parser.lua` writes (design note 0007 §3.1): every
//! pattern table of PoB's mod parser, the functions in them, and the module locals and `data`
//! fields those functions read.

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::io;

use serde::Deserialize;
use serde_json::value::RawValue;
use tc_core::canon::{CanonKey, CanonValue, IntKey, TypedPath};
use tc_data::{FileName, PatternList};

use crate::dump::{DumpFile, MANIFEST, parse_manifest};
use crate::error::{Error, ParserProblem};
use crate::functions::Functions;

/// The parser dump's directory, which prefixes its paths in errors.
const DIR: &str = "dump_parser";

const SCHEMA: &str = "dump-parser-manifest.v0";

const PATTERNS: &str = "patterns.jsonl";
const LOCALS: &str = "locals.json";
const GLOBALS: &str = "globals.json";
const FUNCTIONS: &str = "functions.jsonl";

/// Where every function of a pattern table is defined.
const PARSER_SITE: &str = "Modules/ModParser.lua:";

/// `manifest.json` of the parser dump.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ParserManifest {
    counts: BTreeMap<PatternList, usize>,
    files: Vec<DumpFile>,
    schema: String,
}

/// The identity of a line of `patterns.jsonl`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PatternLine<'a> {
    list: PatternList,
    #[serde(borrow)]
    pattern: Cow<'a, str>,
    #[serde(borrow, rename = "value")]
    _value: &'a RawValue,
}

/// `globals.json`: the `data` fields the functions read, and how each is covered.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Globals<'a> {
    #[serde(borrow)]
    data: BTreeMap<Cow<'a, str>, &'a RawValue>,
    reads: BTreeMap<Cow<'a, str>, DataRead>,
}

/// The `data` fields functions read that the data dump holds, as `gems.jsonl` and
/// `skills.jsonl`.
const DATA_DUMP_READS: [&str; 2] = ["gems", "skills"];

/// The fields functions read of their own variable named `data`, not PoB's: a radius jewel
/// function's `data` argument, which holds the mod's flags, tags, source and running total.
const LOCAL_DATA_READS: [&str; 7] = [
    "flags",
    "keywordFlags",
    "modList",
    "modSource",
    "tag",
    "tagList",
    "total",
];

/// Where a `data` field a function reads is.
#[derive(Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
enum DataRead {
    /// In `globals.json`.
    Dumped,
    /// In the data dump.
    DataDump,
    /// Nowhere: PoB's `data` has no such field.
    Absent,
}

/// The identity of a line of `functions.jsonl`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FunctionLine<'a> {
    #[serde(borrow)]
    key: Cow<'a, str>,
    #[serde(borrow)]
    site: Cow<'a, str>,
    #[serde(rename = "last_line")]
    _last_line: u32,
    #[serde(borrow, rename = "source_digest")]
    _source_digest: &'a str,
    #[serde(borrow, rename = "upvalues")]
    _upvalues: &'a RawValue,
}

/// The checked parser dump: the data files it becomes, each with its line count, the entries of
/// each pattern table, and its number of functions.
pub(crate) struct ParserData {
    pub(crate) files: BTreeMap<FileName, (Vec<u8>, usize)>,
    pub(crate) counts: BTreeMap<PatternList, usize>,
    /// The parser's function records.
    pub(crate) functions: usize,
}

/// A function marker of the dump: its site, and the file and line it is on.
struct Marker {
    site: String,
    path: String,
    line: usize,
}

/// Reads the parser dump through `read`, which gives the bytes of a file by its path relative to
/// the dump directory, checks it, and adds its function records to `functions`.
pub(crate) fn read(
    mut read: impl FnMut(&str) -> io::Result<Vec<u8>>,
    functions: &mut Functions,
) -> Result<ParserData, Error> {
    let manifest_bytes = read(MANIFEST).map_err(|source| Error::Read {
        path: at(MANIFEST),
        source,
    })?;
    let manifest: ParserManifest = parse_manifest(&at(MANIFEST), &manifest_bytes)?;
    if manifest.schema != SCHEMA {
        return Err(Error::Schema { path: at(MANIFEST) });
    }
    let listed: Vec<&str> = manifest.files.iter().map(|f| f.path.as_str()).collect();
    if listed != [PATTERNS, LOCALS, GLOBALS, FUNCTIONS] {
        return Err(Error::ParserFiles);
    }
    let contents = manifest
        .files
        .iter()
        .map(|file| {
            read(&file.path).map_err(|source| Error::Read {
                path: at(&file.path),
                source,
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    let mut files = manifest.files.iter().zip(&contents).map(|(file, bytes)| {
        let named = DumpFile {
            path: at(&file.path),
            records: file.records,
        };
        named.records(bytes)
    });
    let mut next = || files.next().ok_or(Error::ParserFiles)?;
    let (patterns, locals, globals, function_lines) = (next()?, next()?, next()?, next()?);
    let mut markers = BTreeMap::new();
    let counts = check_patterns(&patterns, &mut markers)?;
    check_markers(&at(LOCALS), &locals, "", "local:", &mut markers)?;
    check_globals(&globals, &mut markers)?;
    add_functions(&function_lines, markers, functions)?;
    for list in PatternList::ALL {
        let found = counts.get(&list).copied().unwrap_or(0);
        let listed = manifest.counts.get(&list).copied().unwrap_or(0);
        if found != listed {
            return Err(Error::ParserCount {
                list,
                found,
                listed,
            });
        }
    }
    let files = BTreeMap::from([
        (FileName::ParserPatterns, joined(&patterns)),
        (FileName::ParserLocals, joined(&locals)),
        (FileName::ParserGlobals, joined(&globals)),
    ]);
    Ok(ParserData {
        files,
        counts: manifest.counts,
        functions: function_lines.len(),
    })
}

/// `path` in the parser dump, as errors name it.
fn at(path: &str) -> String {
    format!("{DIR}/{path}")
}

/// The lines, each ended by a newline, and their number.
fn joined(lines: &[(&[u8], CanonValue)]) -> (Vec<u8>, usize) {
    let bytes = lines
        .iter()
        .flat_map(|(line, _)| line.iter().chain(b"\n"))
        .copied()
        .collect();
    (bytes, lines.len())
}

/// A problem at line `line` of the parser dump file `name`.
fn problem(name: &str, line: usize, problem: ParserProblem) -> Error {
    Error::Parser {
        path: at(name),
        line,
        problem,
    }
}

/// Checks that the entries ascend by table and then by pattern without repeats, and that each
/// function marker in them is keyed by its place and defined in ModParser.lua; returns the
/// entries of each table.
fn check_patterns(
    lines: &[(&[u8], CanonValue)],
    markers: &mut BTreeMap<String, Marker>,
) -> Result<BTreeMap<PatternList, usize>, Error> {
    let mut counts = BTreeMap::new();
    let mut last: Option<(PatternList, Cow<'_, str>)> = None;
    for (line, (text, value)) in (1..).zip(lines) {
        let fail = |kind| problem(PATTERNS, line, kind);
        let entry: PatternLine<'_> =
            serde_json::from_slice(text).map_err(|_| fail(ParserProblem::Shape))?;
        let place = (entry.list, entry.pattern);
        if last.as_ref().is_some_and(|last| *last >= place) {
            return Err(fail(ParserProblem::Order));
        }
        *counts.entry(place.0).or_insert(0) += 1;
        let pattern = TypedPath::default().join(&CanonKey::Str(place.1.to_string()));
        let prefix = format!("parser:{}{pattern}", place.0.pob_name());
        let at_patterns = at(PATTERNS);
        let found = check_markers_in(&at_patterns, line, value, "/value", &prefix, markers)?;
        if found.iter().any(|site| !site.starts_with(PARSER_SITE)) {
            return Err(fail(ParserProblem::FunctionSite));
        }
        last = Some(place);
    }
    Ok(counts)
}

/// Checks that the `data` fields read as dumped are exactly those `globals.json` holds, that every
/// other field read is one the data dump holds or of a local `data`, and the function markers in
/// them.
fn check_globals(
    lines: &[(&[u8], CanonValue)],
    markers: &mut BTreeMap<String, Marker>,
) -> Result<(), Error> {
    for (line, (text, _)) in (1..).zip(lines) {
        let globals: Globals<'_> = serde_json::from_slice(text)
            .map_err(|_| problem(GLOBALS, line, ParserProblem::Shape))?;
        let dumped = globals
            .reads
            .iter()
            .filter(|(_, read)| **read == DataRead::Dumped)
            .map(|(field, _)| field);
        let reviewed = globals.reads.iter().all(|(field, read)| match read {
            DataRead::Dumped => true,
            DataRead::DataDump => DATA_DUMP_READS.contains(&field.as_ref()),
            DataRead::Absent => LOCAL_DATA_READS.contains(&field.as_ref()),
        });
        if !reviewed || !dumped.eq(globals.data.keys()) {
            return Err(problem(GLOBALS, line, ParserProblem::Reads));
        }
    }
    check_markers(&at(GLOBALS), lines, "/data", "data:", markers)
}

/// Checks that each function marker in the records of the file `path` is under `root` and keyed
/// `prefix` and its typed path below `root`. A prefix that ends in `:`, such as `local:`, is
/// followed by the path without its leading `/`, as the dump keys a record's own functions.
fn check_markers(
    path: &str,
    lines: &[(&[u8], CanonValue)],
    root: &str,
    prefix: &str,
    markers: &mut BTreeMap<String, Marker>,
) -> Result<(), Error> {
    for (line, (_, value)) in (1..).zip(lines) {
        check_markers_in(path, line, value, root, prefix, markers)?;
    }
    Ok(())
}

/// [`check_markers`] for the record `value` at line `line`; returns the markers' sites.
fn check_markers_in(
    path: &str,
    line: usize,
    value: &CanonValue,
    root: &str,
    prefix: &str,
    markers: &mut BTreeMap<String, Marker>,
) -> Result<Vec<String>, Error> {
    let fail = |kind| Error::Parser {
        path: path.to_owned(),
        line,
        problem: kind,
    };
    let mut found = Vec::new();
    collect(value, TypedPath::default(), &mut found);
    let mut sites = Vec::new();
    for (place, site, key) in found {
        let below = place
            .as_str()
            .strip_prefix(root)
            .filter(|rest| rest.is_empty() || rest.starts_with('/'))
            .ok_or_else(|| fail(ParserProblem::FunctionKey))?;
        let below = if prefix.ends_with(':') {
            below.strip_prefix('/').unwrap_or(below)
        } else {
            below
        };
        if key != format!("{prefix}{below}") {
            return Err(fail(ParserProblem::FunctionKey));
        }
        let marker = Marker {
            site: site.to_owned(),
            path: path.to_owned(),
            line,
        };
        if markers.insert(key.to_owned(), marker).is_some() {
            return Err(Error::DuplicateFunction {
                path: path.to_owned(),
                line,
            });
        }
        sites.push(site.to_owned());
    }
    Ok(sites)
}

/// Adds the marker of each function upvalue of the function record `record`, at line `line`:
/// keyed `local:<name>` for a helper the closures share, which many records may name, or
/// `<record key>/upvalue:<name>` for a closure of this record's own.
fn check_upvalue_markers(
    line: usize,
    record: &CanonValue,
    markers: &mut BTreeMap<String, Marker>,
) -> Result<(), Error> {
    let fail = |kind| problem(FUNCTIONS, line, kind);
    let field = |value: &'_ CanonValue, name: &str| match value {
        CanonValue::Object(fields) => fields.get(&CanonKey::Str(name.to_owned())).cloned(),
        _ => None,
    };
    let Some(CanonValue::Str(owner)) = field(record, "key") else {
        return Err(fail(ParserProblem::Shape));
    };
    let upvalues = match field(record, "upvalues") {
        Some(CanonValue::Array(upvalues)) => upvalues,
        Some(CanonValue::Empty) => Vec::new(),
        _ => return Err(fail(ParserProblem::Shape)),
    };
    for upvalue in &upvalues {
        let (Some(CanonValue::Str(name)), Some(CanonValue::Function { site, key })) =
            (field(upvalue, "name"), field(upvalue, "value"))
        else {
            continue;
        };
        let segment = |text: String| TypedPath::default().join(&CanonKey::Str(text));
        let helper = format!("local:{}", &segment(name.clone()).as_str()[1..]);
        let own = format!("{owner}{}", segment(format!("upvalue:{name}")));
        let marker = Marker {
            site: site.clone(),
            path: at(FUNCTIONS),
            line,
        };
        if key == helper {
            if markers.get(&key).is_some_and(|known| known.site != site) {
                return Err(fail(ParserProblem::NoMarker));
            }
            markers.entry(key).or_insert(marker);
        } else if key == own {
            if markers.insert(key, marker).is_some() {
                return Err(Error::DuplicateFunction {
                    path: at(FUNCTIONS),
                    line,
                });
            }
        } else {
            return Err(fail(ParserProblem::FunctionKey));
        }
    }
    Ok(())
}

/// Appends the typed path, site and key of every function marker in `value`, at `place`.
fn collect<'a>(
    value: &'a CanonValue,
    place: TypedPath,
    found: &mut Vec<(TypedPath, &'a str, &'a str)>,
) {
    match value {
        CanonValue::Function { site, key } => found.push((place, site, key)),
        CanonValue::Array(items) => {
            for (index, item) in (1_i64..).zip(items) {
                if let Ok(key) = IntKey::try_from(index) {
                    collect(item, place.join(&CanonKey::Int(key)), found);
                }
            }
        }
        CanonValue::Object(entries) => {
            for (key, item) in entries {
                collect(item, place.join(key), found);
            }
        }
        CanonValue::Number(_) | CanonValue::Bool(_) | CanonValue::Str(_) | CanonValue::Empty => {}
    }
}

/// Checks that the function records ascend by key and match the markers one to one, the markers
/// of their function upvalues included, and adds them to `functions`.
fn add_functions(
    lines: &[(&[u8], CanonValue)],
    mut markers: BTreeMap<String, Marker>,
    functions: &mut Functions,
) -> Result<(), Error> {
    for (line, (_, record)) in (1..).zip(lines) {
        check_upvalue_markers(line, record, &mut markers)?;
    }
    let mut last: Option<String> = None;
    for (line, (text, record)) in (1..).zip(lines) {
        let fail = |kind| problem(FUNCTIONS, line, kind);
        let function: FunctionLine<'_> =
            serde_json::from_slice(text).map_err(|_| fail(ParserProblem::Shape))?;
        let key = function.key.into_owned();
        if last.as_ref().is_some_and(|last| *last >= key) {
            return Err(fail(ParserProblem::Order));
        }
        match markers.remove(&key) {
            Some(marker) if marker.site == function.site => {}
            _ => return Err(fail(ParserProblem::NoMarker)),
        }
        functions.add(&at(FUNCTIONS), line, key.clone(), record.clone())?;
        last = Some(key);
    }
    match markers.into_values().next() {
        Some(marker) => Err(Error::Parser {
            path: marker.path,
            line: marker.line,
            problem: ParserProblem::NoFunctionRecord,
        }),
        None => Ok(()),
    }
}
