//! The config tab of a new build: the mods and values every build starts from.

use std::collections::BTreeMap;

use tc_core::canon::{CanonKey, CanonValue};
use tc_core::model::Modifier;

use crate::error::RecordProblem;
use crate::read::{At, Problem};

/// The typed paths, with `*` for any one key, at which [`ConfigDefaults`] reads mods from its
/// record. Datagen round-trips the mods at these paths, as it does the node mods.
pub const CONFIG_DEFAULTS_MOD_PATHS: [&str; 2] = ["/player/*", "/enemy/*"];

/// The config tab of a new build, as PoB's `ConfigTab:BuildModList` leaves it with no input
/// changed (design note 0003 §5.3).
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct ConfigDefaults {
    /// The enemy level the tab sets, PoB's `configTab.enemyLevel`.
    pub enemy_level: u32,
    /// The player's config mods, in PoB's insertion order.
    pub player: Box<[Modifier]>,
    /// The enemy's config mods, in PoB's insertion order.
    pub enemy: Box<[Modifier]>,
    /// The inputs a new config set holds: the options' default states, which a saved build
    /// omits.
    pub inputs: BTreeMap<Box<str>, ConfigInput>,
    /// The numeric placeholders of a new config set.
    pub placeholders: BTreeMap<Box<str>, f64>,
}

/// A config input value.
#[derive(Clone, Debug, PartialEq)]
pub enum ConfigInput {
    /// A number.
    Number(f64),
    /// A string.
    Text(Box<str>),
    /// A boolean.
    Boolean(bool),
}

impl ConfigDefaults {
    /// Reads the config defaults record.
    pub(crate) fn read(at: &At<'_>) -> Result<Self, Problem> {
        Ok(Self {
            enemy_level: at.field("enemyLevel")?.u32()?,
            player: at.field("player")?.list(At::modifier)?,
            enemy: at.field("enemy")?.list(At::modifier)?,
            inputs: named(&at.field("inputs")?, ConfigInput::read)?,
            placeholders: named(&at.field("placeholders")?, |value| match value.value() {
                CanonValue::Number(n) => Ok(*n),
                _ => value.fail(RecordProblem::WrongType),
            })?,
        })
    }
}

impl ConfigInput {
    /// Reads a number, a string or a boolean.
    pub(crate) fn read(at: &At<'_>) -> Result<Self, Problem> {
        match at.value() {
            CanonValue::Number(n) => Ok(Self::Number(*n)),
            CanonValue::Str(text) => Ok(Self::Text(text.as_str().into())),
            CanonValue::Bool(flag) => Ok(Self::Boolean(*flag)),
            _ => at.fail(RecordProblem::WrongType),
        }
    }
}

/// The entries of a table keyed by name, each read by `read`.
fn named<T>(
    at: &At<'_>,
    read: impl Fn(&At<'_>) -> Result<T, Problem>,
) -> Result<BTreeMap<Box<str>, T>, Problem> {
    at.entries()?
        .iter()
        .map(|(key, value)| match key {
            CanonKey::Str(name) => Ok((name.as_str().into(), read(value)?)),
            CanonKey::Int(_) => value.fail(RecordProblem::WrongType),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use tc_core::canon;

    use super::*;

    const RECORD: &str = r#"{"enemy":[{"flags":0,"keywordFlags":0,"name":"Life","type":"BASE","value":1}],"enemyLevel":82,"inputs":{"a":true,"b":"None","c":10},"placeholders":{"enemyLevel":82},"player":{"$t":"empty"}}"#;

    fn read(text: &str) -> Result<ConfigDefaults, Problem> {
        ConfigDefaults::read(&At::root(&canon::decode(text.as_bytes()).unwrap()))
    }

    #[test]
    fn read_gives_every_field() {
        let defaults = read(RECORD).unwrap();
        assert_eq!(defaults.enemy_level, 82);
        assert!(defaults.player.is_empty());
        assert_eq!(defaults.enemy.len(), 1);
        let inputs: Vec<_> = defaults.inputs.into_iter().collect();
        assert_eq!(
            inputs,
            [
                ("a".into(), ConfigInput::Boolean(true)),
                ("b".into(), ConfigInput::Text("None".into())),
                ("c".into(), ConfigInput::Number(10.0)),
            ]
        );
        assert_eq!(defaults.placeholders.get("enemyLevel"), Some(&82.0));
    }

    #[test]
    fn read_rejects_a_non_numeric_placeholder_and_a_table_input() {
        let text = RECORD.replace(r#"{"enemyLevel":82}"#, r#"{"enemyLevel":"82"}"#);
        assert!(read(&text).is_err());
        let text = RECORD.replace(r#""c":10"#, r#""c":{"d":1}"#);
        assert!(read(&text).is_err());
    }
}
