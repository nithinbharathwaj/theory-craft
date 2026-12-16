//! The value rules of item mod lines: which of a line's numbers quality and magnitude scale, and
//! how each is shown.

// Behaviour reference: Modules/Data.lua data.modScalability; Data/ModScalability.lua @ 868135ae

use std::collections::BTreeMap;

use tc_core::canon::{CanonKey, CanonValue};

use crate::error::{Error, RecordProblem};
use crate::game_data::in_record;
use crate::manifest::FileName;
use crate::read::{At, Problem};

/// The rule of one number of a mod line.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Scalability {
    /// `isScalable`: whether quality, catalysts and magnitude scale the number.
    pub scalable: bool,
    /// `formats`: the game's display formats of the number, such as `per_minute_to_per_second`.
    pub formats: Box<[Box<str>]>,
}

/// PoB's `data.modScalability`: for each mod line, its numbers written `#` and no `+` before
/// them, the rules of its numbers in order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ModScalability {
    lines: BTreeMap<Box<str>, Box<[Scalability]>>,
    max_numbers: usize,
}

impl ModScalability {
    /// The rules of the line `key`, numbers written `#`.
    #[must_use]
    pub fn get(&self, key: &str) -> Option<&[Scalability]> {
        self.lines.get(key).map(|rules| &**rules)
    }

    /// The most numbers a line with rules has, each `#` and each run of digits counted: a line
    /// with more numbers has no rules, however its numbers are written.
    #[must_use]
    pub const fn max_numbers(&self) -> usize {
        self.max_numbers
    }

    /// How many lines have rules.
    #[must_use]
    pub fn len(&self) -> usize {
        self.lines.len()
    }

    /// Whether no line has rules.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }

    /// The table of the canon value `table`, as the data's `modScalability` holds it.
    ///
    /// # Errors
    ///
    /// [`Error::Record`] when `table` is not a table of rules.
    pub fn from_canon(table: &CanonValue) -> Result<Self, Error> {
        Self::read(&At::root(table)).map_err(in_record(FileName::HighPrecisionMods, 1))
    }

    /// Reads the table: each line's rules, `{isScalable, formats}` each.
    pub(crate) fn read(at: &At<'_>) -> Result<Self, Problem> {
        let mut lines: BTreeMap<Box<str>, _> = BTreeMap::new();
        for (key, rules) in at.entries()? {
            let CanonKey::Str(line) = key else {
                return rules.fail(RecordProblem::WrongType);
            };
            let rules = rules.list(|rule| {
                let formats = rule.opt_field("formats")?;
                Ok(Scalability {
                    scalable: rule.field("isScalable")?.bool()?,
                    formats: formats.map_or(Ok(Box::default()), |f| f.list(At::text))?,
                })
            })?;
            lines.insert(line.as_str().into(), rules);
        }
        let max_numbers = lines.keys().map(|line| numbers(line)).max().unwrap_or(0);
        Ok(Self { lines, max_numbers })
    }
}

/// The `#`s and runs of digits in `line`.
fn numbers(line: &str) -> usize {
    let mut count = 0;
    let mut in_digits = false;
    for c in line.chars() {
        let digit = c.is_ascii_digit();
        count += usize::from(c == '#' || (digit && !in_digits));
        in_digits = digit;
    }
    count
}

#[cfg(test)]
mod tests {
    use tc_core::canon;

    use super::*;

    fn read(text: &str) -> Result<ModScalability, Problem> {
        ModScalability::read(&At::root(&canon::decode(text.as_bytes()).unwrap()))
    }

    #[test]
    fn read_gives_each_line_its_rules_in_order() {
        let table = read(
            r##"{"~2 Life":[{"isScalable":true}],"~2 to #":[{"isScalable":false,"formats":["negate","divide_by_two_0dp"]},{"isScalable":true,"formats":{"$t":"empty"}}],"Life":{"$t":"empty"}}"##,
        )
        .unwrap();
        assert_eq!((table.len(), table.max_numbers()), (3, 2));
        assert_eq!(table.get("Life"), Some(&[][..]));
        let rules = table.get("# to #").unwrap();
        assert!(!rules[0].scalable && rules[1].scalable);
        assert_eq!(
            &*rules[0].formats,
            [Box::from("negate"), "divide_by_two_0dp".into()]
        );
        assert!(rules[1].formats.is_empty());
        assert_eq!(table.get("# Life").unwrap()[0].formats.len(), 0);
        assert!(table.get("# Mana").is_none() && !table.is_empty());
    }

    #[test]
    fn read_rejects_a_rule_without_its_flag() {
        let err = read(r##"{"~2 Life":[{"formats":["negate"]}]}"##).unwrap_err();
        assert!(matches!(err.problem, RecordProblem::MissingField));
    }
}
