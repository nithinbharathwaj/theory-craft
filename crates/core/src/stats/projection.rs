//! Projects typed outputs to PoB's output table (`docs/design/crosscheck.md` §3.4, §5.1).
//!
//! PoB's key strings appear only in the generated tables this module reads.

use std::collections::BTreeMap;

use super::{Hand, HandStat, OutStat, SkillDpsEntry, ValueKind};
use crate::Error;
use crate::canon::{CanonKey, CanonValue};

/// The value of a scalar stat.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum OutValue {
    /// A Lua number.
    Number(f64),
    /// A Lua boolean.
    Bool(bool),
}

impl OutValue {
    /// The Lua type of the value.
    #[must_use]
    pub const fn kind(self) -> ValueKind {
        match self {
            Self::Number(_) => ValueKind::Number,
            Self::Bool(_) => ValueKind::Bool,
        }
    }

    fn to_canon(self) -> CanonValue {
        match self {
            Self::Number(value) => CanonValue::Number(value),
            Self::Bool(value) => CanonValue::Bool(value),
        }
    }
}

/// One actor's typed output, projected to PoB's output table.
///
/// A stat that is never set is absent, which differs from `0`. A hand table can exist without
/// stats, as PoB's `OffHand = {}` does, and an empty `SkillDPS` list is PoB's empty table.
///
/// ```
/// use tc_core::canon;
/// use tc_core::stats::{OutStat, OutValue, Projection, SkillDpsEntry};
///
/// let mut output = Projection::default();
/// output.set(OutStat::Life, OutValue::Number(1234.0))?;
/// output.set(OutStat::LifeHasOverride, OutValue::Bool(false))?;
/// output.set_skill_dps(vec![SkillDpsEntry {
///     name: "Fireball".into(),
///     dps: 812.5,
///     count: 1.0,
///     trigger: None,
///     skill_part: None,
///     source: None,
/// }]);
/// assert_eq!(
///     canon::encode_flat(&output.to_canon())?,
///     r#"{"/Life":1234,"/LifeHasOverride":false,"/SkillDPS/#1/count":1,"/SkillDPS/#1/dps":812.5,"/SkillDPS/#1/name":"Fireball"}"#,
/// );
/// # Ok::<(), tc_core::Error>(())
/// ```
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Projection {
    stats: BTreeMap<OutStat, OutValue>,
    hands: BTreeMap<Hand, BTreeMap<HandStat, OutValue>>,
    skill_dps: Option<Vec<SkillDpsEntry>>,
}

impl Projection {
    /// Sets the scalar `stat`.
    ///
    /// # Errors
    ///
    /// [`Error::OutputKind`] when `value` is not of the stat's Lua type.
    pub fn set(&mut self, stat: OutStat, value: OutValue) -> Result<(), Error> {
        check_kind(stat.pob_name(), stat.kind(), value)?;
        self.stats.insert(stat, value);
        Ok(())
    }

    /// Adds the table of `hand`, empty until a stat is set in it.
    pub fn add_hand(&mut self, hand: Hand) {
        self.hands.entry(hand).or_default();
    }

    /// Sets `stat` in the table of `hand`, adding the table if needed.
    ///
    /// # Errors
    ///
    /// [`Error::OutputKind`] when `value` is not of the stat's Lua type.
    pub fn set_hand(&mut self, hand: Hand, stat: HandStat, value: OutValue) -> Result<(), Error> {
        check_kind(stat.pob_name(), stat.kind(), value)?;
        self.hands.entry(hand).or_default().insert(stat, value);
        Ok(())
    }

    /// Sets the `SkillDPS` list, whose entries are in PoB's insertion order.
    pub fn set_skill_dps(&mut self, entries: Vec<SkillDpsEntry>) {
        self.skill_dps = Some(entries);
    }

