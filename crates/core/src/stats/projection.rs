//! Projects typed outputs to PoB's output table (`docs/design/crosscheck.md` §3.4, §5.1).
//!
//! PoB's key strings appear only in the generated tables this module reads.

use std::collections::BTreeMap;

use super::{Hand, HandStat, OutStat, SkillDpsEntry, ValueKind};
use crate::Error;
use crate::budget::{Counter, RequestBudget};
use crate::canon::{CanonKey, CanonValue};

/// The most entries a node of std's B-tree holds (`B = 6`).
const NODE_CAPACITY: usize = 11;

/// The fewest entries a node of std's B-tree holds, the root aside.
const NODE_MIN_ENTRIES: usize = 5;

/// The value of a scalar stat.
#[derive(Clone, Debug, PartialEq)]
pub enum OutValue {
    /// A Lua number.
    Number(f64),
    /// A Lua boolean.
    Bool(bool),
    /// The value of a [`ValueKind::Label`] stat.
    Label(Label),
}

/// The value of a [`ValueKind::Label`] stat: the Lua number or string PoB wrote.
#[derive(Clone, Debug, PartialEq)]
pub enum Label {
    /// A Lua number, such as the count `ChainMaxString` copies from `ChainMax`.
    Number(f64),
    /// A Lua string, such as `"Cannot chain"`.
    Text(String),
}

impl Label {
    /// The bytes the label holds on the heap.
    #[must_use]
    pub fn heap_bytes(&self) -> usize {
        match self {
            Self::Number(_) => 0,
            Self::Text(text) => text.len(),
        }
    }

    fn to_canon(&self) -> CanonValue {
        match self {
            Self::Number(value) => CanonValue::Number(*value),
            Self::Text(text) => CanonValue::Str(text.clone()),
        }
    }
}

impl OutValue {
    /// The Lua type of the value.
    #[must_use]
    pub const fn kind(&self) -> ValueKind {
        match self {
            Self::Number(_) => ValueKind::Number,
            Self::Bool(_) => ValueKind::Bool,
            Self::Label(_) => ValueKind::Label,
        }
    }

    fn heap_bytes(&self) -> usize {
        match self {
            Self::Number(_) | Self::Bool(_) => 0,
            Self::Label(label) => label.heap_bytes(),
        }
    }

    fn to_canon(&self) -> CanonValue {
        match self {
            Self::Number(value) => CanonValue::Number(*value),
            Self::Bool(value) => CanonValue::Bool(*value),
            Self::Label(label) => label.to_canon(),
        }
    }
}

/// One actor's typed output, projected to PoB's output table.
///
/// A stat that is never set is absent, which differs from `0`. A hand table can exist without
/// stats, as PoB's `OffHand = {}` does, and an empty `SkillDPS` list is PoB's empty table.
///
/// ```
/// use tc_core::budget::RequestBudget;
/// use tc_core::canon;
/// use tc_core::stats::{OutStat, OutValue, Projection, SkillDpsEntry};
///
/// let mut budget = RequestBudget::default();
/// let mut output = Projection::default();
/// output.set(OutStat::Life, OutValue::Number(1234.0))?;
/// output.set(OutStat::LifeHasOverride, OutValue::Bool(false))?;
/// let fireball = SkillDpsEntry {
///     name: "Fireball".into(),
///     dps: 812.5,
///     count: 1.0,
///     trigger: None,
///     skill_part: None,
///     source: None,
/// };
/// output.set_skill_dps(&[fireball], &mut budget)?;
/// assert_eq!(
///     canon::encode_flat(&output.to_canon(&mut budget)?)?,
///     r#"{"/Life":1234,"/LifeHasOverride":false,"/SkillDPS/#1/count":1,"/SkillDPS/#1/dps":812.5,"/SkillDPS/#1/name":"Fireball"}"#,
/// );
/// # Ok::<(), tc_core::Error>(())
/// ```
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Projection {
    stats: BTreeMap<OutStat, OutValue>,
    hands: BTreeMap<Hand, BTreeMap<HandStat, OutValue>>,
    skill_dps: Option<Vec<SkillDpsEntry>>,
    skill_dps_heap: usize,
}

impl Projection {
    /// Sets the scalar `stat`.
    ///
    /// # Errors
    ///
    /// [`Error::OutputKind`] when `value` is not of the stat's Lua type.
    pub fn set(&mut self, stat: OutStat, value: OutValue) -> Result<(), Error> {
        check_kind(stat.pob_name(), stat.kind(), &value)?;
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
        check_kind(stat.pob_name(), stat.kind(), &value)?;
        self.hands.entry(hand).or_default().insert(stat, value);
        Ok(())
    }

