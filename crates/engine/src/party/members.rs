// Behaviour reference: src/Classes/PartyTab.lua PartyTabClass:ParseBuffs § PartyMemberStats
// (lines 761-792) @ 868135ae

use std::collections::BTreeMap;

use tc_core::calc::pob_math::lua::{self, Scalar, tonumber};

use super::Unreadable;
use super::text::{is_lua_name, lua_fields, match_name_then, non_empty, split_last_eq};

/// One output of the party actor: a number, or the table a `k1.k2=v` line makes.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum MemberValue {
    Number(f64),
    Table(BTreeMap<String, f64>),
}

/// The party actor's ModDB flags and outputs, as the member stats lines set them.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct MemberStats {
    flags: Vec<String>,
    output: BTreeMap<String, MemberValue>,
}

impl MemberStats {
    /// Reads one member stats text into the actor, line by line.
    pub(crate) fn read(&mut self, text: &str) -> Result<(), Unreadable> {
        for line in lua_fields(text, '\n') {
            if line.contains('=') {
                self.read_output(line)?;
            } else if !line.is_empty() {
                self.flags.push(line.to_owned());
            }
        }
        Ok(())
    }

    fn read_output(&mut self, line: &str) -> Result<(), Unreadable> {
        if let Some((k1, k2, value)) = nested(line) {
            let held = self.output.entry(k1.to_owned());
            let held = held.or_insert_with(|| MemberValue::Table(BTreeMap::new()));
            if !matches!(held, MemberValue::Table(_)) {
                *held = MemberValue::Table(BTreeMap::new());
            }
            if let MemberValue::Table(table) = held {
                set(table, k2, number(value));
            }
            return Ok(());
        }
        if line.contains('|') {
            let (key, (tags, value)) =
                match_name_then(line, b" ", b'|', split_last_eq).ok_or(Unreadable)?;
            let mut value = number(value);
            for tag in lua_fields(tags, '|') {
                value = match tag {
                    "percent" => Some(value.ok_or(Unreadable)? / 100.0),
                    "max" => {
                        let held = match self.output.get(key) {
                            None => 1.0,
                            Some(MemberValue::Number(held)) => *held,
                            Some(MemberValue::Table(_)) => return Err(Unreadable),
                        };
                        Some(lua::max(value.ok_or(Unreadable)?, held))
                    }
                    _ => value,
                };
            }
            self.set_number(key, value);
            return Ok(());
        }
        let (key, value) = match_name_then(line, b" ", b'=', non_empty).ok_or(Unreadable)?;
        self.set_number(key, number(value));
        Ok(())
    }

    fn set_number(&mut self, key: &str, value: Option<f64>) {
        match value {
            Some(value) => self
                .output
                .insert(key.to_owned(), MemberValue::Number(value)),
            None => self.output.remove(key),
        };
    }

    /// `partyMembers.modDB:Flag(nil, name)`.
    pub(crate) fn flag(&self, name: &str) -> bool {
        self.flags.iter().any(|flag| flag == name)
    }

    /// `partyMembers.output[key]`.
    pub(crate) fn output(&self, key: &str) -> Option<&MemberValue> {
        self.output.get(key)
    }

    /// `partyMembers.output[key]` where PoB reads it as a number: `Err` for a table, which PoB
    /// cannot compare or add.
    pub(crate) fn number(&self, key: &str) -> Result<Option<f64>, Unreadable> {
        match self.output(key) {
            None => Ok(None),
            Some(MemberValue::Number(number)) => Ok(Some(*number)),
            Some(MemberValue::Table(_)) => Err(Unreadable),
        }
    }
}

/// `line:match("^([%w ]-%w+)%.([%w ]-%w+)=(.+)$")`.
fn nested(line: &str) -> Option<(&str, &str, &str)> {
    let (k1, rest) = line.split_once('.')?;
    let (k2, value) = rest.split_once('=')?;
    let names = is_lua_name(k1, b" ") && is_lua_name(k2, b" ");
    (names && !value.is_empty()).then_some((k1, k2, value))
}

fn number(text: &str) -> Option<f64> {
    tonumber(Scalar::String(text.as_bytes()))
}

fn set(table: &mut BTreeMap<String, f64>, key: &str, value: Option<f64>) {
    match value {
        Some(value) => table.insert(key.to_owned(), value),
        None => table.remove(key),
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> Result<MemberStats, Unreadable> {
        let mut stats = MemberStats::default();
        stats.read(text)?;
        Ok(stats)
    }

    fn number_of(stats: &MemberStats, key: &str) -> Option<f64> {
        stats.number(key).unwrap()
    }

    #[test]
    fn read_lines_without_equals_are_flags() {
        let stats = read("PartyMemberFortifyEqualToYours\n\nEnemyFireResistEqualToYours").unwrap();
        assert!(stats.flag("PartyMemberFortifyEqualToYours"));
        assert!(stats.flag("EnemyFireResistEqualToYours"));
        assert!(!stats.flag(""));
    }

    #[test]
    fn read_plain_outputs_take_lua_numbers_and_clear_on_anything_else() {
        let stats = read("FireResist=75\n-x Fire Max=0x10\nLife=12\nLife=x").unwrap();
        assert_eq!(number_of(&stats, "FireResist"), Some(75.0));
        assert_eq!(number_of(&stats, "x Fire Max"), Some(16.0));
        assert_eq!(stats.output("Life"), None);
    }

    #[test]
    fn read_nested_outputs_make_a_table_and_replace_a_number() {
        let stats = read("MainHand=5\nMainHand.CritChance=40\nMainHand.Bad=x").unwrap();
        let table = BTreeMap::from([("CritChance".to_owned(), 40.0)]);
        assert_eq!(stats.output("MainHand"), Some(&MemberValue::Table(table)));
        assert_eq!(stats.number("MainHand"), Err(Unreadable));
    }

    #[test]
    fn read_tagged_outputs_apply_percent_and_max_in_order() {
        let stats = read("Rate|percent=50\nCap|max=0.5\nCap2=3\nCap2|percent|max=100").unwrap();
        assert_eq!(number_of(&stats, "Rate"), Some(0.5));
        assert_eq!(number_of(&stats, "Cap"), Some(1.0));
        assert_eq!(number_of(&stats, "Cap2"), Some(3.0));
    }

    #[test]
    fn read_fails_where_pob_raises() {
        for text in [
            "Rate|percent=x",
            "=5",
            " =5",
            "Bad.x=1\nBad|max=2",
            "a b|max=x",
        ] {
            assert_eq!(read(text), Err(Unreadable), "{text:?}");
        }
    }

    #[test]
    fn nested_needs_names_on_both_sides_and_a_value() {
        assert_eq!(nested("a.b c=1"), Some(("a", "b c", "1")));
        assert_eq!(nested("a .b=1"), None);
        assert_eq!(nested("a.b="), None);
        assert_eq!(nested("a=b.c=1"), None);
    }
}
