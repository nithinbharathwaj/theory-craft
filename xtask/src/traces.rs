//! The installed traces of the active L4 fixtures (`tests/crosscheck/golden/L4/<id>/trace.json`,
//! docs/design/crosscheck.md §7.2), read for the generated files of §7.3.

use std::fs;
use std::path::Path;

use anyhow::{Context, Result};
use serde::Deserialize;
use serde_json::Value;

use crate::crosscheck::Inventory;
use crate::schema::Schema;

/// One fixture's installed trace: what the generators read of it.
#[derive(Debug, Deserialize)]
pub(crate) struct Trace {
    /// The calls through PoB's calcs table, in entry order.
    pub(crate) calls: Vec<Call>,
    /// The writes to the traced outputs, in the trace's order.
    pub(crate) writes: Vec<Write>,
}

/// A recorded call.
#[derive(Debug, Deserialize)]
pub(crate) struct Call {
    /// `calcs.<name>`.
    #[serde(rename = "fn")]
    pub(crate) function: String,
    /// The call's actor, if it has one.
    pub(crate) actor: Option<String>,
    /// The pass of the nearest enclosing driver.
    pub(crate) pass: String,
    /// How many wrapped calls enclose it.
    pub(crate) depth: u32,
}

/// A recorded write.
#[derive(Debug, Deserialize)]
pub(crate) struct Write {
    /// The actor whose output was written.
    pub(crate) actor: String,
    /// The typed path of the written key.
    pub(crate) path: String,
    /// The writing line, `<file>:<line>`.
    pub(crate) writer: String,
}

/// The trace schemas (crosscheck §7.2, design note 0011): a trace validates against the version
/// its `schema` member names; any other value is checked against `trace.v1`, which rejects it.
#[derive(Debug)]
pub(crate) struct TraceSchema {
    v1: Schema,
    v2: Schema,
}

impl TraceSchema {
    /// Loads `trace.v1` and `trace.v2` from the repository at `root`.
    pub(crate) fn load(root: &Path) -> Result<Self> {
        Ok(Self {
            v1: Schema::load(root, "trace.v1")?,
            v2: Schema::load(root, "trace.v2")?,
        })
    }

    /// Fails with every violation unless `doc` satisfies the schema it names.
    pub(crate) fn validate(&self, doc: &Value) -> Result<()> {
        match doc.get("schema").and_then(Value::as_str) {
            Some("trace.v2") => self.v2.validate(doc),
            _ => self.v1.validate(doc),
        }
    }
}

/// The installed trace of every active L4 fixture of the repository at `root`, in id order,
/// each validated against the trace schema it names.
pub(crate) fn load(root: &Path) -> Result<Vec<(String, Trace)>> {
    let schema = TraceSchema::load(root)?;
    let inventory = Inventory::load(root)?;
    inventory
        .active_l4()
        .into_iter()
        .map(|id| {
            let rel = format!("tests/crosscheck/golden/L4/{id}/trace.json");
            let text = fs::read(root.join(&rel)).with_context(|| format!("reading {rel}"))?;
            let doc = serde_json::from_slice(&text).with_context(|| format!("parsing {rel}"))?;
            schema
                .validate(&doc)
                .with_context(|| format!("checking {rel}"))?;
            let trace = serde_json::from_value(doc).with_context(|| format!("reading {rel}"))?;
            Ok((id.to_owned(), trace))
        })
        .collect()
}
