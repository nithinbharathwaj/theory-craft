//! PoB's `data.*` tables and global enums, read from the game data by their PoB keys.

use tc_core::canon::{CanonKey, CanonValue};
use tc_data::GameData;

use crate::CalcError;

/// PoB's `data.characterConstants`.
pub(in crate::stages) const CHARACTER: &str = "characterConstants";
/// PoB's `data.gameConstants`.
pub(super) const GAME: &str = "gameConstants";

/// The tree's class constants, PoB's `tree.constants.classes`.
pub(super) const TREE_CLASSES: &str = "classes";

/// The game data's constant tables (`constants.json`), enums (`enums.json`) and tree constants.
#[derive(Clone, Copy, Debug)]
pub(in crate::stages) struct Tables<'d> {
    constants: &'d CanonValue,
    enums: &'d CanonValue,
    tree: &'d CanonValue,
}

impl<'d> Tables<'d> {
    pub(in crate::stages) fn new(data: &'d GameData) -> Self {
        Self {
            constants: data.constants(),
            enums: data.enums(),
            tree: data.tree(),
        }
    }

    /// `table[key]`, a number: `data.<table>[key]`, a global enum such as `SkillType`, or
    /// `tree.constants.classes[key]`.
    ///
    /// # Errors
    ///
    /// [`CalcError::MissingData`] when the data has no such number.
    pub(in crate::stages) fn constant(
        self,
        table: &'static str,
        key: &'static str,
    ) -> Result<f64, CalcError> {
        number(field(self.table(table), key)).ok_or(CalcError::MissingData { table, key })
    }

    /// `data[key]`, a number outside any table.
    ///
    /// # Errors
    ///
    /// [`CalcError::MissingData`] when the data has no such number.
    pub(in crate::stages) fn scalar(self, key: &'static str) -> Result<f64, CalcError> {
        number(field(Some(self.constants), key))
            .ok_or(CalcError::MissingData { table: "data", key })
    }

    /// `table[key]` as [`Self::constant`] reads it, or `None` when the table has no `key`.
    ///
    /// # Errors
    ///
    /// [`CalcError::MissingData`] when there is no such table, or `key` holds no number.
    pub(super) fn optional_constant(
        self,
        table: &'static str,
        key: &'static str,
    ) -> Result<Option<f64>, CalcError> {
        let missing = CalcError::MissingData { table, key };
        let Some(CanonValue::Object(fields)) = self.table(table) else {
            return Err(missing);
        };
        fields
            .get(&CanonKey::Str(key.to_owned()))
            .map(|value| number(Some(value)).ok_or(missing))
            .transpose()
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

    /// `data.<table>[index]` as [`Self::entry`] reads it, or `None` where Lua reads nil: an
    /// index that is not an integer from 1 to the list's length.
    ///
    /// # Errors
    ///
    /// [`CalcError::MissingData`] when there is no such list, or the entry is not a number.
    pub(super) fn optional_entry(
        self,
        table: &'static str,
        index: f64,
    ) -> Result<Option<f64>, CalcError> {
        let missing = CalcError::MissingData {
            table,
            key: "[index]",
        };
        let Some(CanonValue::Array(list)) = self.table(table) else {
            return Err(missing);
        };
        let at = (1..=list.len())
            .find(|&n| u32::try_from(n).is_ok_and(|n| f64::from(n).total_cmp(&index).is_eq()));
        at.and_then(|n| list.get(n - 1))
            .map(|value| number(Some(value)).ok_or(missing))
            .transpose()
    }

    fn table(self, table: &str) -> Option<&'d CanonValue> {
        let root = match table {
            "KeywordFlag" | "ModFlag" | "SkillType" => Some(self.enums),
            TREE_CLASSES => field(Some(self.tree), "constants"),
            _ => Some(self.constants),
        };
        field(root, table)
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
        let tree = decode(r#"{"constants":{"classes":{"DexClass":2}}}"#);
        let tables = Tables {
            constants: &constants,
            enums: &enums,
            tree: &tree,
        };
        assert_eq!(tables.constant("misc", "a").unwrap(), 2.0);
        assert_eq!(tables.constant("SkillType", "Slam").unwrap(), 93.0);
        assert_eq!(tables.constant(TREE_CLASSES, "DexClass").unwrap(), 2.0);
        assert_eq!(tables.entry("list", 2).unwrap(), 6.0);
        for (table, key) in [
            ("misc", "b"),
            ("misc", "text"),
            ("other", "a"),
            ("misc", "SkillType"),
            (TREE_CLASSES, "StrClass"),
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

    #[test]
    fn optional_constant_is_none_only_when_the_table_lacks_the_key() {
        let constants = decode(r#"{"misc":{"a":2,"text":"x"},"list":[5,6]}"#);
        let unused = decode(r#"{"x":1}"#);
        let tables = Tables {
            constants: &constants,
            enums: &unused,
            tree: &unused,
        };
        assert_eq!(tables.optional_constant("misc", "a").unwrap(), Some(2.0));
        assert_eq!(tables.optional_constant("misc", "b").unwrap(), None);
        for (table, key) in [("misc", "text"), ("other", "a"), ("list", "a")] {
            assert!(
                matches!(tables.optional_constant(table, key), Err(CalcError::MissingData { table: t, key: k }) if t == table && k == key),
                "{table}.{key}"
            );
        }
    }

    #[test]
    fn scalar_reads_a_top_level_number_only() {
        let constants = decode(r#"{"perReroll":-50,"misc":{"a":2}}"#);
        let unused = decode(r#"{"x":1}"#);
        let tables = Tables {
            constants: &constants,
            enums: &unused,
            tree: &unused,
        };
        assert_eq!(tables.scalar("perReroll").unwrap(), -50.0);
        for key in ["misc", "a"] {
            assert!(
                matches!(tables.scalar(key), Err(CalcError::MissingData { table: "data", key: k }) if k == key),
                "{key}"
            );
        }
    }
}
