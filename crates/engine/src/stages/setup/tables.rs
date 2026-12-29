//! PoB's `data.*` tables and global enums, read from the game data by their PoB keys.

use tc_core::calc::damage::{DamageType, DamageTypeMap};
use tc_core::canon::{CanonKey, CanonValue, IntKey};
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
pub(crate) struct Tables<'d> {
    constants: &'d CanonValue,
    enums: &'d CanonValue,
    tree: &'d CanonValue,
}

impl<'d> Tables<'d> {
    pub(crate) fn new(data: &'d GameData) -> Self {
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
    pub(crate) fn constant(self, table: &'static str, key: &'static str) -> Result<f64, CalcError> {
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
    pub(in crate::stages) fn optional_constant(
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
    pub(in crate::stages) fn entry(
        self,
        table: &'static str,
        index: u32,
    ) -> Result<f64, CalcError> {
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

    /// `data.<table>[index]` as [`Self::entry`] reads it, or `None` when the list has no entry
    /// at `index`.
    ///
    /// # Errors
    ///
    /// [`CalcError::MissingData`] when there is no such list, or the entry is not a number.
    pub(in crate::stages) fn optional_entry(
        self,
        table: &'static str,
        index: u32,
    ) -> Result<Option<f64>, CalcError> {
        let missing = CalcError::MissingData {
            table,
            key: "[index]",
        };
        let Some(CanonValue::Array(list)) = self.table(table) else {
            return Err(missing);
        };
        let entry = usize::try_from(index)
            .ok()
            .and_then(|index| index.checked_sub(1))
            .and_then(|index| list.get(index));
        entry
            .map(|value| number(Some(value)).ok_or(missing))
            .transpose()
    }

    /// `data.<table>[key]`, a number in a table keyed by integers such as `totemLifeMult`.
    ///
    /// # Errors
    ///
    /// [`CalcError::MissingData`] when the table has no number at `key`.
    pub(in crate::stages) fn keyed_entry(
        self,
        table: &'static str,
        key: u32,
    ) -> Result<f64, CalcError> {
        let key_of = IntKey::try_from(i64::from(key)).ok().map(CanonKey::Int);
        let entry = match (self.table(table), key_of) {
            (Some(CanonValue::Object(fields)), Some(key)) => fields.get(&key),
            _ => None,
        };
        number(entry).ok_or(CalcError::MissingData {
            table,
            key: "[key]",
        })
    }

    /// The damage types of `data.<table>[name]`, a table of PoB's `defaultAilmentDamageTypes`
    /// or `buildupTypes` shape: the types in its `ScalesFrom` set, and its `DamageType`, if any.
    ///
    /// # Errors
    ///
    /// [`CalcError::MissingData`] when there is no such entry, or its `ScalesFrom` is not a set
    /// of `true`s or its `DamageType` is not a damage type.
    pub(in crate::stages) fn damage_types(
        self,
        table: &'static str,
        name: &'static str,
    ) -> Result<(DamageTypeMap<bool>, Option<DamageType>), CalcError> {
        let missing = || CalcError::MissingData { table, key: name };
        let entry = field(self.table(table), name).ok_or_else(missing)?;
        let kind = |text: &str| DamageType::ALL.into_iter().find(|kind| kind.name() == text);
        let mut scales_from = DamageTypeMap::from_fn(|_| false);
        match field(Some(entry), "ScalesFrom") {
            Some(CanonValue::Empty) => {}
            Some(CanonValue::Object(set)) => {
                for (key, value) in set {
                    let (CanonKey::Str(key), CanonValue::Bool(true)) = (key, value) else {
                        return Err(missing());
                    };
                    scales_from[kind(key).ok_or_else(missing)?] = true;
                }
            }
            _ => return Err(missing()),
        }
        let damage_type = match field(Some(entry), "DamageType") {
            None => None,
            Some(CanonValue::Str(text)) => Some(kind(text).ok_or_else(missing)?),
            Some(_) => return Err(missing()),
        };
        Ok((scales_from, damage_type))
    }

    /// `data.<table>[name][key]`, a number in a table of tables such as
    /// `nonDamagingAilment`.
    ///
    /// # Errors
    ///
    /// [`CalcError::MissingData`] when there is no such number.
    pub(in crate::stages) fn member(
        self,
        table: &'static str,
        name: &'static str,
        key: &'static str,
    ) -> Result<f64, CalcError> {
        number(field(field(self.table(table), name), key))
            .ok_or(CalcError::MissingData { table, key: name })
    }

    /// `data.<table>[name][key]`, a damage type's name, or `None` when the table has no entry
    /// `name` or the entry no `key`.
    ///
    /// # Errors
    ///
    /// [`CalcError::MissingData`] when there is no such table, or the value is not a damage
    /// type's name.
    pub(in crate::stages) fn member_type(
        self,
        table: &'static str,
        name: &'static str,
        key: &'static str,
    ) -> Result<Option<DamageType>, CalcError> {
        let missing = || CalcError::MissingData { table, key: name };
        let entries = self.table(table).ok_or_else(missing)?;
        match field(field(Some(entries), name), key) {
            None => Ok(None),
            Some(CanonValue::Str(text)) => DamageType::ALL
                .into_iter()
                .find(|kind| kind.name() == &**text)
                .map(Some)
                .ok_or_else(missing),
            Some(_) => Err(missing()),
        }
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
    fn damage_types_read_a_scales_from_set_and_an_optional_damage_type() {
        let constants = decode(
            r#"{"types":{"Ignite":{"ScalesFrom":{"Fire":true},"DamageType":"Fire"},
            "Pin":{"ScalesFrom":{"$t":"empty"}},"Bad":{"ScalesFrom":{"Wind":true}}}}"#,
        );
        let tables = Tables {
            constants: &constants,
            enums: &constants,
            tree: &constants,
        };
        let (scales, kind) = tables.damage_types("types", "Ignite").unwrap();
        let scaling: Vec<_> = DamageType::ALL.into_iter().filter(|k| scales[*k]).collect();
        assert_eq!(
            (scaling, kind),
            (vec![DamageType::Fire], Some(DamageType::Fire))
        );
        let (scales, kind) = tables.damage_types("types", "Pin").unwrap();
        assert_eq!((scales, kind), (DamageTypeMap::from_fn(|_| false), None));
        for name in ["Bad", "Absent"] {
            let result = tables.damage_types("types", name);
            assert!(
                matches!(result, Err(CalcError::MissingData { .. })),
                "{name}"
            );
        }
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

    /// The tables with `constants` as each of their roots.
    fn ailments(constants: &CanonValue) -> Tables<'_> {
        Tables {
            constants,
            enums: constants,
            tree: constants,
        }
    }

    const AILMENTS: &str = r#"{"ailments":{"Chill":{"duration":2,"associatedType":"Cold"},
        "Bad":{"associatedType":"Wind","duration":"x"}}}"#;

    #[test]
    fn member_type_reads_the_damage_type_of_a_named_entry_or_none() {
        let constants = decode(AILMENTS);
        let tables = ailments(&constants);
        let kind = |name, key| tables.member_type("ailments", name, key);
        assert_eq!(
            kind("Chill", "associatedType").unwrap(),
            Some(DamageType::Cold)
        );
        assert_eq!(kind("Chill", "other").unwrap(), None);
        assert_eq!(kind("Absent", "associatedType").unwrap(), None);
        for result in [
            kind("Bad", "associatedType"),
            kind("Chill", "duration"),
            tables.member_type("other", "Chill", "associatedType"),
        ] {
            assert!(matches!(result, Err(CalcError::MissingData { .. })));
        }
    }

    #[test]
    fn member_reads_a_number_of_a_named_entry() {
        let constants = decode(AILMENTS);
        let tables = ailments(&constants);
        assert_eq!(tables.member("ailments", "Chill", "duration").unwrap(), 2.0);
        for (name, key) in [
            ("Bad", "duration"),
            ("Chill", "max"),
            ("Absent", "duration"),
        ] {
            assert!(
                matches!(
                    tables.member("ailments", name, key),
                    Err(CalcError::MissingData { .. })
                ),
                "{name}.{key}"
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