    /// PoB's output table in the nested canon form; [`crate::canon::encode_flat`] writes it as
    /// the typed paths of `golden.json`. With nothing set, it is the empty table.
    #[must_use]
    pub fn to_canon(&self) -> CanonValue {
        let stats = self
            .stats
            .iter()
            .map(|(stat, value)| (stat.pob_name(), value.to_canon()));
        let hands = self.hands.iter().map(|(hand, stats)| {
            let table = stats
                .iter()
                .map(|(stat, value)| (stat.pob_name(), value.to_canon()));
            (hand.pob_name(), table_of(table))
        });
        let skill_dps = self.skill_dps.iter().map(|entries| {
            let entries: Vec<CanonValue> = entries.iter().map(SkillDpsEntry::to_canon).collect();
            let list = if entries.is_empty() {
                CanonValue::Empty
            } else {
                CanonValue::Array(entries)
            };
            (SkillDpsEntry::POB_KEY, list)
        });
        table_of(stats.chain(hands).chain(skill_dps))
    }
}

/// The table of `entries`: an object, or the empty table.
fn table_of<'a>(entries: impl Iterator<Item = (&'a str, CanonValue)>) -> CanonValue {
    let table: BTreeMap<CanonKey, CanonValue> = entries
        .map(|(key, value)| (CanonKey::Str(key.to_owned()), value))
        .collect();
    if table.is_empty() {
        CanonValue::Empty
    } else {
        CanonValue::Object(table)
    }
}

fn check_kind(stat: &'static str, expected: ValueKind, value: OutValue) -> Result<(), Error> {
    if value.kind() == expected {
        Ok(())
    } else {
        Err(Error::OutputKind { stat, expected })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canon;

    fn entry(name: &str, dps: f64, source: Option<&str>) -> SkillDpsEntry {
        SkillDpsEntry {
            name: name.to_owned(),
            dps,
            count: 1.0,
            trigger: None,
            skill_part: None,
            source: source.map(str::to_owned),
        }
    }

    fn flat(output: &Projection) -> String {
        canon::encode_flat(&output.to_canon()).unwrap()
    }

    #[test]
    fn set_rejects_a_value_of_the_wrong_lua_type() {
        let mut output = Projection::default();
        let err = output.set(OutStat::Life, OutValue::Bool(true)).unwrap_err();
        assert!(matches!(
            err,
            Error::OutputKind {
                stat: "Life",
                expected: ValueKind::Number
            }
        ));
        let err = output.set_hand(Hand::MainHand, HandStat::Speed, OutValue::Bool(true));
        assert!(matches!(err, Err(Error::OutputKind { stat: "Speed", .. })));
        assert_eq!(output, Projection::default());
    }

    #[test]
    fn to_canon_projects_scalars_under_their_pob_keys() {
        let mut output = Projection::default();
        output
            .set(OutStat::GearArmour, OutValue::Number(-0.0))
            .unwrap();
        output
            .set(OutStat::CappingES, OutValue::Bool(true))
            .unwrap();
        assert_eq!(
            flat(&output),
            r#"{"/CappingES":true,"/Gear:Armour":{"$f":"-0"}}"#
        );
    }

    #[test]
    fn to_canon_nests_hand_tables_and_keeps_an_empty_one() {
        let mut output = Projection::default();
        output
            .set_hand(Hand::MainHand, HandStat::Speed, OutValue::Number(0.87))
            .unwrap();
        output.add_hand(Hand::OffHand);
        assert_eq!(
            flat(&output),
            r#"{"/MainHand/Speed":0.87,"/OffHand":{"$t":"empty"}}"#
        );
    }

    #[test]
    fn to_canon_keeps_entry_order_and_tells_a_missing_field_from_a_zero_one() {
        let mut output = Projection::default();
        output.set_skill_dps(vec![
            entry("Spark", 0.0, None),
            entry("Best Ignite DPS", 2.0, Some("")),
        ]);
        assert_eq!(
            flat(&output),
            concat!(
                r#"{"/SkillDPS/#1/count":1,"/SkillDPS/#1/dps":0,"/SkillDPS/#1/name":"Spark","#,
                r#""/SkillDPS/#2/count":1,"/SkillDPS/#2/dps":2,"#,
                r#""/SkillDPS/#2/name":"Best Ignite DPS","/SkillDPS/#2/source":""}"#,
            )
        );
    }

    #[test]
    fn to_canon_writes_an_empty_list_as_the_empty_table_and_nothing_as_empty() {
        let mut output = Projection::default();
        assert_eq!(output.to_canon(), CanonValue::Empty);
        output.set_skill_dps(Vec::new());
        assert_eq!(flat(&output), r#"{"/SkillDPS":{"$t":"empty"}}"#);
    }
}
