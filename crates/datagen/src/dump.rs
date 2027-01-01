//! The raw dump that `harness/lua/dump_data.lua` writes (`docs/design/crosscheck.md` §15).

use std::collections::BTreeMap;

use serde::Deserialize;
use serde::de::DeserializeOwned;
use tc_core::canon::{self, CanonValue};
use tc_data::{Counts, FileName};

use crate::error::Error;

/// The dump manifest, relative to the dump directory.
pub(crate) const MANIFEST: &str = "manifest.json";

const SCHEMA: &str = "dump-data-manifest.v0";

/// `manifest.json` of a dump.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct DumpManifest {
    pub(crate) counts: Counts,
    pub(crate) files: Vec<DumpFile>,
    /// Typed paths, with `*` for any one key, of the mods in each group of files; a file's
    /// group is the first segment of its path.
    pub(crate) mod_paths: BTreeMap<String, Vec<String>>,
    schema: String,
    pub(crate) tree_version: String,
}

/// One file of a dump.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct DumpFile {
    pub(crate) path: String,
    pub(crate) records: usize,
}

impl DumpManifest {
    pub(crate) fn parse(bytes: &[u8]) -> Result<Self, Error> {
        let manifest: Self = parse_manifest(MANIFEST, bytes)?;
        if manifest.schema != SCHEMA {
            return Err(Error::Schema {
                path: MANIFEST.to_owned(),
            });
        }
        Ok(manifest)
    }
}

/// The dump manifest `path` of type `T`, from its bytes.
pub(crate) fn parse_manifest<T: DeserializeOwned>(path: &str, bytes: &[u8]) -> Result<T, Error> {
    serde_json::from_slice(bytes).map_err(|err| Error::ManifestSyntax {
        path: path.to_owned(),
        line: err.line(),
        column: err.column(),
    })
}

impl DumpFile {
    /// The data file this dump file goes into.
    pub(crate) fn data_file(&self) -> Option<FileName> {
        let path = self.path.as_str();
        let part = path
            .strip_prefix("nodes/part-")
            .and_then(|rest| rest.strip_suffix(".jsonl"));
        if part
            .is_some_and(|digits| !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()))
        {
            return Some(FileName::Nodes);
        }
        FileName::ALL.into_iter().find(|name| {
            !matches!(
                name,
                FileName::Nodes | FileName::OracleParse | FileName::Functions
            ) && path == format!("{}.{}", name.stem(), name.extension())
        })
    }

    /// The group of mod paths that applies to this file: its directory, or a top-level file's
    /// stem.
    pub(crate) fn group(&self) -> Option<&str> {
        self.path
            .split_once('/')
            .map(|(group, _)| group)
            .or_else(|| self.path.strip_suffix(".json"))
            .or_else(|| self.path.strip_suffix(".jsonl"))
    }

    /// The file's lines, each with its decoded record, after checking that each is canonical,
    /// so that its bytes can be kept as they are, and that they number what the manifest lists.
    pub(crate) fn records<'a>(
        &self,
        bytes: &'a [u8],
    ) -> Result<Vec<(&'a [u8], CanonValue)>, Error> {
        let lines = lines(bytes);
        if lines.len() != self.records {
            return Err(Error::Records {
                path: self.path.clone(),
                found: lines.len(),
                listed: self.records,
            });
        }
        (1..)
            .zip(lines)
            .map(|(line, text)| Ok((text, canonical(&self.path, line, text)?)))
            .collect()
    }
}

/// The lines of `bytes`, without their newlines; a final newline ends the last line.
pub(crate) fn lines(bytes: &[u8]) -> Vec<&[u8]> {
    let body = bytes.strip_suffix(b"\n").unwrap_or(bytes);
    if body.is_empty() {
        Vec::new()
    } else {
        body.split(|byte| *byte == b'\n').collect()
    }
}

/// The canon value of `text`, line `line` of `path`, which must be in canonical form so that its
/// bytes can be kept as they are.
pub(crate) fn canonical(path: &str, line: usize, text: &[u8]) -> Result<CanonValue, Error> {
    let value = canon::decode(text).map_err(|source| Error::NotCanon {
        path: path.to_owned(),
        line,
        source: source.into(),
    })?;
    if canon::encode(&value).as_bytes() != text {
        return Err(Error::NotCanonical {
            path: path.to_owned(),
            line,
        });
    }
    Ok(value)
}