    /// Sets the `SkillDPS` list to a copy of `entries`, which are in PoB's insertion order.
    /// Charges an iteration per entry and reserves the copy first.
    ///
    /// # Errors
    ///
    /// [`Error::BudgetExceeded`], which leaves the list as it was.
    pub fn set_skill_dps(
        &mut self,
        entries: &[SkillDpsEntry],
        budget: &mut RequestBudget,
    ) -> Result<(), Error> {
        budget.charge_iter(Counter::Iterations, entries.len())?;
        let heap = entries.iter().map(SkillDpsEntry::heap_bytes);
        let heap = heap.fold(0, usize::saturating_add);
        budget.reserve_bytes(size_of_val(entries).saturating_add(heap))?;
        self.skill_dps = Some(entries.to_vec());
        self.skill_dps_heap = heap;
        Ok(())
    }

    /// PoB's output table in the nested canon form; [`crate::canon::encode_flat`] writes it as
    /// the typed paths of `golden.json`. With nothing set, it is the empty table.
    ///
    /// Charges an iteration per value and reserves an upper bound of the table's memory first.
    ///
    /// # Errors
    ///
    /// [`Error::BudgetExceeded`].
    pub fn to_canon(&self, budget: &mut RequestBudget) -> Result<CanonValue, Error> {
        let size = self.canon_size();
        budget.charge_iter(Counter::Iterations, size.values)?;
        budget.reserve_bytes(size.bytes)?;
        Ok(self.build_canon())
    }

    /// The number of values [`to_canon`](Self::to_canon) writes, and an upper bound of the
    /// memory it allocates.
    fn canon_size(&self) -> CanonSize {
        let mut size = CanonSize::default();
        let lists = usize::from(self.skill_dps.is_some());
        size.table(self.stats.len() + self.hands.len() + lists);
        size.leaves(self.stats.keys().map(|stat| stat.pob_name()));
        let labels = self.stats.values().map(OutValue::heap_bytes);
        size.bytes = labels.fold(size.bytes, usize::saturating_add);
        for (hand, table) in &self.hands {
            size.key(hand.pob_name());
            size.table(table.len());
            size.leaves(table.keys().map(|stat| stat.pob_name()));
        }
        if let Some(entries) = &self.skill_dps {
            size.key(SkillDpsEntry::POB_KEY);
            let mut entry = CanonSize::default();
            entry.table(SkillDpsEntry::FIELDS.len());
            entry.leaves(SkillDpsEntry::FIELDS.into_iter());
            entry.bytes = entry.bytes.saturating_add(size_of::<CanonValue>());
            size.repeat(&entry, entries.len());
            size.bytes = size.bytes.saturating_add(self.skill_dps_heap);
        }
        size
    }

