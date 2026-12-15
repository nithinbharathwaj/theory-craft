//! `cargo xtask geometry install`: checks the tree geometry oracle that `gen_geometry` writes and
//! copies its edges into the goldens (PLAN M4-02). `crosscheck manifest` then records them.

use std::fs;
use std::path::Path;

use anyhow::{Context, Result, ensure};
use serde::Deserialize;

use super::GOLDEN_DIR;
use super::regen::write_new;
use crate::harness::check_destination;

/// Where the `gen_geometry` script streams its outputs, relative to the repository root.
const CACHE: &str = ".cache/harness/gen_geometry";

/// One edge record of `edges.jsonl`, as `harness/lua/gen_geometry.lua` describes it.
#[derive(Deserialize)]
#[serde(tag = "shape", rename_all = "lowercase", deny_unknown_fields)]
enum Edge {
    /// A straight connector.
    Line { from: u32, to: u32 },
    /// An arc, with the arguments of PoB's primary `BuildArc` call.
    Arc {
        from: u32,
        to: u32,
        #[serde(rename = "orbit")]
        _orbit: u32,
        #[serde(rename = "centre")]
        _centre: [f64; 2],
        #[serde(rename = "angle")]
        _angle: f64,
        #[serde(rename = "arcAngle")]
        _arc_angle: f64,
        mirrored: bool,
    },
}

/// The counts `summary.json` holds.
#[derive(Debug, PartialEq, Eq, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct Summary {
    edges: usize,
    lines: usize,
    arcs: usize,
    mirrored: usize,
}

/// Checks the cached `edges.jsonl` against its summary and installs it as
/// `tests/crosscheck/golden/geometry/edges.jsonl`.
pub(super) fn install(root: &Path) -> Result<()> {
    let cache = root.join(CACHE);
    let read = |name: &str| {
        let path = cache.join(name);
        fs::read_to_string(&path).with_context(|| {
            format!(
                "reading {} (run `cargo xtask harness run gen_geometry` first)",
                path.display()
            )
        })
    };
    let edges = read("edges.jsonl")?;
    let summary: Summary =
        serde_json::from_str(&read("summary.json")?).context("reading the geometry summary")?;
    ensure!(
        tally(&edges)? == summary,
        "edges.jsonl does not hold the counts of summary.json"
    );
    let dest = format!("{GOLDEN_DIR}/geometry/edges.jsonl");
    check_destination(root, &dest)?;
    write_new(root, &dest, edges.as_bytes())
}

/// The counts of the edge records `text`, which must ascend strictly by `from`, then `to`.
fn tally(text: &str) -> Result<Summary> {
    let mut summary = Summary::default();
    let mut last = None;
    for (n, line) in (1..).zip(text.lines()) {
        let edge: Edge = serde_json::from_str(line).with_context(|| format!("edges.jsonl:{n}"))?;
        let key = match edge {
            Edge::Line { from, to } => {
                summary.lines += 1;
                (from, to)
            }
            Edge::Arc {
                from, to, mirrored, ..
            } => {
                summary.arcs += 1;
                summary.mirrored += usize::from(mirrored);
                (from, to)
            }
        };
        ensure!(
            last < Some(key),
            "edges.jsonl:{n}: edge {key:?} is out of order"
        );
        last = Some(key);
        summary.edges += 1;
    }
    Ok(summary)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ARC: &str = r#"{"from":2,"to":1,"shape":"arc","orbit":2,"centre":[0.5,-1],"angle":0,"arcAngle":1.5,"mirrored":true}"#;

    #[test]
    fn tally_counts_lines_arcs_and_mirrored_arcs() {
        let text = format!("{{\"from\":1,\"to\":9,\"shape\":\"line\"}}\n{ARC}\n");
        let want = Summary {
            edges: 2,
            lines: 1,
            arcs: 1,
            mirrored: 1,
        };
        assert_eq!(tally(&text).unwrap(), want);
    }

    #[test]
    fn tally_rejects_edges_out_of_order_or_repeated() {
        for text in [
            format!("{ARC}\n{{\"from\":1,\"to\":9,\"shape\":\"line\"}}\n"),
            format!("{ARC}\n{ARC}\n"),
        ] {
            let err = tally(&text).unwrap_err();
            assert!(err.to_string().contains("out of order"), "{err}");
        }
    }

    #[test]
    fn tally_rejects_an_unknown_shape_or_field() {
        for line in [
            r#"{"from":1,"to":2,"shape":"curve"}"#,
            r#"{"from":1,"to":2,"shape":"line","orbit":0}"#,
            r#"{"from":1,"to":2,"shape":"arc","orbit":2}"#,
        ] {
            assert!(tally(line).is_err(), "{line}");
        }
    }

    #[test]
    fn install_writes_the_edges_its_summary_counts() {
        let dir = tempfile::TempDir::new().unwrap();
        let cache = dir.path().join(CACHE);
        fs::create_dir_all(&cache).unwrap();
        let edges = format!("{ARC}\n");
        fs::write(cache.join("edges.jsonl"), &edges).unwrap();
        let summary = r#"{"arcs":1,"edges":1,"lines":0,"mirrored":1}"#;
        fs::write(cache.join("summary.json"), summary).unwrap();
        install(dir.path()).unwrap();
        let installed = dir.path().join(GOLDEN_DIR).join("geometry/edges.jsonl");
        assert_eq!(fs::read_to_string(installed).unwrap(), edges);
        fs::write(
            cache.join("summary.json"),
            summary.replace("\"lines\":0", "\"lines\":1"),
        )
        .unwrap();
        assert!(install(dir.path()).is_err());
    }
}
