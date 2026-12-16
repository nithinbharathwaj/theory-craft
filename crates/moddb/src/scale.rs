//! Rounding precisions and `ScaleAddMod`'s scaling of a mod's value.

// Behaviour reference: Classes/ModStore.lua ModStoreClass:ScaleAddMod; Modules/Common.lua round,
// roundSymmetric; Modules/Data.lua data.highPrecisionMods, data.defaultHighPrecision @ 0ed218c5

use tc_core::canon::{CanonKey, CanonValue};
use tc_core::model::{LuaTable, ModKind, ModName, ModValue, Modifier, TableKey};

use crate::store::Map;
use crate::value::{arithmetic, lua_eq, truthy};
use crate::{Error, Operation};

/// The largest digit count whose power of ten is an exact `f64`.
const MAX_DIGITS: u8 = 22;

/// The decimal digits PoB keeps when it rounds a mod's value: per mod name and type, and a
/// default for fractional values. This is game data (`data.highPrecisionMods`).
#[derive(Clone, Debug, Default)]
pub struct Precision {
    digits: Map<ModName, Vec<(ModKind, u8)>>,
    default_digits: u8,
}

impl Precision {
    /// A table with no per-mod precision, and `default_digits` for fractional scaled values.
    ///
    /// # Errors
    ///
    /// [`Error::Precision`] when `default_digits` is over 22.
    pub fn new(default_digits: u8) -> Result<Self, Error> {
        Ok(Self {
            digits: Map::default(),
            default_digits: checked(default_digits)?,
        })
    }

    /// The precision PoB's data defines: `table` is the canon form of
    /// `{defaultHighPrecision = n, highPrecisionMods = {[name] = {[type] = digits}}}`, as
    /// `tc_data::GameData::high_precision_mods` and the data dump hold it.
    ///
    /// # Errors
    ///
    /// [`Error::PrecisionTable`] when `table` is not of that shape, a type is not a mod type or
    /// a digit count is not an integer; [`Error::Precision`] when a digit count is over 22.
    pub fn from_table(table: &CanonValue) -> Result<Self, Error> {
        let default = table_field(table, "defaultHighPrecision").ok_or(Error::PrecisionTable)?;
        let mut precision = Self::new(table_digits(default)?)?;
        for (name, kinds) in named(table_field(table, "highPrecisionMods"))? {
            for (kind, digits) in named(Some(kinds))? {
                let kind = ModKind::from_pob(kind).ok_or(Error::PrecisionTable)?;
                precision.set(ModName::from_pob(name), kind, table_digits(digits)?)?;
            }
        }
        Ok(precision)
    }

    /// Sets the precision of mods named `name` of type `kind`.
    ///
    /// # Errors
    ///
    /// [`Error::Precision`] when `digits` is over 22.
    pub fn set(&mut self, name: ModName, kind: ModKind, digits: u8) -> Result<(), Error> {
        let digits = checked(digits)?;
        let kinds = self.digits.entry(name).or_default();
        kinds.retain(|(set, _)| *set != kind);
        kinds.push((kind, digits));
        Ok(())
    }

    /// The precision of mods named `name` of type `kind`, if they have one.
    pub(crate) fn of(&self, name: &ModName, kind: ModKind) -> Option<u8> {
        let kinds = self.digits.get(name)?;
        kinds
            .iter()
            .find_map(|&(set, digits)| (set == kind).then_some(digits))
    }
}

fn table_field<'v>(table: &'v CanonValue, name: &str) -> Option<&'v CanonValue> {
    match table {
        CanonValue::Object(entries) => entries.get(&CanonKey::Str(name.to_owned())),
        _ => None,
    }
}

