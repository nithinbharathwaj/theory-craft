use std::collections::BTreeMap;

use tc_core::RequestBudget;
use tc_core::budget::{Counter, reserve_btree_entry};
use tc_core::calc::pob_math::lua::{Radix, Scalar, tonumber, tonumber_in_base};

use crate::model::{lua_u32, reserve_items};
use crate::{BuildError, Limits, PlannerFault};

// Behaviour reference: runtime/lua/dkjson.lua scanwhite, scanstring, scantable, scanvalue,
// json.decode (the plain-Lua scanner) @ 60e8e7c4

/// A decoded value that is not nil.
#[derive(Debug, PartialEq)]
pub(crate) enum Lua {
    Boolean(bool),
    Number(f64),
    String(Vec<u8>),
    Table(Table),
}

/// A Lua table, keeping only the keys a reader can look up: strings and the integers from 1.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct Table {
    fields: BTreeMap<Vec<u8>, Lua>,
    items: BTreeMap<u32, Lua>,
}

impl Table {
    pub(crate) fn field(&self, name: &str) -> Option<&Lua> {
        self.fields.get(name.as_bytes())
    }

    pub(crate) fn item(&self, index: u32) -> Option<&Lua> {
        self.items.get(&index)
    }

    /// `ipairs`: the items from 1 up to the first hole.
    pub(crate) fn ipairs(&self) -> impl Iterator<Item = &Lua> {
        (1..=u32::MAX).map_while(|index| self.item(index))
    }
}

/// `json.decode(bytes)`: the first value of the input, `None` for `null`. Trailing input is
/// ignored.
pub(crate) fn decode(
    bytes: &[u8],
    limits: &Limits,
    budget: &mut RequestBudget,
) -> Result<Option<Lua>, BuildError> {
    let max = limits.max_planner_bytes;
    if bytes.len() > max {
        return Err(fault(PlannerFault::TooLarge { max }));
    }
    Scanner {
        bytes,
        pos: 0,
        depth: 0,
        members: 0,
        limits,
        budget,
    }
    .value()
}

const fn fault(fault: PlannerFault) -> BuildError {
    BuildError::InvalidPlanner(fault)
}

const NOT_JSON: BuildError = fault(PlannerFault::NotJson);

/// Lua's `%s`.
const fn is_space(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t' | b'\n' | 0x0b | 0x0c | b'\r')
}

struct Scanner<'a> {
    bytes: &'a [u8],
    pos: usize,
    depth: usize,
    members: usize,
    limits: &'a Limits,
    budget: &'a mut RequestBudget,
}

