//! The installed traces of the active L4 fixtures (`tests/crosscheck/golden/L4/<id>/trace.json`,
//! docs/design/crosscheck.md §7.2), read for the generated files of §7.3.

use std::fs;
use std::path::Path;

use anyhow::{Context, Result};
use serde::Deserialize;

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

/// The installed trace of every active L4 fixture of the repository at `root`, in id order,
/// each validated against `trace.v1`.
pub(crate) fn load(root: &Path) -> Result<Vec<(String, Trace)>> {
    let schema = Schema::load(root, "trace.v1")?;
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