    fn build_canon(&self) -> CanonValue {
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

/// The values of a canon table and an upper bound of the memory building it allocates.
#[derive(Debug, Default)]
struct CanonSize {
    values: usize,
    bytes: usize,
}

impl CanonSize {
    /// Adds a table of `entries` entries.
    fn table(&mut self, entries: usize) {
        self.bytes = self.bytes.saturating_add(table_bytes(entries));
    }

    /// Adds a key of a table.
    fn key(&mut self, key: &str) {
        self.bytes = self.bytes.saturating_add(key.len());
    }

    /// Adds a leaf value under each of `keys`.
    fn leaves<'a>(&mut self, keys: impl Iterator<Item = &'a str>) {
        for key in keys {
            self.key(key);
            self.values = self.values.saturating_add(1);
        }
    }

    /// Adds `count` copies of `item`.
    fn repeat(&mut self, item: &Self, count: usize) {
        let values = item.values.saturating_mul(count);
        self.values = self.values.saturating_add(values);
        self.bytes = self.bytes.saturating_add(item.bytes.saturating_mul(count));
    }
}

/// An upper bound of the memory a canon table of `entries` entries allocates, its keys' and
/// values' own heap aside. `BTreeMap::from_iter` collects the entries into a vector, sorts it
/// with std's stable sort, whose scratch buffer holds at most as many entries again, and then
/// builds the nodes while the vector is alive. Every node but the root holds at least
/// [`NODE_MIN_ENTRIES`] entries, so there are at most `entries / NODE_MIN_ENTRIES + 1`.
fn table_bytes(entries: usize) -> usize {
    let entry = size_of::<(CanonKey, CanonValue)>();
    let collected = entries.saturating_mul(entry);
    let sort_scratch = collected;
    let edges = (NODE_CAPACITY + 3).saturating_mul(size_of::<usize>());
    let node = NODE_CAPACITY.saturating_mul(entry).saturating_add(edges);
    let nodes = (entries / NODE_MIN_ENTRIES).saturating_add(1);
    collected
        .saturating_add(sort_scratch)
        .saturating_add(nodes.saturating_mul(node))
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

fn check_kind(stat: &'static str, expected: ValueKind, value: &OutValue) -> Result<(), Error> {
    if value.kind() == expected {
        Ok(())
    } else {
        Err(Error::OutputKind { stat, expected })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::budget::BudgetLimits;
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
        let canon = output.to_canon(&mut RequestBudget::default()).unwrap();
        canon::encode_flat(&canon).unwrap()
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
    fn check_kind_admits_a_label_only_for_a_label_stat() {
        let text = OutValue::Label(Label::Text("Cannot chain".into()));
        let count = OutValue::Label(Label::Number(2.0));
        assert!(check_kind("ChainMaxString", ValueKind::Label, &text).is_ok());
        assert!(check_kind("ChainMaxString", ValueKind::Label, &count).is_ok());
        let err = check_kind("ChainMaxString", ValueKind::Label, &OutValue::Number(2.0));
        assert!(matches!(
            err,
            Err(Error::OutputKind {
                expected: ValueKind::Label,
                ..
            })
        ));
        let err = Projection::default().set(OutStat::Life, text);
        assert!(matches!(
            err,
            Err(Error::OutputKind {
                stat: "Life",
                expected: ValueKind::Number
            })
        ));
    }

    #[test]
    fn label_projects_as_the_lua_number_or_string_pob_wrote() {
        let count = OutValue::Label(Label::Number(0.0));
        assert_eq!(count.to_canon(), CanonValue::Number(0.0));
        let text = OutValue::Label(Label::Text("0".into()));
        assert_eq!(text.to_canon(), CanonValue::Str("0".into()));
        assert_eq!((count.heap_bytes(), text.heap_bytes()), (0, 1));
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
        let entries = [
            entry("Spark", 0.0, None),
            entry("Best Ignite DPS", 2.0, Some("")),
        ];
        output
            .set_skill_dps(&entries, &mut RequestBudget::default())
            .unwrap();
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
        let mut budget = RequestBudget::default();
        let mut output = Projection::default();
        assert_eq!(output.to_canon(&mut budget).unwrap(), CanonValue::Empty);
        output.set_skill_dps(&[], &mut budget).unwrap();
        assert_eq!(flat(&output), r#"{"/SkillDPS":{"$t":"empty"}}"#);
    }

    fn limited(counter: Counter, limit: u64) -> RequestBudget {
        RequestBudget::new(BudgetLimits::default().with(counter, limit))
    }

    #[test]
    fn set_skill_dps_reserves_the_copy_and_its_strings_first() {
        let entries = [entry("Spark", 1.0, Some("Fireball"))];
        let copy = size_of_val(&entries) + "Spark".len() + "Fireball".len();
        let mut output = Projection::default();
        let short = u64::try_from(copy - 1).unwrap();
        let err = output.set_skill_dps(&entries, &mut limited(Counter::Memory, short));
        assert!(
            matches!(err, Err(Error::BudgetExceeded(exceeded)) if exceeded.counter == Counter::Memory)
        );
        let err = output.set_skill_dps(&entries, &mut limited(Counter::Iterations, 0));
        assert!(
            matches!(err, Err(Error::BudgetExceeded(exceeded)) if exceeded.counter == Counter::Iterations)
        );
        assert_eq!(output, Projection::default());
        let mut budget = limited(Counter::Memory, u64::try_from(copy).unwrap());
        output.set_skill_dps(&entries, &mut budget).unwrap();
        assert_eq!(budget.used(Counter::Memory), u64::try_from(copy).unwrap());
    }

    #[test]
    fn to_canon_charges_every_value_and_grows_its_reservation_with_the_list() {
        let mut output = Projection::default();
        output.set(OutStat::Life, OutValue::Number(1.0)).unwrap();
        output.add_hand(Hand::OffHand);
        let reserved = |output: &Projection| {
            let mut budget = RequestBudget::default();
            output.to_canon(&mut budget).unwrap();
            (
                budget.used(Counter::Iterations),
                budget.used(Counter::Memory),
            )
        };
        let (values, bytes) = reserved(&output);
        assert_eq!(values, 1);
        assert!(bytes > 0);
        let err = output.to_canon(&mut limited(Counter::Memory, bytes - 1));
        assert!(
            matches!(err, Err(Error::BudgetExceeded(exceeded)) if exceeded.counter == Counter::Memory)
        );
        let entries = [
            entry("Spark", 1.0, Some("Fireball")),
            entry("Arc", 2.0, None),
        ];
        output
            .set_skill_dps(&entries, &mut RequestBudget::default())
            .unwrap();
        let (listed, more) = reserved(&output);
        let fields = u64::try_from(2 * SkillDpsEntry::FIELDS.len()).unwrap();
        assert_eq!(listed, 1 + fields);
        let strings = u64::try_from("SparkFireballArc".len()).unwrap();
        assert!(more > bytes + strings, "{more} <= {bytes} + {strings}");
    }
}