impl Scanner<'_> {
    fn byte(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn rest(&self) -> &[u8] {
        self.bytes.get(self.pos..).unwrap_or_default()
    }

    fn find(&self, from: usize, needle: impl Fn(&[u8]) -> bool) -> Option<usize> {
        (from..self.bytes.len()).find(|&at| needle(self.bytes.get(at..).unwrap_or_default()))
    }

    /// `scanwhite`: skips whitespace, byte order marks and comments, and fails at the end of
    /// the input (also inside an unterminated comment).
    fn skip_white(&mut self) -> Result<u8, BuildError> {
        loop {
            while self.byte().is_some_and(is_space) {
                self.pos += 1;
            }
            let rest = self.rest();
            if rest.starts_with(b"\xef\xbb\xbf") {
                self.pos += 3;
            } else if rest.starts_with(b"//") {
                self.pos = self
                    .find(self.pos + 2, |at| {
                        at.starts_with(b"\n") || at.starts_with(b"\r")
                    })
                    .ok_or(NOT_JSON)?;
            } else if rest.starts_with(b"/*") {
                self.pos = self
                    .find(self.pos + 2, |at| at.starts_with(b"*/"))
                    .ok_or(NOT_JSON)?
                    + 2;
            } else {
                return self.byte().ok_or(NOT_JSON);
            }
        }
    }

    /// `scanvalue`.
    fn value(&mut self) -> Result<Option<Lua>, BuildError> {
        self.budget.charge_iter(Counter::Iterations, 1)?;
        match self.skip_white()? {
            b'{' => self.table(b'}').map(|table| Some(Lua::Table(table))),
            b'[' => self.table(b']').map(|table| Some(Lua::Table(table))),
            b'"' => self.string().map(|text| Some(Lua::String(text))),
            _ => self.literal(),
        }
    }

    /// A number matching `^%-?[%d%.]+[eE]?[%+%-]?%d*` and read by `tonumber`, or a name matching
    /// `^%a%w*` that is `true`, `false` or `null`.
    fn literal(&mut self) -> Result<Option<Lua>, BuildError> {
        let rest = self.rest();
        let mut len = usize::from(rest.first() == Some(&b'-'));
        let digits = count(rest, len, |b| b.is_ascii_digit() || b == b'.');
        if digits > 0 {
            len += digits;
            len += usize::from(matches!(rest.get(len), Some(b'e' | b'E')));
            len += usize::from(matches!(rest.get(len), Some(b'+' | b'-')));
            len += count(rest, len, |b| b.is_ascii_digit());
            let token = rest.get(..len).unwrap_or_default();
            let number = tonumber(Scalar::String(token)).ok_or(NOT_JSON)?;
            self.pos += len;
            return Ok(Some(Lua::Number(number)));
        }
        if !rest.first().is_some_and(u8::is_ascii_alphabetic) {
            return Err(NOT_JSON);
        }
        let len = count(rest, 0, |b| b.is_ascii_alphanumeric());
        let value = match rest.get(..len).unwrap_or_default() {
            b"true" => Some(Lua::Boolean(true)),
            b"false" => Some(Lua::Boolean(false)),
            b"null" => None,
            _ => return Err(NOT_JSON),
        };
        self.pos += len;
        Ok(value)
    }

    /// `scantable`, for objects and arrays alike: `key: value` sets a key, and a value alone
    /// sets the next index. Commas are optional and one may trail.
    fn table(&mut self, close: u8) -> Result<Table, BuildError> {
        self.depth += 1;
        let max = self.limits.max_depth;
        if self.depth > max {
            return Err(fault(PlannerFault::TooDeep { max }));
        }
        self.pos += 1;
        let mut table = Table::default();
        let mut count = 0_usize;
        loop {
            if self.skip_white()? == close {
                self.pos += 1;
                self.depth -= 1;
                return Ok(table);
            }
            let first = self.value()?;
            let mut next = self.skip_white()?;
            if next == b':' {
                let key = first.ok_or(NOT_JSON)?;
                self.pos += 1;
                self.skip_white()?;
                let value = self.value()?;
                self.set(&mut table, key, value)?;
                next = self.skip_white()?;
            } else {
                count += 1;
                let index = u32::try_from(count).ok();
                self.set_item(&mut table, index, first)?;
            }
            if next == b',' {
                self.pos += 1;
            }
        }
    }

    /// `tbl[key] = value`; nil removes the key.
    fn set(&mut self, table: &mut Table, key: Lua, value: Option<Lua>) -> Result<(), BuildError> {
        match key {
            Lua::String(name) => {
                self.count_member()?;
                match value {
                    Some(value) => {
                        reserve_btree_entry::<Vec<u8>, Lua>(self.budget)?;
                        table.fields.insert(name, value);
                    }
                    None => {
                        table.fields.remove(&name);
                    }
                }
                Ok(())
            }
            Lua::Number(number) => self.set_item(table, lua_u32(number), value),
            Lua::Boolean(_) | Lua::Table(_) => self.count_member(),
        }
    }

    /// `tbl[index] = value` for a number key: kept only for an integer from 1.
    fn set_item(
        &mut self,
        table: &mut Table,
        index: Option<u32>,
        value: Option<Lua>,
    ) -> Result<(), BuildError> {
        self.count_member()?;
        match (index.filter(|&index| index >= 1), value) {
            (Some(index), Some(value)) => {
                reserve_btree_entry::<u32, Lua>(self.budget)?;
                table.items.insert(index, value);
            }
            (Some(index), None) => {
                table.items.remove(&index);
            }
            (None, _) => {}
        }
        Ok(())
    }

    fn count_member(&mut self) -> Result<(), BuildError> {
        self.members += 1;
        let max = self.limits.max_planner_entries;
        if self.members > max {
            return Err(fault(PlannerFault::TooManyEntries { max }));
        }
        Ok(())
    }

    /// `scanstring`: bytes are kept as they are, and an escape that does not decode keeps its
    /// character.
    fn string(&mut self) -> Result<Vec<u8>, BuildError> {
        let mut text = Vec::new();
        let mut last = self.pos + 1;
        loop {
            let next = self
                .find(last, |at| matches!(at.first(), Some(b'"' | b'\\')))
                .ok_or(NOT_JSON)?;
            self.push(&mut text, self.bytes.get(last..next).unwrap_or_default())?;
            if self.bytes.get(next) == Some(&b'"') {
                self.pos = next + 1;
                return Ok(text);
            }
            let escape = self.bytes.get(next + 1).copied();
            if escape == Some(b'u')
                && let Some((encoded, len)) = self.unicode_escape(next)
            {
                self.push(&mut text, &encoded)?;
                last = next + len;
                continue;
            }
            let decoded = match escape {
                Some(b'b') => Some(0x08),
                Some(b'f') => Some(0x0c),
                Some(b'n') => Some(b'\n'),
                Some(b'r') => Some(b'\r'),
                Some(b't') => Some(b'\t'),
                other => other,
            };
            if let Some(byte) = decoded {
                self.push(&mut text, &[byte])?;
            }
            last = next + 2;
        }
    }

    /// `\uXXXX` at `at`, with a following low surrogate escape when it is a high surrogate: the
    /// UTF-8 encoding and the length read, or `None` when it does not decode.
    fn unicode_escape(&self, at: usize) -> Option<(Vec<u8>, usize)> {
        let hex = |from: usize| {
            let digits = self.bytes.get(from..).unwrap_or_default();
            tonumber_in_base(digits.get(..4).unwrap_or(digits), Radix::new(16)?)
        };
        let high = hex(at + 2)?;
        let mut value = lua_u32(high);
        let mut len = 6;
        if let Some(code) = value
            && (0xd800..=0xdbff).contains(&code)
            && self.bytes.get(at + 6..at + 8) == Some(b"\\u")
            && let Some(low) = hex(at + 8).and_then(lua_u32)
            && (0xdc00..=0xdfff).contains(&low)
        {
            value = Some((code - 0xd800) * 0x400 + (low - 0xdc00) + 0x1_0000);
            len = 12;
        }
        Some((utf8(value?), len))
    }

    fn push(&mut self, text: &mut Vec<u8>, bytes: &[u8]) -> Result<(), BuildError> {
        let max = self.limits.max_text_bytes;
        if text.len().saturating_add(bytes.len()) > max {
            return Err(fault(PlannerFault::TextTooLarge { max }));
        }
        reserve_items(text, bytes.len(), self.budget)?;
        text.extend_from_slice(bytes);
        Ok(())
    }
}

