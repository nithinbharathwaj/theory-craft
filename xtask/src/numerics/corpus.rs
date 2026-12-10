//! Reads the gen_numerics corpus: one `<fn>.jsonl` file per inventoried function or operator.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use anyhow::{Context, Result, anyhow, bail, ensure};
use serde::Deserialize;

/// Case counts read from a corpus whose every line was valid. Built by [`Corpus::read`]; the
/// inventory check reads it.
#[derive(Debug, Default)]
pub(super) struct Corpus {
    /// Cases per function name and argument count.
    pub(super) cases: BTreeMap<String, BTreeMap<usize, u64>>,
    /// `string.format` cases per format argument.
    pub(super) formats: BTreeMap<String, u64>,
}

/// The part of a corpus line the coverage check reads.
#[derive(Debug, Deserialize)]
struct Case {
    /// `<fn>#<6 digits>`.
    id: String,
    /// The function or operator the case calls.
    #[serde(rename = "fn")]
    function: String,
    /// The typed arguments; only their count is read.
    args: Vec<serde_json::Value>,
}

impl Corpus {
    /// Reads `dir`, which must hold nothing but `<name>.jsonl` files for names in `names`. Every
    /// line must satisfy `schema`, name the file's function, and have an id `<fn>#…` greater
    /// than the line before, so ids are sorted and unique.
    pub(super) fn read(dir: &Path, schema: &Path, names: &BTreeSet<String>) -> Result<Self> {
        let schema: serde_json::Value = serde_json::from_str(
            &fs::read_to_string(schema).with_context(|| format!("reading {}", schema.display()))?,
        )
        .context("parsing the l0-numerics schema")?;
        let validator = jsonschema::options()
            .build(&schema)
            .map_err(|err| anyhow!("compiling the l0-numerics schema: {err}"))?;
        let entries = fs::read_dir(dir).with_context(|| {
            format!(
                "listing {}; run `cargo xtask harness run gen_numerics`",
                dir.display()
            )
        })?;
        let mut corpus = Self::default();
        for entry in entries {
            let entry = entry?;
            let file = entry.file_name();
            let name = file
                .to_str()
                .and_then(|file| file.strip_suffix(".jsonl"))
                .filter(|name| names.contains(*name) && entry.path().is_file());
            let Some(name) = name else {
                bail!(
                    "{} is not the corpus file of an inventoried function or operator",
                    entry.path().display()
                );
            };
            let text = fs::read_to_string(entry.path())
                .with_context(|| format!("reading {}", entry.path().display()))?;
            corpus
                .add_file(name, &text, &validator)
                .with_context(|| format!("in {}", entry.path().display()))?;
        }
        Ok(corpus)
    }

    /// Counts the lines of the corpus file of `name`.
    ///
    /// # Errors
    ///
    /// Fails on the first line that is not JSON, breaks the schema, names another function, has
    /// an id that does not start with `<name>#`, or has an id not greater than the line before.
    /// The error names the line.
    fn add_file(
        &mut self,
        name: &str,
        text: &str,
        validator: &jsonschema::Validator,
    ) -> Result<()> {
        let mut last_id = String::new();
        for (n, line) in text.lines().enumerate() {
            let at = || format!("line {}", n + 1);
            let value: serde_json::Value = serde_json::from_str(line).with_context(at)?;
            if let Some(err) = validator.iter_errors(&value).next() {
                return Err(anyhow!("{err}").context(at()));
            }
            let case: Case = serde_json::from_value(value).with_context(at)?;
            ensure!(case.function == name, "{}: fn is {:?}", at(), case.function);
            let prefixed = case
                .id
                .strip_prefix(name)
                .is_some_and(|rest| rest.starts_with('#'));
            ensure!(
                prefixed,
                "{}: id {:?} does not start with {name}#",
                at(),
                case.id
            );
            ensure!(
                case.id > last_id,
                "{}: id {:?} does not follow {last_id:?}",
                at(),
                case.id
            );
            if name == "string.format"
                && let Some(spec) = case.args.first().and_then(|arg| arg.get("v")?.as_str())
            {
                *self.formats.entry(spec.to_owned()).or_default() += 1;
            }
            *self
                .cases
                .entry(case.function)
                .or_default()
                .entry(case.args.len())
                .or_default() += 1;
            last_id = case.id;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TONUMBER_1: &str = r#"{"args":[{"t":"str","v":"1"},{"t":"f64","v":"4030000000000000"}],"fn":"tonumber","id":"tonumber#000001","results":[{"t":"nil"}]}"#;
    const TONUMBER_2: &str = r#"{"args":[{"t":"str","v":"2"}],"fn":"tonumber","id":"tonumber#000002","results":[{"t":"nil"}]}"#;
    const FORMAT_1: &str = r#"{"args":[{"t":"str","v":"%.2f"},{"t":"f64","v":"3ff0000000000000"}],"fn":"string.format","id":"string.format#000001","results":[{"t":"str","v":"1.00"}]}"#;

    type Files<'a> = &'a [(&'a str, &'a str)];

    fn read(files: Files<'_>) -> Result<Corpus> {
        let dir = tempfile::TempDir::new()?;
        for (file, text) in files {
            fs::write(dir.path().join(file), text)?;
        }
        let schema = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../tests/crosscheck/schema/l0-numerics.v1.json");
        let names = ["tonumber", "string.format", "math.abs"]
            .map(str::to_owned)
            .into();
        Corpus::read(dir.path(), &schema, &names)
    }

    #[test]
    fn read_lines_are_counted_by_name_arity_and_format() {
        let corpus = read(&[
            ("tonumber.jsonl", &format!("{TONUMBER_1}\n{TONUMBER_2}\n")),
            ("string.format.jsonl", &format!("{FORMAT_1}\n")),
        ])
        .unwrap();
        assert_eq!(corpus.cases["tonumber"], BTreeMap::from([(1, 1), (2, 1)]));
        assert_eq!(corpus.formats, BTreeMap::from([("%.2f".to_owned(), 1)]));
    }

    #[test]
    fn read_malformed_corpus_is_an_error() {
        let zero_with_finite_class = r#"{"args":[{"t":"f64","v":"0000000000000000"}],"fn":"math.abs","id":"math.abs#000001","results":[{"class":"finite","t":"f64","v":"0000000000000000"}]}"#;
        let cases: [(&str, Files<'_>, &str); 6] = [
            (
                "line breaking the schema",
                &[("math.abs.jsonl", zero_with_finite_class)],
                "line 1",
            ),
            (
                "file of an uninventoried name",
                &[("XOR64.jsonl", TONUMBER_1)],
                "XOR64.jsonl is not the corpus file",
            ),
            (
                "file that is not jsonl",
                &[("notes.txt", "x")],
                "notes.txt is not the corpus file",
            ),
            (
                "line of another function",
                &[("math.abs.jsonl", TONUMBER_1)],
                "fn is \"tonumber\"",
            ),
            (
                "id of another function",
                &[(
                    "tonumber.jsonl",
                    &TONUMBER_1.replace("tonumber#000001", "tonumbers#000001"),
                )],
                "does not start with tonumber#",
            ),
            (
                "repeated id",
                &[("tonumber.jsonl", &format!("{TONUMBER_1}\n{TONUMBER_1}\n"))],
                "does not follow",
            ),
        ];
        for (why, files, want) in cases {
            let err = format!("{:#}", read(files).unwrap_err());
            assert!(err.contains(want), "{why}: {err}");
        }
    }
}
