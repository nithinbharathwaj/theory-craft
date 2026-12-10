//! `crates/core/stats/outputs.toml` (schema `outputs.v1`), read strictly and resolved into the
//! names and Rust identifiers the generator writes.

use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Context, Result, ensure};
use serde::Deserialize;

/// The file as written.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct SpecFile {
    schema: String,
    #[serde(default)]
    dimensions: BTreeMap<String, Vec<String>>,
    #[serde(rename = "family")]
    families: Vec<FamilyFile>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct FamilyFile {
    name: String,
    #[serde(default)]
    numbers: Vec<String>,
    #[serde(default)]
    flags: Vec<String>,
}

/// The Lua type of a scalar stat.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    Number,
    Bool,
}

/// One scalar stat.
#[derive(Debug)]
pub(super) struct Stat {
    pub(super) pob: String,
    pub(super) ident: String,
    pub(super) family: String,
    pub(super) kind: Kind,
}

/// The resolved specification.
#[derive(Debug)]
pub(super) struct Spec {
    /// The output families, in declaration order.
    pub(super) families: Vec<String>,
    /// The stats, in declaration order.
    pub(super) stats: Vec<Stat>,
}

const SCHEMA: &str = "outputs.v1";

/// Reads and checks `text`.
pub(super) fn parse(text: &str) -> Result<Spec> {
    let file: SpecFile = toml::from_str(text).context("parsing")?;
    ensure!(
        file.schema == SCHEMA,
        "schema is {:?}, not {SCHEMA:?}",
        file.schema
    );
    for (name, values) in &file.dimensions {
        ensure!(!values.is_empty(), "dimension {name} is empty");
        unique(values.iter().map(String::as_str)).with_context(|| format!("dimension {name}"))?;
    }
    let families = file
        .families
        .iter()
        .map(|family| {
            let name = &family.name;
            ensure!(
                upper_camel(name)? == *name,
                "{name:?} is not UpperCamelCase"
            );
            Ok(name.clone())
        })
        .collect::<Result<Vec<_>>>()?;
    unique(families.iter().map(String::as_str)).context("families")?;
    let stats = stats(&file)?;
    Ok(Spec { families, stats })
}

/// The stats of every family, templates expanded.
fn stats(file: &SpecFile) -> Result<Vec<Stat>> {
    let mut stats = Vec::new();
    for family in &file.families {
        ensure!(
            !family.numbers.is_empty() || !family.flags.is_empty(),
            "family {} declares no stat",
            family.name
        );
        let kinds = [(Kind::Number, &family.numbers), (Kind::Bool, &family.flags)];
        for (kind, templates) in kinds {
            for template in templates {
                let context = || format!("family {}", family.name);
                for pob in expand(template, &file.dimensions).with_context(context)? {
                    let ident = upper_camel(&pob)?;
                    let family = family.name.clone();
                    stats.push(Stat {
                        pob,
                        ident,
                        family,
                        kind,
                    });
                }
            }
        }
    }
    unique(stats.iter().map(|stat| stat.pob.as_str())).context("stats")?;
    unique(stats.iter().map(|stat| stat.ident.as_str())).context("stat identifiers")?;
    Ok(stats)
}

/// The names `template` expands to: itself, or one per value of its one `{dimension}`.
fn expand(template: &str, dimensions: &BTreeMap<String, Vec<String>>) -> Result<Vec<String>> {
    let Some((head, rest)) = template.split_once('{') else {
        ensure!(!template.contains('}'), "{template:?} has an unopened `}}`");
        return Ok(vec![template.to_owned()]);
    };
    let (dimension, tail) = rest
        .split_once('}')
        .with_context(|| format!("{template:?} has an unclosed `{{`"))?;
    ensure!(
        !tail.contains(['{', '}']),
        "{template:?} has more than one placeholder"
    );
    let values = dimensions
        .get(dimension)
        .with_context(|| format!("{template:?} names an unknown dimension"))?;
    Ok(values
        .iter()
        .map(|value| format!("{head}{value}{tail}"))
        .collect())
}

/// A PoB table key the generator accepts: ASCII letters, digits, `_` and `:`, starting with a
/// letter. Such a key is the same string in a typed path and in Rust source.
pub(super) fn key(pob: &str) -> Result<String> {
    ensure!(
        pob.starts_with(|c: char| c.is_ascii_alphabetic())
            && pob
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "_:".contains(c)),
        "{pob:?} is not a letter followed by letters, digits, `_` or `:`"
    );
    Ok(pob.to_owned())
}

