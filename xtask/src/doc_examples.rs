//! `cargo xtask doc-examples`: validates the normative examples in `docs/design/crosscheck.md`
//! against their schemas, following the rules in that document's preamble.
//!
//! An example of an owner listed in `landed.toml` must have `<schema>.json` and must validate;
//! examples of unlisted owners are skipped. The marked examples must match the preamble's index
//! table exactly, and a near-miss marker is an error.

mod extract;
mod validate;

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::fs;
use std::path::Path;

use anyhow::{Context, Result, ensure};
use serde::Deserialize;

use extract::{Example, ExampleKey, extract_examples, index_table};

const DOC: &str = "docs/design/crosscheck.md";
const SCHEMA_DIR: &str = "tests/crosscheck/schema";

/// Validates every marked example and fails if any listed owner's example fails.
pub fn run(root: &Path) -> Result<()> {
    let doc = fs::read_to_string(root.join(DOC)).with_context(|| format!("reading {DOC}"))?;
    let schema_dir = root.join(SCHEMA_DIR);
    let landed_text = fs::read_to_string(schema_dir.join("landed.toml"))
        .with_context(|| format!("reading {SCHEMA_DIR}/landed.toml"))?;
    let landed: Landed = toml::from_str(&landed_text).context("parsing landed.toml")?;
    let findings = check_all(&doc, &landed, &load_schemas(&schema_dir)?)?;
    for finding in &findings {
        println!("doc-examples: {finding}");
    }
    let failures = findings
        .iter()
        .filter(|f| matches!(f.outcome, Outcome::Failed(_)))
        .count();
    ensure!(
        failures == 0,
        "{failures} normative example check(s) failed"
    );
    Ok(())
}

/// Reads every `<schema>.json` in `dir`, keyed by schema name.
fn load_schemas(dir: &Path) -> Result<BTreeMap<String, String>> {
    let mut schemas = BTreeMap::new();
    for entry in fs::read_dir(dir).with_context(|| format!("listing {}", dir.display()))? {
        let path = entry?.path();
        if path.extension().is_some_and(|ext| ext == "json")
            && let Some(name) = path.file_stem().and_then(|stem| stem.to_str())
        {
            let text =
                fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))?;
            schemas.insert(name.to_owned(), text);
        }
    }
    Ok(schemas)
}

/// `tests/crosscheck/schema/landed.toml`: the owners whose schemas must exist.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Landed {
    owners: BTreeSet<String>,
}

#[derive(Debug, PartialEq)]
enum Outcome {
    Valid,
    Skipped,
    Failed(String),
}

#[derive(Debug)]
struct Finding {
    subject: String,
    outcome: Outcome,
}

impl fmt::Display for Finding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.outcome {
            Outcome::Valid => write!(f, "ok    {}", self.subject),
            Outcome::Skipped => write!(f, "skip  {} (owner not in landed.toml)", self.subject),
            Outcome::Failed(reason) => write!(f, "FAIL  {}: {reason}", self.subject),
        }
    }
}

/// Checks every example, the example index table, and listed owners that own no example.
fn check_all(
    doc: &str,
    landed: &Landed,
    schemas: &BTreeMap<String, String>,
) -> Result<Vec<Finding>> {
    let examples = extract_examples(doc).with_context(|| format!("reading {DOC}"))?;
    let mut findings: Vec<Finding> = examples
        .iter()
        .map(|example| Finding {
            subject: describe(&example.key),
            outcome: check_example(example, landed, schemas),
        })
        .collect();
    findings.extend(index_mismatches(&examples, &index_table(doc)?));
    let owners: BTreeSet<&str> = examples.iter().map(|e| e.key.owner.as_str()).collect();
    findings.extend(
        landed
            .owners
            .iter()
            .filter(|o| !owners.contains(o.as_str()))
            .map(|owner| failed(format!("landed.toml owner {owner}"), "owns no example")),
    );
    Ok(findings)
}

/// Every difference between the marked examples and the preamble's index table.
fn index_mismatches(examples: &[Example], table: &BTreeSet<ExampleKey>) -> Vec<Finding> {
    let marked: BTreeSet<&ExampleKey> = examples.iter().map(|example| &example.key).collect();
    let unlisted = marked
        .iter()
        .filter(|key| !table.contains(key))
        .map(|key| failed(describe(key), "marked but not in the example index table"));
    let unmarked = table
        .iter()
        .filter(|key| !marked.contains(key))
        .map(|key| failed(describe(key), "in the example index table but not marked"));
    unlisted.chain(unmarked).collect()
}

fn describe(key: &ExampleKey) -> String {
    format!("{} ({}, {})", key.id, key.schema, key.owner)
}

fn failed(subject: String, reason: &str) -> Finding {
    Finding {
        subject,
        outcome: Outcome::Failed(reason.to_owned()),
    }
}

