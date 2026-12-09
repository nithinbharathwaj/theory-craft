//! Validates one example's documents against its JSON Schema.

use anyhow::{Context, Result, anyhow, ensure};
use serde_json::{Map, Number, Value};

use super::extract::{Example, Format};

/// Fails unless every document in `example` satisfies `schema`, with `format` keywords enforced.
pub(super) fn validate(schema: &str, example: &Example) -> Result<()> {
    let schema: Value = serde_json::from_str(schema).context("schema is not JSON")?;
    let validator = jsonschema::options()
        .should_validate_formats(true)
        .build(&schema)
        .map_err(|err| anyhow!("schema is not a valid JSON Schema: {err}"))?;
    let errors: Vec<String> = parse_documents(example)?
        .iter()
        .flat_map(|doc| validator.iter_errors(doc).map(|err| err.to_string()))
        .collect();
    ensure!(
        errors.is_empty(),
        "example is invalid: {}",
        errors.join("; ")
    );
    Ok(())
}

/// A JSON block holds one document or several (JSON Lines); a TOML block holds one.
fn parse_documents(example: &Example) -> Result<Vec<Value>> {
    let documents = match example.format {
        Format::Json => serde_json::Deserializer::from_str(&example.body)
            .into_iter::<Value>()
            .collect::<Result<Vec<_>, _>>()
            .context("example is not JSON")?,
        Format::Toml => {
            let table: toml::Table =
                toml::from_str(&example.body).context("example is not TOML")?;
            vec![toml_to_json(toml::Value::Table(table))?]
        }
    };
    ensure!(!documents.is_empty(), "example is empty");
    Ok(documents)
}

/// Converts TOML to JSON; datetimes become their RFC 3339 text so `format: date-time` applies.
fn toml_to_json(value: toml::Value) -> Result<Value> {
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
    use crate::doc_examples::extract::ExampleKey;

    const DATE_TIME_SCHEMA: &str =
        r#"{ "properties": { "at": { "type": "string", "format": "date-time" } } }"#;

    fn example(format: Format, body: &str) -> Example {
        let key = ExampleKey {
            id: "t".into(),
            schema: "t.v1".into(),
            owner: "M0-01".into(),
        };
        Example {
            key,
            format,
            body: body.to_owned(),
        }
    }

    #[test]
    fn format_keywords_are_enforced() {
        let good = example(Format::Json, r#"{"at": "2026-12-09T10:00:00Z"}"#);
        let bad = example(Format::Json, r#"{"at": "yesterday"}"#);
        assert!(validate(DATE_TIME_SCHEMA, &good).is_ok());
        assert!(validate(DATE_TIME_SCHEMA, &bad).is_err());
    }

    #[test]
    fn toml_datetimes_validate_as_rfc3339_strings() {
        let doc = example(Format::Toml, "at = 2026-12-09T10:00:00Z\n");
        assert_eq!(
            parse_documents(&doc).unwrap(),
            [serde_json::json!({"at": "2026-12-09T10:00:00Z"})]
        );
        assert!(validate(DATE_TIME_SCHEMA, &doc).is_ok());
    }

    #[test]
    fn non_finite_toml_floats_are_rejected() {
        assert!(parse_documents(&example(Format::Toml, "x = nan\n")).is_err());
    }
}
