//! The JSON Schemas in `tests/crosscheck/schema/`, and the TOML-to-JSON conversion that TOML
//! documents go through before they are validated.

use std::fs;
use std::path::Path;

use anyhow::{Context, Result, anyhow, ensure};
use serde_json::{Map, Number, Value};

/// The schema directory, relative to the repository root.
pub const SCHEMA_DIR: &str = "tests/crosscheck/schema";

/// A compiled JSON Schema, with `format` keywords enforced.
#[derive(Debug)]
pub struct Schema {
    name: String,
    validator: jsonschema::Validator,
}

impl Schema {
    /// Loads and compiles `<root>/tests/crosscheck/schema/<name>.json`.
    pub fn load(root: &Path, name: &str) -> Result<Self> {
        let path = root.join(SCHEMA_DIR).join(format!("{name}.json"));
        let text =
            fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))?;
        Self::compile(name, &text)
    }

    /// Compiles the schema `text`, named `name` in error messages.
    pub fn compile(name: &str, text: &str) -> Result<Self> {
        let schema: Value = serde_json::from_str(text).context("schema is not JSON")?;
        let validator = jsonschema::options()
            .should_validate_formats(true)
            .build(&schema)
            .map_err(|err| anyhow!("schema is not a valid JSON Schema: {err}"))?;
        Ok(Self {
            name: name.to_owned(),
            validator,
        })
    }

    /// Fails with every violation unless `doc` satisfies the schema. Each one is named by its
    /// location in `doc`, without quoting the offending value, which can be large.
    pub fn validate(&self, doc: &Value) -> Result<()> {
        let errors: Vec<String> = self
            .validator
            .iter_errors(doc)
            .map(|err| format!("at {:?}: {}", err.instance_path().as_str(), err.masked()))
            .collect();
        ensure!(
            errors.is_empty(),
            "invalid against {}: {}",
            self.name,
            errors.join("; ")
        );
        Ok(())
    }
}

/// Converts TOML to JSON; datetimes become their RFC 3339 text so `format: date-time` applies.
pub fn toml_to_json(value: toml::Value) -> Result<Value> {
    Ok(match value {
        toml::Value::String(text) => Value::String(text),
        toml::Value::Integer(int) => Value::from(int),
        toml::Value::Float(float) => {
            Value::Number(Number::from_f64(float).context("non-finite float has no JSON form")?)
        }
        toml::Value::Boolean(flag) => Value::Bool(flag),
        toml::Value::Datetime(datetime) => Value::String(datetime.to_string()),
        toml::Value::Array(items) => {
            Value::Array(items.into_iter().map(toml_to_json).collect::<Result<_>>()?)
        }
        toml::Value::Table(table) => Value::Object(
            table
                .into_iter()
                .map(|(key, value)| Ok((key, toml_to_json(value)?)))
                .collect::<Result<Map<_, _>>>()?,
        ),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const SCHEMA: &str = r#"{ "type": "object", "required": ["id"], "properties": { "id": { "type": "integer" } } }"#;

    #[test]
    fn validate_reports_every_violation_with_the_schema_name() {
        let schema = Schema::compile("demo.v1", SCHEMA).unwrap();
        assert!(schema.validate(&json!({"id": 1})).is_ok());
        let err = schema
            .validate(&json!({"id": "x"}))
            .unwrap_err()
            .to_string();
        assert!(
            err.starts_with("invalid against demo.v1: at \"/id\": "),
            "{err}"
        );
        let big = "y".repeat(1000);
        let err = schema.validate(&json!({ "id": big })).unwrap_err();
        assert!(!err.to_string().contains(&big), "{err}");
    }

    #[test]
    fn compile_rejects_text_that_is_not_a_schema() {
        assert!(Schema::compile("x", "{").is_err());
        assert!(Schema::compile("x", r#"{"type": 5}"#).is_err());
    }

    #[test]
    fn load_reads_a_committed_schema_and_fails_on_a_missing_one() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let lock: toml::Table =
            toml::from_str(&fs::read_to_string(root.join("harness/pob.lock.toml")).unwrap())
                .unwrap();
        let lock = toml_to_json(toml::Value::Table(lock)).unwrap();
        assert!(
            Schema::load(&root, "pob-lock.v1")
                .unwrap()
                .validate(&lock)
                .is_ok()
        );
        assert!(Schema::load(&root, "missing.v1").is_err());
    }
}