/// The number of bytes of `bytes` from `from` on that satisfy `pred`.
fn count(bytes: &[u8], from: usize, pred: impl Fn(u8) -> bool) -> usize {
    bytes
        .get(from..)
        .unwrap_or_default()
        .iter()
        .take_while(|&&b| pred(b))
        .count()
}

/// `unichar`: a code point up to U+10FFFF in UTF-8, surrogates included.
fn utf8(code: u32) -> Vec<u8> {
    let byte = |shift: u32, mask: u32, tag: u8| {
        let [low, ..] = ((code >> shift) & mask).to_le_bytes();
        tag | low
    };
    match code {
        0..=0x7f => vec![byte(0, 0x7f, 0)],
        0x80..=0x7ff => vec![byte(6, 0x1f, 0xc0), byte(0, 0x3f, 0x80)],
        0x800..=0xffff => vec![
            byte(12, 0x0f, 0xe0),
            byte(6, 0x3f, 0x80),
            byte(0, 0x3f, 0x80),
        ],
        _ => vec![
            byte(18, 0x07, 0xf0),
            byte(12, 0x3f, 0x80),
            byte(6, 0x3f, 0x80),
            byte(0, 0x3f, 0x80),
        ],
    }
}

#[cfg(test)]
mod tests {
    use tc_core::budget::{BudgetLimits, Counter};

    use super::*;

    fn decode_with(bytes: &[u8], limits: &Limits) -> Result<Option<Lua>, BuildError> {
        decode(bytes, limits, &mut RequestBudget::default())
    }

    fn value(bytes: &[u8]) -> Option<Lua> {
        decode_with(bytes, &Limits::default()).unwrap()
    }

    fn table(bytes: &[u8]) -> Table {
        match value(bytes) {
            Some(Lua::Table(table)) => table,
            other => panic!("expected a table, got {other:?}"),
        }
    }