fn check_example(
    example: &Example,
    landed: &Landed,
    schemas: &BTreeMap<String, String>,
) -> Outcome {
    let key = &example.key;
    if !landed.owners.contains(&key.owner) {
        return Outcome::Skipped;
    }
    let Some(schema) = schemas.get(&key.schema) else {
        return Outcome::Failed(format!(
            "schema {SCHEMA_DIR}/{}.json is missing",
            key.schema
        ));
    };
    match validate::validate(schema, example) {
        Ok(()) => Outcome::Valid,
        Err(err) => Outcome::Failed(format!("{err:#}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCHEMA: &str = r#"{
        "type": "object",
        "required": ["schema", "id"],
        "properties": { "schema": { "const": "demo.v1" }, "id": { "type": "integer" } }
    }"#;

    /// A document with an index table listing `demo` and one marked example.
    fn doc(owner: &str, body: &str) -> String {
        format!(
            "| Example id | Schema | Owner |\n|---|---|---|\n| `demo` | `demo.v1` | {owner} |\n\n\
             <!-- example: id=demo schema=demo.v1 owner={owner} -->\n{body}\n"
        )
    }

    fn landed(owners: &[&str]) -> Landed {
        Landed {
            owners: owners.iter().map(|o| (*o).to_owned()).collect(),
        }
    }

    fn outcomes(doc: &str, owners: &[&str], schemas: &[(&str, &str)]) -> Vec<Outcome> {
        let schemas = schemas
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect();
        let findings = check_all(doc, &landed(owners), &schemas).unwrap();
        findings
            .into_iter()
            .map(|finding| finding.outcome)
            .collect()
    }

    const VALID_TOML: &str = "```toml\nschema = \"demo.v1\"\nid = 1\n```";

    #[test]
    fn listed_owner_with_valid_example_passes() {
        assert_eq!(
            outcomes(
                &doc("M0-04", VALID_TOML),
                &["M0-04"],
                &[("demo.v1", SCHEMA)]
            ),
            [Outcome::Valid]
        );
    }

    #[test]
    fn listed_owner_with_missing_schema_fails() {
        let found = outcomes(&doc("M0-04", VALID_TOML), &["M0-04"], &[]);
        assert!(matches!(&found[..], [Outcome::Failed(reason)] if reason.contains("missing")));
    }

    #[test]
    fn listed_owner_with_invalid_example_fails() {
        let body = "```toml\nschema = \"demo.v1\"\nid = \"one\"\n```";
        let found = outcomes(&doc("M0-04", body), &["M0-04"], &[("demo.v1", SCHEMA)]);
        assert!(matches!(&found[..], [Outcome::Failed(reason)] if reason.contains("invalid")));
    }

    #[test]
    fn unlisted_owner_is_skipped_even_without_schema() {
        assert_eq!(
            outcomes(&doc("M3-21", VALID_TOML), &[], &[]),
            [Outcome::Skipped]
        );
    }

    #[test]
    fn json_lines_validate_every_line() {
        let good = "```json\n{\"schema\": \"demo.v1\", \"id\": 1}\n{\"schema\": \"demo.v1\", \"id\": 2}\n```";
        let bad = "```json\n{\"schema\": \"demo.v1\", \"id\": 1}\n{\"schema\": \"demo.v2\", \"id\": 2}\n```";
        let schemas = [("demo.v1", SCHEMA)];
        assert_eq!(
            outcomes(&doc("M0-04", good), &["M0-04"], &schemas),
            [Outcome::Valid]
        );
        let found = outcomes(&doc("M0-04", bad), &["M0-04"], &schemas);
        assert!(matches!(&found[..], [Outcome::Failed(_)]));
    }

    #[test]
    fn listed_owner_without_example_fails() {
        let found = outcomes(
            &doc("M0-04", VALID_TOML),
            &["M0-04", "M0-4"],
            &[("demo.v1", SCHEMA)],
        );
        assert!(
            matches!(&found[..], [Outcome::Valid, Outcome::Failed(r)] if r.contains("no example"))
        );
    }

    #[test]
    fn malformed_markers_are_errors() {
        let schemas = BTreeMap::new();
        for bad in [
            doc("M0-04", "not a fence"),
            doc("M0-04", "```toml\nid = 1"),
            doc("M0-04 extra", VALID_TOML),
            doc("../x", VALID_TOML),
            "<!-- example: id=a schema=b -->\n```json\n{}\n```\n".to_owned(),
        ] {
            assert!(
                check_all(&bad, &landed(&[]), &schemas).is_err(),
                "accepted: {bad}"
            );
        }
    }

    #[test]
    fn index_table_mismatches_fail() {
        let renamed = doc("M0-04", VALID_TOML).replace("| `demo` |", "| `other` |");
        let found = outcomes(&renamed, &[], &[]);
        let [
            Outcome::Skipped,
            Outcome::Failed(marked),
            Outcome::Failed(listed),
        ] = &found[..]
        else {
            panic!("unexpected outcomes: {found:?}");
        };
        assert!(marked.contains("not in the example index table"));
        assert!(listed.contains("not marked"));
    }

    /// The real document: every marker parses and matches the index table exactly.
    #[test]
    fn repository_examples_match_the_index_table() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join(DOC);
        let doc = fs::read_to_string(path).unwrap();
        let examples = extract_examples(&doc).unwrap();
        assert!(!examples.is_empty());
        assert!(index_mismatches(&examples, &index_table(&doc).unwrap()).is_empty());
    }
}
