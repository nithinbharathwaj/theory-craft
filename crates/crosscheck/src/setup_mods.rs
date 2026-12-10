//! The `setup-mods` record's comparison: an actor's ModDB after setup against the golden's
//! `mods.json` entry, byte for byte (crosscheck.md §5.2, §9.5).

use std::collections::{BTreeMap, BTreeSet};

use tc_core::canon::{self, CanonKey, CanonValue};

use crate::Error;
use crate::driver::excerpt;

/// Where an engine ModDB differs from the golden's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Difference {
    /// The two have different numbers of layers.
    LayerCount {
        /// The golden's.
        golden: usize,
        /// The engine's.
        engine: usize,
    },
    /// A name's mod list differs in a layer, or only one side has the name.
    Name {
        /// The layer, from 0.
        layer: usize,
        /// The mod name.
        name: String,
    },
}

/// Compares two `mods.json` actor entries, the golden's and the engine's. They match iff the
/// result is empty: the same number of layers, and in each the same names with byte-identical
/// mod lists in canon, order included. Nothing is normalised.
///
/// # Errors
///
/// [`Error::Invalid`] when either entry is not a `mods.json` actor entry.
pub fn compare(golden: &CanonValue, engine: &CanonValue) -> Result<Vec<Difference>, Error> {
    let (golden, engine) = (layers(golden)?, layers(engine)?);
    if golden.len() != engine.len() {
        return Ok(vec![Difference::LayerCount {
            golden: golden.len(),
            engine: engine.len(),
        }]);
    }
    let mut differences = Vec::new();
    for (layer, (golden, engine)) in golden.iter().zip(&engine).enumerate() {
        let names: BTreeSet<&String> = golden.keys().chain(engine.keys()).collect();
        differences.extend(
            names
                .into_iter()
                .filter(|name| golden.get(*name) != engine.get(*name))
                .map(|name| Difference::Name {
                    layer,
                    name: name.clone(),
                }),
        );
    }
    Ok(differences)
}

/// Each layer's mod lists, by name, encoded in canon.
fn layers(actor: &CanonValue) -> Result<Vec<BTreeMap<String, String>>, Error> {
    let Some(CanonValue::Array(layers)) = field(actor, "layers") else {
        return Err(invalid(actor));
    };
    layers
        .iter()
        .map(|layer| match field(layer, "mods") {
            Some(CanonValue::Empty) => Ok(BTreeMap::new()),
            Some(CanonValue::Object(mods)) => mods
                .iter()
                .map(|(name, list)| match (name, list) {
                    (CanonKey::Str(name), CanonValue::Array(_)) => {
                        Ok((name.clone(), canon::encode(list)))
                    }
                    _ => Err(invalid(layer)),
                })
                .collect(),
            _ => Err(invalid(layer)),
        })
        .collect()
}

fn field<'v>(value: &'v CanonValue, key: &str) -> Option<&'v CanonValue> {
    match value {
        CanonValue::Object(fields) => fields.get(&CanonKey::Str(key.to_owned())),
        _ => None,
    }
}

fn invalid(value: &CanonValue) -> Error {
    Error::Invalid {
        field: "mods.json actor entry",
        value: excerpt(&canon::encode(value)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIFE_1: &str = r#"{"flags":0,"keywordFlags":0,"name":"Life","type":"BASE","value":1}"#;
    const LIFE_2: &str = r#"{"flags":0,"keywordFlags":0,"name":"Life","type":"BASE","value":2}"#;

    fn actor(layers: &[&str]) -> CanonValue {
        let layers: Vec<String> = layers
            .iter()
            .map(|mods| format!(r#"{{"mods":{mods}}}"#))
            .collect();
        let json = format!(r#"{{"layers":[{}]}}"#, layers.join(","));
        canon::decode(json.as_bytes()).unwrap()
    }

    fn life(mods: &[&str]) -> String {
        format!(r#"{{"Life":[{}]}}"#, mods.join(","))
    }

    #[test]
    fn compare_identical_entries_finds_nothing() {
        let entry = actor(&[&life(&[LIFE_1, LIFE_2])]);
        assert_eq!(compare(&entry, &entry).unwrap(), []);
        let empty = actor(&[r#"{"$t":"empty"}"#]);
        assert_eq!(compare(&empty, &empty).unwrap(), []);
    }

    #[test]
    fn compare_names_a_list_in_another_order_or_on_one_side() {
        let golden = actor(&[&life(&[LIFE_1, LIFE_2])]);
        let reordered = actor(&[&life(&[LIFE_2, LIFE_1])]);
        let missing = actor(&[r#"{"$t":"empty"}"#]);
        let life_differs = vec![Difference::Name {
            layer: 0,
            name: "Life".into(),
        }];
        assert_eq!(compare(&golden, &reordered).unwrap(), life_differs);
        assert_eq!(compare(&golden, &missing).unwrap(), life_differs);
        assert_eq!(compare(&missing, &golden).unwrap(), life_differs);
    }

    #[test]
    fn compare_counts_layers_first() {
        let one = actor(&[&life(&[LIFE_1])]);
        let two = actor(&[&life(&[LIFE_1]), &life(&[LIFE_1])]);
        assert_eq!(
            compare(&one, &two).unwrap(),
            [Difference::LayerCount {
                golden: 1,
                engine: 2
            }]
        );
    }

    #[test]
    fn compare_rejects_what_is_not_an_actor_entry() {
        let good = actor(&[&life(&[LIFE_1])]);
        let bad = [
            r#"{"mods":{"$t":"empty"}}"#,
            r#"{"layers":[{"mods":{"Life":1}}]}"#,
            r#"{"layers":[1]}"#,
        ];
        for bad in bad.map(|json| canon::decode(json.as_bytes()).unwrap()) {
            assert!(
                matches!(compare(&good, &bad), Err(Error::Invalid { .. })),
                "{bad:?}"
            );
            assert!(matches!(compare(&bad, &good), Err(Error::Invalid { .. })));
        }
    }
}
