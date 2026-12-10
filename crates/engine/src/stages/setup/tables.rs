//! PoB's `data.*` tables and global enums, read from the game data by their PoB keys.

use tc_core::canon::{CanonKey, CanonValue};
use tc_data::GameData;

use crate::CalcError;

/// PoB's `data.characterConstants`.
pub(super) const CHARACTER: &str = "characterConstants";
/// PoB's `data.gameConstants`.
pub(super) const GAME: &str = "gameConstants";

/// The game data's constant tables (`constants.json`) and enums (`enums.json`).
#[derive(Clone, Copy, Debug)]
pub(super) struct Tables<'d> {
    constants: &'d CanonValue,
    enums: &'d CanonValue,
}

impl<'d> Tables<'d> {
    pub(super) fn new(data: &'d GameData) -> Self {
        Self {
            constants: data.constants(),
            enums: data.enums(),
        }
    }

    /// `table[key]`, a number: `data.<table>[key]`, or a global enum such as `SkillType`.
    ///
    /// # Errors
    ///
    /// [`CalcError::MissingData`] when the data has no such number.
    pub(super) fn constant(self, table: &'static str, key: &'static str) -> Result<f64, CalcError> {
        number(field(self.table(table), key)).ok_or(CalcError::MissingData { table, key })
    }

    /// `data.<table>[index]`, a number in a list indexed from 1.
    ///
    /// # Errors
    ///
    /// [`CalcError::MissingData`] when the list has no number at `index`.
    pub(super) fn entry(self, table: &'static str, index: u32) -> Result<f64, CalcError> {
        let entry = match self.table(table) {
            Some(CanonValue::Array(list)) => usize::try_from(index)
                .ok()
                .and_then(|index| index.checked_sub(1))
                .and_then(|index| list.get(index)),
            _ => None,
        };
        number(entry).ok_or(CalcError::MissingData {
            table,
            key: "[index]",
        })
    }

    fn table(self, table: &str) -> Option<&'d CanonValue> {
        let root = match table {
            "KeywordFlag" | "ModFlag" | "SkillType" => self.enums,
            _ => self.constants,
        };
        field(Some(root), table)
    }
}

fn field<'v>(value: Option<&'v CanonValue>, key: &str) -> Option<&'v CanonValue> {
    match value? {
        CanonValue::Object(fields) => fields.get(&CanonKey::Str(key.to_owned())),
        _ => None,
    }
}

fn number(value: Option<&CanonValue>) -> Option<f64> {
    match value? {
        CanonValue::Number(number) => Some(*number),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use tc_core::canon;

    use super::*;

    fn decode(json: &str) -> CanonValue {
        canon::decode(json.as_bytes()).unwrap()
    }

    #[test]
    fn constant_reads_a_number_by_table_and_key_or_reports_it_missing() {
        let constants = decode(r#"{"misc":{"a":2,"text":"x"},"list":[5,6]}"#);
        let enums = decode(r#"{"SkillType":{"Slam":93}}"#);
        let tables = Tables {
            constants: &constants,
            enums: &enums,
        };
        assert_eq!(tables.constant("misc", "a").unwrap(), 2.0);
        assert_eq!(tables.constant("SkillType", "Slam").unwrap(), 93.0);
        assert_eq!(tables.entry("list", 2).unwrap(), 6.0);
        for (table, key) in [
            ("misc", "b"),
            ("misc", "text"),
            ("other", "a"),
            ("misc", "SkillType"),
        ] {
            assert!(
                matches!(tables.constant(table, key), Err(CalcError::MissingData { table: t, key: k }) if t == table && k == key),
                "{table}.{key}"
            );
        }
        for index in [0, 3] {
            assert!(matches!(
                tables.entry("list", index),
                Err(CalcError::MissingData { .. })
            ));
        }
    }
}