/// The entries of a table keyed by strings; none for an absent or empty table.
fn named(table: Option<&CanonValue>) -> Result<Vec<(&str, &CanonValue)>, Error> {
    match table {
        None | Some(CanonValue::Empty) => Ok(Vec::new()),
        Some(CanonValue::Object(entries)) => entries
            .iter()
            .map(|(key, value)| match key {
                CanonKey::Str(name) => Ok((name.as_str(), value)),
                CanonKey::Int(_) => Err(Error::PrecisionTable),
            })
            .collect(),
        Some(_) => Err(Error::PrecisionTable),
    }
}

/// A digit count: an integer from 0 to 255; [`checked`] then bounds it by 22.
fn table_digits(value: &CanonValue) -> Result<u8, Error> {
    let CanonValue::Number(digits) = *value else {
        return Err(Error::PrecisionTable);
    };
    (0..=u8::MAX)
        .find(|&candidate| lua_eq(f64::from(candidate), digits))
        .ok_or(Error::PrecisionTable)
}

fn checked(digits: u8) -> Result<u8, Error> {
    if digits > MAX_DIGITS {
        return Err(Error::Precision { digits });
    }
    Ok(digits)
}

/// `10^digits`, exact because `digits` is at most 22, as PoB's `10 ^ digits` is.
pub(crate) fn power_of_ten(digits: u8) -> f64 {
    (0..digits).fold(1.0, |power, _| power * 10.0)
}

/// PoB's `round(x, 2)`: `floor(x * 100 + 0.5) / 100`.
pub(crate) fn round_to_hundredths(x: f64) -> f64 {
    (x * 100.0 + 0.5).floor() / 100.0
}

/// How `ScaleAddMod` rounds a scaled value that has no precision.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rounding {
    /// PoB's default: round to two decimals, then keep the integer part (`modf`).
    Truncate,
    /// `roundToNearest`: round half away from zero to an integer (`roundSymmetric`).
    Nearest,
}

/// The mod `ScaleAddMod` stores for `modifier` scaled by `scale`.
///
/// A scale of exactly 1, or an `unscalable` tag, keeps the mod. Otherwise the scaled value is
/// the nested mod's (`value.mod`), the entry a value table names by `keyOfScaledMod`, or the
/// mod's own number; any other value is kept.
///
/// # Errors
///
/// [`Error::NotANumber`] or [`Error::ScaledKey`] when a scaled value table does not hold a
/// number at its scaled key.
pub fn scaled(
    mut modifier: Modifier,
    scale: f64,
    rounding: Rounding,
    precision: &Precision,
) -> Result<Modifier, Error> {
    if lua_eq(scale, 1.0) || modifier.tags.iter().any(|tag| tag.unscalable) {
        return Ok(modifier);
    }
    match &mut modifier.value {
        ModValue::Table(table) => {
            if let Some(mut nested) = table.set_nested_mod(None) {
                scale_number(&mut nested, scale, rounding, precision);
                table.set_nested_mod(Some(nested));
            } else {
                scale_keyed_entry(table, scale)?;
            }
        }
        _ => scale_number(&mut modifier, scale, rounding, precision),
    }
    Ok(modifier)
}

/// Scales the entry `value[value.keyOfScaledMod]`, if the key is set: floored for a `level` key,
/// rounded to two decimals otherwise.
fn scale_keyed_entry(table: &mut LuaTable, scale: f64) -> Result<(), Error> {
    let key = match table.get(&field("keyOfScaledMod")) {
        Some(key) if !truthy(key) => return Ok(()),
        None => return Ok(()),
        Some(ModValue::Str(key)) => TableKey::Str(key.clone()),
        Some(_) => return Err(Error::ScaledKey),
    };
    let not_a_number = Error::NotANumber {
        operation: Operation::Scale,
    };
    let current = table.get(&key).ok_or(not_a_number)?;
    let product = arithmetic(current, Operation::Scale)? * scale;
    let is_level =
        matches!(table.get(&field("key")), Some(ModValue::Str(key)) if &**key == "level");
    let scaled = if is_level {
        product.floor()
    } else {
        round_to_hundredths(product)
    };
    table
        .insert(key, ModValue::Number(scaled))
        .map_err(|_| not_a_number)?;
    Ok(())
}