/// The UpperCamelCase identifier of `pob`: its alphanumeric runs, each starting upper case.
pub(super) fn upper_camel(pob: &str) -> Result<String> {
    key(pob)?;
    let ident: String = pob
        .split(|c: char| !c.is_ascii_alphanumeric())
        .flat_map(|run| {
            let mut chars = run.chars();
            let first = chars.next().map(|first| first.to_ascii_uppercase());
            first.into_iter().chain(chars)
        })
        .collect();
    ensure!(
        ident != "Self",
        "{pob:?} gives the reserved identifier Self"
    );
    Ok(ident)
}

/// Fails naming the first value of `values` that repeats.
pub(super) fn unique<'a>(values: impl IntoIterator<Item = &'a str>) -> Result<()> {
    let mut seen = BTreeSet::new();
    for value in values {
        ensure!(seen.insert(value), "{value:?} is declared twice");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const MINIMAL: &str = r#"
schema = "outputs.v1"
[dimensions]
element = ["Fire", "Cold"]
[[family]]
name = "Resists"
numbers = ["{element}Resist", "Gear:Armour"]
flags = ["LifeHasOverride"]
[[family]]
name = "Hits"
numbers = ["allMult"]
"#;

    /// Edits of [`MINIMAL`] (replace the first `.0` with `.1`) and the error each must give.
    const MALFORMED: &[(&str, &str, &str)] = &[
        ("= \"outputs.v1\"", "= \"outputs.v2\"", "not \"outputs.v1\""),
        ("[\"allMult\"]", "[\"allMult\"]\nextra = 1", "unknown field"),
        ("[\"allMult\"]", "[]", "declares no stat"),
        ("[\"Fire\", \"Cold\"]", "[]", "dimension element is empty"),
        (
            "[\"Fire\", \"Cold\"]",
            "[\"Fire\", \"Fire\"]",
            "declared twice",
        ),
        ("\"Gear:Armour\"", "\"{pool}Armour\"", "unknown dimension"),
        (
            "\"Gear:Armour\"",
            "\"{element}{element}\"",
            "more than one placeholder",
        ),
        ("\"Gear:Armour\"", "\"Gear{Armour\"", "unclosed"),
        ("\"Gear:Armour\"", "\"Gear}Armour\"", "unopened"),
        (
            "\"Gear:Armour\"",
            "\"Gear/Armour\"",
            "not a letter followed by",
        ),
        ("\"Gear:Armour\"", "\"1Armour\"", "not a letter followed by"),
        ("\"Gear:Armour\"", "\"FireResist\"", "declared twice"),
        (
            "\"Gear:Armour\"",
            "\"Gear_Armour\", \"GearArmour\"",
            "declared twice",
        ),
        ("\"Gear:Armour\"", "\"Self\"", "reserved identifier"),
        ("name = \"Hits\"", "name = \"Resists\"", "declared twice"),
        ("name = \"Hits\"", "name = \"hits\"", "not UpperCamelCase"),
    ];

    #[test]
    fn parse_expands_templates_in_dimension_order_and_derives_identifiers() {
        let spec = parse(MINIMAL).unwrap();
        let names: Vec<(&str, &str, &str, Kind)> = spec
            .stats
            .iter()
            .map(|stat| {
                (
                    stat.pob.as_str(),
                    stat.ident.as_str(),
                    stat.family.as_str(),
                    stat.kind,
                )
            })
            .collect();
        assert_eq!(
            names,
            [
                ("FireResist", "FireResist", "Resists", Kind::Number),
                ("ColdResist", "ColdResist", "Resists", Kind::Number),
                ("Gear:Armour", "GearArmour", "Resists", Kind::Number),
                ("LifeHasOverride", "LifeHasOverride", "Resists", Kind::Bool),
                ("allMult", "AllMult", "Hits", Kind::Number),
            ]
        );
        assert_eq!(spec.families, ["Resists", "Hits"]);
    }

    #[test]
    fn parse_rejects_each_malformed_declaration() {
        for (from, to, message) in MALFORMED {
            assert!(MINIMAL.contains(from), "{from}");
            let err = format!("{:#}", parse(&MINIMAL.replacen(from, to, 1)).unwrap_err());
            assert!(err.contains(message), "{to}: {err}");
        }
    }
}
