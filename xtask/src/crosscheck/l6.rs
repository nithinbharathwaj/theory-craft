//! L6 variants (docs/design/crosscheck.md §12): an L4 base plus a seeded op list, applied by both
//! engines. This module holds the op lists' JSON form, `l6-ops.v1`, which the live oracle takes.

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tc_build::{ConfigValue, Level, NodeId, Op};

/// One op of `l6-ops.v1`.
#[derive(Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum OpRecord {
    Alloc { node_id: u32 },
    Dealloc { node_id: u32 },
    AddMod { line: String },
    SetConfig { key: String, value: ConfigRecord },
    SetLevel { level: u8 },
    RemoveItem { slot: String },
}

/// A config value as JSON holds it.
#[derive(Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
enum ConfigRecord {
    Boolean(bool),
    Number(f64),
    Text(String),
}

/// Reads an `l6-ops.v1` list.
pub fn ops_from_json(doc: &Value) -> Result<Vec<Op>> {
    let records: Vec<OpRecord> =
        serde_json::from_value(doc.clone()).context("reading an l6-ops.v1 list")?;
    records.into_iter().map(op).collect()
}

/// Writes `ops` as an `l6-ops.v1` list.
pub fn ops_to_json(ops: &[Op]) -> Result<Value> {
    let records = ops.iter().map(record).collect::<Result<Vec<_>>>()?;
    Ok(serde_json::to_value(records)?)
}

fn op(record: OpRecord) -> Result<Op> {
    Ok(match record {
        OpRecord::Alloc { node_id } => Op::Alloc(NodeId(node_id)),
        OpRecord::Dealloc { node_id } => Op::Dealloc(NodeId(node_id)),
        OpRecord::AddMod { line } => Op::AddMod(line),
        OpRecord::SetConfig { key, value } => Op::SetConfig {
            key,
            value: match value {
                ConfigRecord::Boolean(b) => ConfigValue::Boolean(b),
                ConfigRecord::Number(n) => ConfigValue::Number(n),
                ConfigRecord::Text(text) => ConfigValue::Text(text),
            },
        },
        OpRecord::SetLevel { level } => Op::SetLevel(
            Level::new(level).with_context(|| format!("level {level} is not 1 to 100"))?,
        ),
        OpRecord::RemoveItem { slot } => Op::RemoveItem(slot),
    })
}

fn record(op: &Op) -> Result<OpRecord> {
    Ok(match op {
        Op::Alloc(node) => OpRecord::Alloc { node_id: node.0 },
        Op::Dealloc(node) => OpRecord::Dealloc { node_id: node.0 },
        Op::AddMod(line) => OpRecord::AddMod { line: line.clone() },
        Op::SetConfig { key, value } => OpRecord::SetConfig {
            key: key.clone(),
            value: match value {
                ConfigValue::Boolean(b) => ConfigRecord::Boolean(*b),
                ConfigValue::Number(n) => ConfigRecord::Number(*n),
                ConfigValue::Text(text) => ConfigRecord::Text(text.clone()),
            },
        },
        Op::SetLevel(level) => OpRecord::SetLevel { level: level.get() },
        Op::RemoveItem(slot) => OpRecord::RemoveItem { slot: slot.clone() },
        other => bail!("{other:?} has no l6-ops.v1 form"),
    })
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use serde_json::json;

    use super::*;
    use crate::schema::Schema;

    fn schema() -> Schema {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        Schema::load(&root, "l6-ops.v1").unwrap()
    }

    /// The example of docs/design/crosscheck.md §12.1.
    fn example() -> Value {
        json!([{"op": "alloc", "node_id": 123}, {"op": "dealloc", "node_id": 456},
               {"op": "add_mod", "line": "+20 to Strength"},
               {"op": "set_config", "key": "enemyIsBoss", "value": "Pinnacle"},
               {"op": "set_level", "level": 72}, {"op": "remove_item", "slot": "Helmet"}])
    }

    #[test]
    fn ops_round_trip_through_json_that_satisfies_the_schema() {
        let ops = ops_from_json(&example()).unwrap();
        assert_eq!(ops.len(), 6);
        assert_eq!(ops[4], Op::SetLevel(Level::new(72).unwrap()));
        let mut all = ops.clone();
        for value in [ConfigValue::Boolean(true), ConfigValue::Number(1.5)] {
            all.push(Op::SetConfig {
                key: "k".into(),
                value,
            });
        }
        let doc = ops_to_json(&all).unwrap();
        schema().validate(&doc).unwrap();
        assert_eq!(ops_from_json(&doc).unwrap(), all);
        assert_eq!(ops_to_json(&ops).unwrap(), example());
    }

    #[test]
    fn malformed_ops_are_rejected_by_the_reader_and_the_schema() {
        let schema = schema();
        for bad in [
            json!([{"op": "alloc"}]),
            json!([{"op": "alloc", "node_id": -1}]),
            json!([{"op": "alloc", "node_id": 1, "extra": 1}]),
            json!([{"op": "set_level", "level": 0}]),
            json!([{"op": "set_level", "level": 101}]),
            json!([{"op": "set_config", "key": "k", "value": [1]}]),
            json!([{"op": "jump"}]),
            json!({"op": "alloc", "node_id": 1}),
        ] {
            assert!(ops_from_json(&bad).is_err(), "{bad}");
            assert!(schema.validate(&bad).is_err(), "{bad}");
        }
        for bad in [
            json!([{"op": "add_mod", "line": " "}]),
            json!([{"op": "add_mod", "line": "a\nb"}]),
            json!([{"op": "set_config", "key": "customMods", "value": "x"}]),
        ] {
            assert!(schema.validate(&bad).is_err(), "{bad}");
        }
    }
}