fn field(name: &str) -> TableKey {
    TableKey::Str(name.into())
}

/// Scales a number value. The precision is the mod's own, or the default for a fractional value.
fn scale_number(modifier: &mut Modifier, scale: f64, rounding: Rounding, precision: &Precision) {
    let ModValue::Number(value) = modifier.value else {
        return;
    };
    let fractional = !lua_eq(value.floor(), value);
    let digits = precision
        .of(&modifier.name, modifier.kind)
        .or_else(|| fractional.then_some(precision.default_digits));
    let product = value * scale;
    let scaled = match (digits, rounding) {
        (Some(digits), _) => {
            let power = power_of_ten(digits);
            (value * scale * power).floor() / power
        }
        (None, Rounding::Nearest) if product >= 0.0 => (product + 0.5).floor(),
        (None, Rounding::Nearest) => (product - 0.5).ceil(),
        (None, Rounding::Truncate) => round_to_hundredths(product).trunc(),
    };
    modifier.value = ModValue::Number(scaled);
}

#[cfg(test)]
mod tests {
    use tc_core::canon;

    use super::*;

    fn modifier(json: &str) -> Modifier {
        Modifier::try_from(&canon::decode(json.as_bytes()).unwrap()).unwrap()
    }

    fn base(name: &str, value: &str) -> Modifier {
        modifier(&format!(
            r#"{{"flags":0,"keywordFlags":0,"name":"{name}","type":"BASE","value":{value}}}"#
        ))
    }

    fn precision() -> Precision {
        let mut precision = Precision::new(1).unwrap();
        precision
            .set(ModName::from_pob("CritChance"), ModKind::Base, 2)
            .unwrap();
        precision
    }

    fn table(json: &str) -> Result<Precision, Error> {
        Precision::from_table(&canon::decode(json.as_bytes()).unwrap())
    }

    #[test]
    fn from_table_reads_the_default_and_each_mod_type() {
        let precision = table(
            r#"{"defaultHighPrecision":1,"highPrecisionMods":{"CritChance":{"BASE":2,"MORE":4}}}"#,
        )
        .unwrap();
        assert_eq!(precision.default_digits, 1);
        let crit = ModName::from_pob("CritChance");
        assert_eq!(precision.of(&crit, ModKind::Base), Some(2));
        assert_eq!(precision.of(&crit, ModKind::More), Some(4));
        assert_eq!(precision.of(&crit, ModKind::Inc), None);
    }

