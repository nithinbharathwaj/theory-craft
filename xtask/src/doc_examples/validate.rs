//! Validates one example's documents against its JSON Schema.

use anyhow::{Context, Result, ensure};
use serde_json::Value;

use super::extract::{Example, Format};
use crate::schema::{Schema, toml_to_json};

/// Fails unless every document in `example` satisfies `schema`, with `format` keywords enforced.
pub(super) fn validate(schema: &str, example: &Example) -> Result<()> {
    let schema = Schema::compile(&example.key.schema, schema)?;
    for doc in parse_documents(example)? {
        schema.validate(&doc).context("example is invalid")?;
    }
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