    fn fault_of(bytes: &[u8], limits: &Limits) -> PlannerFault {
        match decode_with(bytes, limits) {
            Err(BuildError::InvalidPlanner(fault)) => fault,
            other => panic!("expected a planner fault, got {other:?}"),
        }
    }

    fn strings(table: &Table) -> Vec<&[u8]> {
        table
            .ipairs()
            .map(|item| match item {
                Lua::String(text) => text.as_slice(),
                other => panic!("expected a string, got {other:?}"),
            })
            .collect()
    }

    #[test]
    fn decode_scalars_read_as_lua() {
        for (json, want) in [
            (&b"null"[..], None),
            (b"true", Some(Lua::Boolean(true))),
            (b"false", Some(Lua::Boolean(false))),
            (b"-2.5", Some(Lua::Number(-2.5))),
            (b".5e1", Some(Lua::Number(5.0))),
            (b"1.", Some(Lua::Number(1.0))),
            (b"1e999", Some(Lua::Number(f64::INFINITY))),
            (br#""x""#, Some(Lua::String(b"x".to_vec()))),
            (b"1 trailing data {", Some(Lua::Number(1.0))),
        ] {
            assert_eq!(value(json), want, "{}", String::from_utf8_lossy(json));
        }
    }

    #[test]
    fn decode_skips_bom_and_comments_between_any_tokens() {
        let doc = b"\xef\xbb\xbf// line\r[ /* block */ \"a\" \xef\xbb\xbf, /**/ \"b\" // x\n] x";
        assert_eq!(strings(&table(doc)), [&b"a"[..], b"b"]);
    }

    #[test]
    fn decode_strings_decode_escapes_as_dkjson() {
        for (json, want) in [
            (&br#""\"\\\/\b\f\n\r\t""#[..], &b"\"\\/\x08\x0c\n\r\t"[..]),
            (br#""\u00e9\u20ac""#, "\u{e9}\u{20ac}".as_bytes()),
            (br#""\ud83d\ude00""#, "\u{1f600}".as_bytes()),
            (br#""\ud800x""#, b"\xed\xa0\x80x"),
            (br#""\ud800\u0041""#, b"\xed\xa0\x80A"),
            (br#""\u+041""#, b"A"),
            (br#""\u-041""#, b"u-041"),
            (br#""\uZZZZ""#, b"uZZZZ"),
            (br#""\u12""#, b"u12"),
            (br#""\q""#, b"q"),
            (b"\"\xff\x00\"", b"\xff\x00"),
        ] {
            assert_eq!(
                value(json),
                Some(Lua::String(want.to_vec())),
                "{}",
                String::from_utf8_lossy(json)
            );
        }
    }

    #[test]
    fn decode_table_members_set_keys_and_indices_in_order() {
        for (name, json, want) in [
            (
                "commas are optional and one may trail",
                &br#"["a" "b",]"#[..],
                &[&b"a"[..], b"b"][..],
            ),
            (
                "a key-value pair sets an index",
                br#"["a", 1: "b"]"#,
                &[b"b"],
            ),
            (
                "a later index overwrites a key-value pair",
                br#"[1: "b", "a"]"#,
                &[b"a"],
            ),
            (
                "an integral float key sets an index",
                br#"[2.0: "b", "a"]"#,
                &[b"a", b"b"],
            ),
            (
                "an object takes values without keys",
                br#"{"k": 1, "a"}"#,
                &[b"a"],
            ),
            (
                "null leaves a hole where ipairs stops",
                br#"["a", null, "b"]"#,
                &[b"a"],
            ),
            (
                "null at an index removes its value",
                br#"[1: "a", null, 2: "b"]"#,
                &[],
            ),
        ] {
            assert_eq!(strings(&table(json)), want, "{name}");
        }
    }

    #[test]
    fn decode_repeated_key_keeps_last_and_null_removes_it() {
        let last = table(br#"{"a": 1, "a": 2}"#);
        assert_eq!(last.field("a"), Some(&Lua::Number(2.0)));
        let removed = table(br#"{"a": 1, "a": null}"#);
        assert_eq!(removed.field("a"), None);
    }

    #[test]
    fn decode_keeps_only_string_and_positive_integer_keys() {
        let doc = br#"{2: "x", "2": "y", 0: "z", -1: "z", 1.5: "z", true: "z", [1]: "z", {}: "z"}"#;
        let table = table(doc);
        assert_eq!(table.item(2), Some(&Lua::String(b"x".to_vec())));
        assert_eq!(table.field("2"), Some(&Lua::String(b"y".to_vec())));
        assert_eq!((table.items.len(), table.fields.len()), (1, 1));
    }

    #[test]
    fn decode_rejects_documents_dkjson_does_not_decode() {
        for (name, json) in [
            ("empty input", &b""[..]),
            (
                "only whitespace and comments",
                b" \xef\xbb\xbf // x\n /* y */ ",
            ),
            ("unterminated line comment before the value", b"// x"),
            ("unterminated block comment", b"/* x {}"),
            ("unterminated string", br#"{"name": "x}"#),
            ("backslash at the end", br#""x\"#),
            ("unterminated table", br#"{"passives": ["#),
            ("null key", br#"{null: 1}"#),
            ("missing value", br#"{"name": }"#),
            ("double comma", br#"[1,,2]"#),
            ("wrong closer", br#"[1}"#),
            ("unknown name", br#"nul"#),
            ("name with digits", br#"true1"#),
            ("number tonumber rejects", br#"1.2.3"#),
            ("sign inside a number", br#"1-2"#),
            ("lone minus", br#"-"#),
            ("lone slash", br#"/"#),
        ] {
            assert_eq!(
                fault_of(json, &Limits::default()),
                PlannerFault::NotJson,
                "{name}"
            );
        }
    }

    #[test]
    fn decode_file_size_cap_is_inclusive() {
        let doc = br#"{"name": "x"}"#;
        let at = Limits {
            max_planner_bytes: doc.len(),
            ..Limits::default()
        };
        assert!(decode_with(doc, &at).is_ok());
        let below = Limits {
            max_planner_bytes: doc.len() - 1,
            ..Limits::default()
        };
        assert_eq!(
            fault_of(doc, &below),
            PlannerFault::TooLarge { max: doc.len() - 1 }
        );
    }

    #[test]
    fn decode_depth_cap_is_inclusive() {
        let nested = |depth: usize| format!("{}{}", "[".repeat(depth), "]".repeat(depth));
        let limits = Limits {
            max_depth: 8,
            ..Limits::default()
        };
        assert!(decode_with(nested(8).as_bytes(), &limits).is_ok());
        assert_eq!(
            fault_of(nested(9).as_bytes(), &limits),
            PlannerFault::TooDeep { max: 8 }
        );
    }

    #[test]
    fn decode_member_cap_counts_every_member_set() {
        let doc = br#"{"a": 1, "b": [1, null], true: 2}"#;
        let at = Limits {
            max_planner_entries: 5,
            ..Limits::default()
        };
        assert!(decode_with(doc, &at).is_ok());
        let below = Limits {
            max_planner_entries: 4,
            ..Limits::default()
        };
        assert_eq!(
            fault_of(doc, &below),
            PlannerFault::TooManyEntries { max: 4 }
        );
    }

    #[test]
    fn decode_text_cap_applies_to_decoded_strings_and_keys() {
        let limits = Limits {
            max_text_bytes: 4,
            ..Limits::default()
        };
        assert!(decode_with(br#""\u00e9\u00e9""#, &limits).is_ok());
        for json in [
            &br#""abcde""#[..],
            br#"{"abcde": 1}"#,
            br#""\u00e9\u00e9a""#,
        ] {
            assert_eq!(
                fault_of(json, &limits),
                PlannerFault::TextTooLarge { max: 4 },
                "{}",
                String::from_utf8_lossy(json)
            );
        }
    }

    #[test]
    fn decode_charges_one_iteration_per_value() {
        let doc = br#"{"a": ["b", "c"]}"#;
        let mut budget = RequestBudget::new(BudgetLimits::default().with(Counter::Iterations, 4));
        let err = decode(doc, &Limits::default(), &mut budget).unwrap_err();
        assert!(
            matches!(&err, BuildError::BudgetExceeded(e) if e.counter == Counter::Iterations),
            "{err:?}"
        );
        let mut budget = RequestBudget::new(BudgetLimits::default().with(Counter::Iterations, 5));
        assert!(decode(doc, &Limits::default(), &mut budget).is_ok());
    }
}