    #[test]
    fn from_table_rejects_a_table_of_another_shape() {
        for json in [
            r#"{"highPrecisionMods":{"$t":"empty"}}"#,
            r#"{"defaultHighPrecision":1.5}"#,
            r#"{"defaultHighPrecision":256}"#,
            r#"{"defaultHighPrecision":1,"highPrecisionMods":{"Life":{"SUM":2}}}"#,
            r#"{"defaultHighPrecision":1,"highPrecisionMods":[{"BASE":2}]}"#,
        ] {
            assert!(matches!(table(json), Err(Error::PrecisionTable)), "{json}");
        }
        let over = table(r#"{"defaultHighPrecision":23}"#);
        assert!(matches!(over, Err(Error::Precision { digits: 23 })));
    }

    fn scaled_value(modifier: Modifier, scale: f64, rounding: Rounding) -> ModValue {
        scaled(modifier, scale, rounding, &precision())
            .unwrap()
            .value
    }

    #[test]
    fn scaled_number_follows_pob_rounding_rules() {
        use Rounding::{Nearest, Truncate};
        let cases = [
            (
                "scale of one keeps the value",
                "Life",
                "7.777",
                1.0,
                Truncate,
                7.777,
            ),
            (
                "mod precision floors to its digits",
                "CritChance",
                "8.555",
                0.5,
                Nearest,
                4.27,
            ),
            (
                "fraction floors to default digits",
                "LifeRegen",
                "8.5",
                0.25,
                Truncate,
                2.1,
            ),
            (
                "integer rounds to hundredths, truncates",
                "Life",
                "-7",
                0.5,
                Truncate,
                -3.0,
            ),
            (
                "nearest rounds -3.5 away from zero",
                "Life",
                "-7",
                0.5,
                Nearest,
                -4.0,
            ),
            (
                "nearest rounds 3.5 away from zero",
                "Life",
                "7",
                0.5,
                Nearest,
                4.0,
            ),
        ];
        for (name, stat, value, scale, rounding, want) in cases {
            let got = scaled_value(base(stat, value), scale, rounding);
            assert_eq!(got, ModValue::Number(want), "{name}");
        }
    }

    #[test]
    fn scaled_unscalable_tag_keeps_the_value() {
        let unscalable = modifier(
            r##"{"#1":{"type":"Condition","unscalable":true,"var":"X"},"flags":0,"keywordFlags":0,"name":"Life","type":"BASE","value":7}"##,
        );
        assert_eq!(
            scaled_value(unscalable, 0.5, Rounding::Truncate),
            ModValue::Number(7.0)
        );
    }

    #[test]
    fn scaled_numeral_string_value_is_kept() {
        let numeral = base("Life", r#""100""#);
        assert_eq!(
            scaled_value(numeral, 0.5, Rounding::Truncate),
            ModValue::Str("100".into())
        );
    }

    #[test]
    fn scaled_nested_mod_scales_only_the_nested_value() {
        let outer = modifier(
            r#"{"flags":0,"keywordFlags":0,"name":"ExtraAura","type":"LIST","value":{"mod":{"flags":0,"keywordFlags":0,"name":"Life","type":"BASE","value":9},"x":9}}"#,
        );
        let ModValue::Table(table) = scaled_value(outer, 0.5, Rounding::Truncate) else {
            panic!("value is not a table");
        };
        assert_eq!(table.nested_mod().unwrap().value, ModValue::Number(4.0));
        assert_eq!(table.get(&field("x")), Some(&ModValue::Number(9.0)));
    }

    #[test]
    fn scaled_keyed_entry_floors_levels_and_rounds_others() {
        let keyed = |key: &str| {
            modifier(&format!(
                r#"{{"flags":0,"keywordFlags":0,"name":"GemProperty","type":"LIST","value":{{"key":"{key}","keyOfScaledMod":"value","value":"3.335"}}}}"#
            ))
        };
        for (key, want) in [("level", 1.0), ("quality", 1.67)] {
            let ModValue::Table(table) = scaled_value(keyed(key), 0.5, Rounding::Truncate) else {
                panic!("value is not a table");
            };
            assert_eq!(
                table.get(&field("value")),
                Some(&ModValue::Number(want)),
                "{key}"
            );
        }
    }

    #[test]
    fn scaled_keyed_entry_without_a_number_fails() {
        let cases = [
            (
                "missing entry",
                r#"{"keyOfScaledMod":"value"}"#,
                Error::NotANumber {
                    operation: Operation::Scale,
                },
            ),
            (
                "boolean entry",
                r#"{"keyOfScaledMod":"value","value":true}"#,
                Error::NotANumber {
                    operation: Operation::Scale,
                },
            ),
            (
                "numeric key",
                r##"{"keyOfScaledMod":1,"#1":2}"##,
                Error::ScaledKey,
            ),
        ];
        for (name, value, want) in cases {
            let keyed = modifier(&format!(
                r#"{{"flags":0,"keywordFlags":0,"name":"GemProperty","type":"LIST","value":{value}}}"#
            ));
            let got = scaled(keyed, 0.5, Rounding::Truncate, &precision());
            assert_eq!(got, Err(want), "{name}");
        }
    }

    #[test]
    fn precision_over_twenty_two_digits_is_rejected() {
        assert_eq!(
            Precision::new(23).unwrap_err(),
            Error::Precision { digits: 23 }
        );
        assert_eq!(power_of_ten(22), 1e22);
    }
}
