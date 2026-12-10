//! Finding the mods of a dump record and converting each through the model and back
//! (design note 0001 §6).

use std::collections::{BTreeMap, BTreeSet};

use tc_core::canon::{self, CanonKey, CanonValue, IntKey, TypedPath};
use tc_core::model::{Fallback, LuaTable, ModValue, Modifier, TableKey, TagKind};
use tc_data::NODE_MOD_PATHS;

use crate::error::Error;

/// The values at `glob` in `value`, with their paths, in key order. `glob` is a typed path in
/// which a `*` segment matches any one key.
///
/// ```
/// use tc_core::canon;
///
/// let record = canon::decode(br#"{"a":[{"b":1},{"b":2}],"c":3}"#)?;
/// let found: Vec<String> = tc_datagen::values_at(&record, "/a/*/b")
///     .iter()
///     .map(|(path, value)| format!("{path}={}", canon::encode(value)))
///     .collect();
/// assert_eq!(found, ["/a/#1/b=1", "/a/#2/b=2"]);
/// # Ok::<(), tc_core::Error>(())
/// ```
///
/// Spec: crosscheck.md §15 (mod paths), §3.4 (typed paths).
#[must_use]
pub fn values_at<'a>(value: &'a CanonValue, glob: &str) -> Vec<(TypedPath, &'a CanonValue)> {
    let mut found = vec![(TypedPath::default(), value)];
    for segment in glob.split('/').skip(1) {
        found = found
            .iter()
            .flat_map(|(path, value)| {
                children(value).into_iter().filter_map(move |(key, child)| {
                    let child_path = path.join(&key);
                    let encoded = child_path.as_str().get(path.as_str().len() + 1..)?;
                    (segment == "*" || segment == encoded).then_some((child_path, child))
                })
            })
            .collect();
    }
    found
}

/// The keys and values of a table; a sequence's keys are `#1`, `#2`, …. A table cannot hold
/// 2^53 items, so every index it needs has a key.
fn children(value: &CanonValue) -> Vec<(CanonKey, &CanonValue)> {
    match value {
        CanonValue::Array(items) => index_keys().zip(items).collect(),
        CanonValue::Object(entries) => entries.iter().map(|(k, v)| (k.clone(), v)).collect(),
        _ => Vec::new(),
    }
}

/// Round-trips every mod at the dump manifest's mod paths, and remembers which paths matched.
pub(crate) struct ModCheck<'m> {
    paths: &'m BTreeMap<String, Vec<String>>,
    matched: BTreeSet<(&'m str, &'m str)>,
    /// Mods round-tripped so far.
    pub(crate) mods: usize,
}

impl<'m> ModCheck<'m> {
    pub(crate) fn new(paths: &'m BTreeMap<String, Vec<String>>) -> Self {
        Self {
            paths,
            matched: BTreeSet::new(),
            mods: 0,
        }
    }

    /// Converts each mod at the paths of `group` in each record of the dump file `file` to the
    /// model and back, and fails unless it re-encodes to the same bytes with no tag, at any
    /// depth, falling back on an unexpected shape (design note 0001 §6).
    pub(crate) fn check(
        &mut self,
        group: Option<&str>,
        file: &str,
        records: &[(&[u8], CanonValue)],
    ) -> Result<(), Error> {
        let Some((group, globs)) = group.and_then(|group| self.paths.get_key_value(group)) else {
            return Ok(());
        };
        for (line, (_, record)) in (1..).zip(records) {
            for glob in globs {
                for (at, value) in values_at(record, glob) {
                    self.matched.insert((group, glob));
                    self.mods += 1;
                    let modifier =
                        Modifier::try_from(value).map_err(|source| Error::InvalidMod {
                            path: file.to_owned(),
                            line,
                            at: at.clone(),
                            source,
                        })?;
                    if canon::encode(&CanonValue::from(&modifier)) != canon::encode(value) {
                        return Err(Error::ModBytesDiffer {
                            path: file.to_owned(),
                            line,
                            at,
                        });
                    }
                    if let Some((at, field)) = unexpected_shape(&modifier, &at) {
                        return Err(Error::UnexpectedShape {
                            path: file.to_owned(),
                            line,
                            at,
                            field,
                        });
                    }
                }
            }
        }
        Ok(())
    }

    /// Fails if no mod was checked, if a mod path matched no mod in any file, or if a path
    /// `tc-data` reads node mods from is not a mod path of the nodes.
    pub(crate) fn finish(self) -> Result<usize, Error> {
        if self.mods == 0 {
            return Err(Error::NoMods);
        }
        let nodes = self.paths.get(NODES_GROUP).map_or(&[][..], Vec::as_slice);
        if let Some(glob) = NODE_MOD_PATHS
            .iter()
            .find(|glob| !nodes.iter().any(|path| path == *glob))
        {
            return Err(Error::LoadedModPathMissing {
                glob: (*glob).to_owned(),
            });
        }
        for (group, globs) in self.paths {
            if let Some(glob) = globs
                .iter()
                .find(|glob| !self.matched.contains(&(group.as_str(), glob.as_str())))
            {
                return Err(Error::UnusedModPath {
                    group: group.clone(),
                    glob: glob.clone(),
                });
            }
        }
        Ok(self.mods)
    }
}

/// The group of mod paths that applies to the node files.
const NODES_GROUP: &str = "nodes";

/// The first tag of `modifier`, at any depth, that falls back on an unexpected shape: its typed
/// path below `at`, and the field that does not fit.
fn unexpected_shape(modifier: &Modifier, at: &TypedPath) -> Option<(TypedPath, Box<str>)> {
    for (key, tag) in index_keys().zip(&modifier.tags) {
        let TagKind::Unknown(raw) = &tag.kind else {
            continue;
        };
        let tag_at = at.join(&key);
        if let Fallback::UnexpectedShape { field } = &raw.reason {
            return Some((tag_at, field.clone()));
        }
        if let Some(found) = unexpected_in_table(&raw.table, &tag_at) {
            return Some(found);
        }
    }
    match &modifier.value {
        ModValue::Table(table) => {
            unexpected_in_table(table, &at.join(&CanonKey::Str("value".into())))
        }
        _ => None,
    }
}

fn unexpected_in_table(table: &LuaTable, at: &TypedPath) -> Option<(TypedPath, Box<str>)> {
    if let Some(found) = table
        .nested_mod()
        .and_then(|nested| unexpected_shape(nested, &at.join(&CanonKey::Str("mod".into()))))
    {
        return Some(found);
    }
    table.iter().find_map(|(key, value)| {
        let ModValue::Table(inner) = value else {
            return None;
        };
        let key = match key {
            TableKey::Int(index) => CanonKey::Int(*index),
            TableKey::Str(name) => CanonKey::Str(name.to_string()),
        };
        unexpected_in_table(inner, &at.join(&key))
    })
}

/// The keys `#1`, `#2`, … of a sequence.
fn index_keys() -> impl Iterator<Item = CanonKey> {
    (1..).map_while(|index| IntKey::try_from(index).ok().map(CanonKey::Int))
}
