//! Reads the marked examples and the example index table out of the Markdown document.

use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Context, Result, bail, ensure};

const MARKER_START: &str = "<!-- example:";
const MARKER_END: &str = "-->";
const FENCE: &str = "```";
const INDEX_HEADER: &str = "| Example id | Schema | Owner |";

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Format {
    Json,
    Toml,
}

/// One marked, fenced example.
#[derive(Debug)]
pub(super) struct Example {
    pub(super) key: ExampleKey,
    pub(super) format: Format,
    pub(super) body: String,
}

/// The identity of an example, as its marker and the index table both state it.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct ExampleKey {
    pub(super) id: String,
    pub(super) schema: String,
    pub(super) owner: String,
}

/// Extracts every marked example. A line that looks like a marker but does not parse is an error,
/// so a near-miss never turns a normative example into an illustrative one.
pub(super) fn extract_examples(doc: &str) -> Result<Vec<Example>> {
    let mut lines = doc.lines().enumerate();
    let mut examples = Vec::new();
    while let Some((index, line)) = lines.next() {
        if looks_like_marker(line) {
            let example = read_example(line, &mut lines)
                .with_context(|| format!("line {}: malformed example", index + 1))?;
            examples.push(example);
        }
    }
    Ok(examples)
}

/// Lines starting with `<!--`, optional whitespace and `example`, in any case.
fn looks_like_marker(line: &str) -> bool {
    line.trim_start()
        .strip_prefix("<!--")
        .and_then(|rest| rest.trim_start().get(..7))
        .is_some_and(|word| word.eq_ignore_ascii_case("example"))
}

fn read_example<'a>(
    marker: &str,
    lines: &mut impl Iterator<Item = (usize, &'a str)>,
) -> Result<Example> {
    let key = parse_marker(marker)?;
    let format = match lines.next().map(|(_, line)| line.trim()) {
        Some("```json") => Format::Json,
        Some("```toml") => Format::Toml,
        other => bail!("marker must be followed by a json or toml fence, found {other:?}"),
    };
    let mut body = String::new();
    loop {
        match lines.next() {
            Some((_, line)) if line.trim() == FENCE => break,
            Some((_, line)) => {
                body.push_str(line);
                body.push('\n');
            }
            None => bail!("unterminated fence"),
        }
    }
    Ok(Example { key, format, body })
}

/// Parses `<!-- example: id=<id> schema=<schema> owner=<task> -->`.
fn parse_marker(line: &str) -> Result<ExampleKey> {
    let inner = line
        .trim()
        .strip_prefix(MARKER_START)
        .and_then(|rest| rest.strip_suffix(MARKER_END))
        .context("marker must read `<!-- example: id=… schema=… owner=… -->` on one line")?;
    let mut fields = BTreeMap::new();
    for pair in inner.split_whitespace() {
        let (key, value) = pair
            .split_once('=')
            .context(format!("expected key=value: {pair}"))?;
        ensure!(
            matches!(key, "id" | "schema" | "owner"),
            "unknown marker field {key}"
        );
        ensure!(
            is_marker_value(value),
            "marker value {value:?} must be non-empty ASCII letters, digits, '.', '-' or '_'"
        );
        ensure!(fields.insert(key, value).is_none(), "duplicate {key}");
    }
    let mut field = |key: &str| {
        fields
            .remove(key)
            .map(str::to_owned)
            .context(format!("marker lacks {key}="))
    };
    Ok(ExampleKey {
        id: field("id")?,
        schema: field("schema")?,
        owner: field("owner")?,
    })
}

fn is_marker_value(value: &str) -> bool {
    !value.is_empty()
        && value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
}

/// Reads the `| Example id | Schema | Owner |` table. The schema cell's first backticked word is
/// the schema; any note after it, such as "(one per line)", is ignored.
pub(super) fn index_table(doc: &str) -> Result<BTreeSet<ExampleKey>> {
    let mut lines = doc.lines().skip_while(|line| line.trim() != INDEX_HEADER);
    ensure!(
        lines.next().is_some(),
        "example index table `{INDEX_HEADER}` not found"
    );
    lines
        .next()
        .context("example index table has no separator row")?;
    lines
        .take_while(|line| line.trim_start().starts_with('|'))
        .map(|row| parse_index_row(row).with_context(|| format!("example index row: {row}")))
        .collect()
}

fn parse_index_row(row: &str) -> Result<ExampleKey> {
    let cells: Vec<&str> = row
        .trim()
        .trim_matches('|')
        .split('|')
        .map(str::trim)
        .collect();
    let [id, schema, owner] = cells[..] else {
        bail!("expected 3 cells, found {}", cells.len());
    };
    let schema = schema.split('`').nth(1).unwrap_or(schema);
    Ok(ExampleKey {
        id: id.trim_matches('`').to_owned(),
        schema: schema.to_owned(),
        owner: owner.to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn near_miss_markers_are_errors() {
        for marker in [
            "<!--example: id=a schema=b.v1 owner=M0-01 -->",
            "<!-- example id=a schema=b.v1 owner=M0-01 -->",
            "<!-- Example: id=a schema=b.v1 owner=M0-01 -->",
            "<!-- EXAMPLE: id=a schema=b.v1 owner=M0-01 -->",
            "  <!--   example: id=a schema=b.v1 owner=M0-01 -->",
            "<!-- example: id=a schema=b.v1 owner=M0-01",
        ] {
            let doc = format!("{marker}\n```json\n{{}}\n```\n");
            assert!(extract_examples(&doc).is_err(), "accepted: {marker}");
        }
    }

    #[test]
    fn mentions_of_the_marker_inside_prose_are_ignored() {
        let doc = "- A block preceded by `<!-- example: id=<id> -->` is normative.\n";
        assert!(extract_examples(doc).unwrap().is_empty());
    }

    #[test]
    fn index_table_rows_are_parsed() {
        let doc = "\n| Example id | Schema | Owner |\n|---|---|---|\n\
                   | `pin` | `pob-lock.v1` | M0-04 |\n\
                   | `reqs` | `oracle-request.v1` (one per line) | M2-33 |\n\nprose\n";
        let keys: Vec<_> = index_table(doc).unwrap().into_iter().collect();
        let [pin, reqs] = &keys[..] else {
            panic!("expected 2 rows: {keys:?}")
        };
        assert_eq!(
            (pin.id.as_str(), pin.schema.as_str(), pin.owner.as_str()),
            ("pin", "pob-lock.v1", "M0-04")
        );
        assert_eq!(
            (reqs.id.as_str(), reqs.schema.as_str()),
            ("reqs", "oracle-request.v1")
        );
    }

    #[test]
    fn missing_or_malformed_index_table_is_an_error() {
        assert!(index_table("no table here\n").is_err());
        assert!(index_table("| Example id | Schema | Owner |\n|---|\n| a | b |\n").is_err());
    }
}
