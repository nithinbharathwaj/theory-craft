//! One mod line's markers and roll ranges.
//!
//! Behaviour reference: Classes/Item.lua ItemClass:ParseRaw § mod line tags, roll ranges;
//! Modules/Common.lua round @ 868135ae

use std::collections::BTreeSet;

use crate::model::{IdSet, LineFlag, LineSelection};
use crate::text::{balanced_pairs, id_set, is_space};

/// What a line's `{…}` tags and ` (flag)` suffixes say, and the line without them.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct Marked {
    /// The line without its markers.
    pub text: String,
    /// `{flag}` and ` (flag)` markers.
    pub flags: BTreeSet<LineFlag>,
    /// `{tags:…}` words, in order.
    pub tags: Vec<Box<str>>,
    /// `{variant:…}`, `{version:…}`, `{group:…}` and `{base:…}`.
    pub selection: LineSelection,
    /// `{range:…}`.
    pub range: Option<f64>,
    /// `{corruptedRange:…}`.
    pub corrupted_range: Option<f64>,
}

/// The selection tags of a raw line, as read before any line is parsed: the first
/// `{variant:…}`, `{version:…}`, `{group:…}` and `{base:…}` of the line, groups above 0 only.
pub(crate) fn selection_tags(line: &str) -> Option<LineSelection> {
    let first = |key: &str| {
        let open = format!("{{{key}:");
        let start = line.find(&open)? + open.len();
        let len = line.get(start..)?.find('}')?;
        line.get(start..start + len)
    };
    let selection = LineSelection {
        variants: first("variant").map(|spec| id_set(spec, false)),
        versions: first("version").map(|spec| id_set(spec, false)),
        groups: first("group").map(|spec| id_set(spec, true)),
        bases: first("base").map(|spec| id_set(spec, false)),
    };
    (selection != LineSelection::default()).then_some(selection)
}

/// Reads and removes a line's markers. `tagged` holds the line's selection tags as read before
/// parsing, which take precedence over the line's own.
pub(crate) fn mark(line: &str, tagged: Option<&LineSelection>) -> Marked {
    let mut marked = Marked::default();
    let mut rest = line;
    let mut text = String::with_capacity(line.len());
    while let Some(open) = rest.find('{') {
        let Some(close) = rest.get(open..).and_then(|tail| tail.find('}')) else {
            break;
        };
        text.push_str(rest.get(..open).unwrap_or_default());
        let body = rest.get(open + 1..open + close).unwrap_or_default();
        let key_len = body
            .find(|c: char| !c.is_ascii_alphabetic())
            .unwrap_or(body.len());
        let (key, value) = body.split_at(key_len);
        apply_tag(
            &mut marked,
            key,
            value.strip_prefix(':').unwrap_or(value),
            tagged,
        );
        rest = rest.get(open + close + 1..).unwrap_or_default();
    }
    if let Some(tagged) = tagged {
        // The line's selection tags read before parsing stand for every tag of their kind.
        let selection = &mut marked.selection;
        let from_tagged = |own: &mut Option<IdSet>, read: &Option<IdSet>| {
            if own.is_some() && read.is_some() {
                own.clone_from(read);
            }
        };
        from_tagged(&mut selection.variants, &tagged.variants);
        from_tagged(&mut selection.versions, &tagged.versions);
        from_tagged(&mut selection.bases, &tagged.bases);
        from_tagged(&mut selection.groups, &tagged.groups);
    }
    text.push_str(rest);
    marked.text = strip_flag_suffixes(&text, &mut marked.flags);
    marked
}

/// Applies one `{key:value}` tag. A selection tag whose kind the line's pre-read tags hold is
/// only marked here, and [`mark`] copies the pre-read set once, however many such tags the line
/// has.
fn apply_tag(marked: &mut Marked, key: &str, value: &str, tagged: Option<&LineSelection>) {
    let selection = &mut marked.selection;
    let read =
        |pick: fn(&LineSelection) -> &Option<IdSet>, positive_only: bool| match tagged.map(pick) {
            Some(Some(_)) => Some(IdSet::new()),
            _ => Some(id_set(value, positive_only)),
        };
    match key {
        "variant" => selection.variants = read(|t| &t.variants, false),
        "version" => selection.versions = read(|t| &t.versions, false),
        "base" => selection.bases = read(|t| &t.bases, false),
        "group" => selection.groups = read(|t| &t.groups, true),
        "tags" => marked.tags.extend(
            value
                .split(|c: char| !(c.is_ascii_alphabetic() || c == '_'))
                .filter(|word| !word.is_empty())
                .map(Box::from),
        ),
        "range" => marked.range = lua_number(value),
        "corruptedRange" => marked.corrupted_range = lua_number(value),
        _ => {
            if let Some(flag) = LineFlag::from_name(key) {
                marked.flags.insert(flag);
            }
        }
    }
}

/// Removes every ` (word)` of lowercase letters, keeping the flags among them.
fn strip_flag_suffixes(text: &str, flags: &mut BTreeSet<LineFlag>) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find(" (") {
        let after = rest.get(at + 2..).unwrap_or_default();
        let len = after
            .find(|c: char| !c.is_ascii_lowercase())
            .unwrap_or(after.len());
        if len > 0 && after.get(len..).is_some_and(|tail| tail.starts_with(')')) {
            out.push_str(rest.get(..at).unwrap_or_default());
            if let Some(flag) = LineFlag::from_name(after.get(..len).unwrap_or_default()) {
                flags.insert(flag);
            }
            rest = after.get(len + 1..).unwrap_or_default();
        } else {
            out.push_str(rest.get(..at + 1).unwrap_or_default());
            rest = rest.get(at + 1..).unwrap_or_default();
        }
    }
    out.push_str(rest);
    out
}

/// `tonumber` of a whole decimal string, exponent allowed, surrounding Lua whitespace allowed.
pub(crate) fn lua_number(text: &str) -> Option<f64> {
    let trimmed = text.trim_matches(is_space);
    let decimal = trimmed
        .chars()
        .all(|c| c.is_ascii_digit() || matches!(c, '.' | 'e' | 'E' | '+' | '-'));
    decimal
        .then(|| trimmed.parse().ok())
        .flatten()
        .filter(|n: &f64| n.is_finite())
}

/// PoB's `round(x, 6)`.
fn round6(x: f64) -> f64 {
    ((x * 1e6) + 0.5).floor() / 1e6
}

/// A number as `%-?%d+%.?%d*` matches it at the start of `s`: its length.
pub(crate) fn number_len(s: &str) -> Option<usize> {
    let sign = usize::from(s.starts_with('-'));
    let tail = s.get(sign..)?;
    let int = tail
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(tail.len());
    if int == 0 {
        return None;
    }
    let after = tail.get(int..)?;
    let Some(frac) = after.strip_prefix('.') else {
        return Some(sign + int);
    };
    let digits = frac
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(frac.len());
    Some(sign + int + 1 + digits)
}

/// One `value(min-max)` roll: where it starts and ends in the line, and its parts.
struct Roll<'a> {
    start: usize,
    end: usize,
    value: &'a str,
    min: &'a str,
    max: &'a str,
}

/// The `value(min-max)` rolls of `line`, left to right, as Lua's `gmatch` finds them.
fn rolls(line: &str) -> Vec<Roll<'_>> {
    let mut found = Vec::new();
    let mut at = 0;
    while at < line.len() {
        match roll_at(line, at) {
            Some(roll) => {
                at = roll.end;
                found.push(roll);
            }
            None => at += hopeless_len(line, at),
        }
    }
    found
}

/// How far past `at` no `%-?%d+…` match can start when one at `at` failed: a match starting
/// inside the sign and integer digits there would end its number where this one did, so it
/// fails alike. At least 1.
fn hopeless_len(line: &str, at: usize) -> usize {
    let s = line.get(at..).unwrap_or_default();
    let sign = usize::from(s.starts_with('-'));
    let digits = s
        .get(sign..)
        .unwrap_or_default()
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(s.len() - sign);
    (sign + digits).max(1)
}

fn roll_at(line: &str, start: usize) -> Option<Roll<'_>> {
    let s = line.get(start..)?;
    let value_len = number_len(s)?;
    let inner = s.get(value_len..)?.strip_prefix('(')?;
    let (min, max) = range_parts(inner)?;
    Some(Roll {
        start,
        end: start + value_len + 1 + min.len() + 1 + max.len() + 1,
        value: s.get(..value_len)?,
        min,
        max,
    })
}

/// Rewrites a line's rolled values to their ranges and returns where the rolls sit: the
/// `value(min-max)` form of advanced copies becomes `(min-max)` with the line's range, unless a
/// value lies outside its range or the rolls sit at different places, when the values stay.
pub(crate) fn resolve_rolls(line: &str) -> (String, Option<f64>) {
    let found = rolls(line);
    if found.is_empty() {
        return (line.to_owned(), None);
    }
    let (mut best_delta, mut best) = (-1.0_f64, -1.0_f64);
    let mut first: Option<f64> = None;
    let mut independent = false;
    let mut out = String::with_capacity(line.len());
    let mut copied = 0;
    for roll in &found {
        let parse = |s: &str| s.parse::<f64>().unwrap_or(0.0);
        let (value, min, max) = (parse(roll.value), parse(roll.min), parse(roll.max));
        let delta = max - min;
        let position = if delta > 0.0 {
            round6((value - min) / delta)
        } else {
            0.5
        };
        independent |= first.is_some_and(|f| f.to_bits() != position.to_bits());
        first.get_or_insert(position);
        if delta > best_delta {
            (best, best_delta) = (position, delta);
        }
        out.push_str(line.get(copied..roll.start).unwrap_or_default());
        if (0.0..=1.0).contains(&best) {
            let sign = if value < 0.0 { "+" } else { "" };
            out.push_str(&format!("{sign}({}-{})", roll.min, roll.max));
        } else {
            out.push_str(roll.value);
        }
        copied = roll.end;
    }
    out.push_str(line.get(copied..).unwrap_or_default());
    if independent {
        return (values_only(line, &found), None);
    }
    (out, (0.0..=1.0).contains(&best).then_some(best))
}

fn values_only(line: &str, found: &[Roll<'_>]) -> String {
    let mut out = String::with_capacity(line.len());
    let mut copied = 0;
    for roll in found {
        out.push_str(line.get(copied..roll.start).unwrap_or_default());
        out.push_str(roll.value);
        copied = roll.end;
    }
    out.push_str(line.get(copied..).unwrap_or_default());
    out
}

/// A `value(min-max)` roll's numbers.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct RollSpan {
    value: f64,
    min: f64,
    max: f64,
}

impl RollSpan {
    /// How wide the roll's range is: `max - min`.
    pub(crate) fn delta(&self) -> f64 {
        self.max - self.min
    }

    /// How far the value is above the minimum.
    pub(crate) fn offset(&self) -> f64 {
        self.value - self.min
    }

    /// Where the value sits in the range, rounded to 6 places; 0.5 for an empty range.
    pub(crate) fn position(&self) -> f64 {
        if self.delta() > 0.0 {
            round6(self.offset() / self.delta())
        } else {
            0.5
        }
    }
}

/// The `value(min-max)` rolls of `line`, left to right.
pub(crate) fn roll_spans(line: &str) -> Vec<RollSpan> {
    let parse = |s: &str| s.parse::<f64>().unwrap_or(0.0);
    rolls(line)
        .iter()
        .map(|roll| RollSpan {
            value: parse(roll.value),
            min: parse(roll.min),
            max: parse(roll.max),
        })
        .collect()
}

pub(crate) fn has_roll(line: &str) -> bool {
    line.match_indices('(').any(|(at, _)| {
        let after_digit = line
            .get(..at)
            .is_some_and(|head| head.ends_with(|c: char| c.is_ascii_digit()));
        after_digit && line.get(at + 1..).and_then(range_parts).is_some()
    })
}

fn range_parts(inner: &str) -> Option<(&str, &str)> {
    let min_len = number_len(inner)?;
    let after_min = inner.get(min_len..)?.strip_prefix('-')?;
    let max_len = number_len(after_min)?;
    after_min.get(max_len..)?.strip_prefix(')')?;
    Some((inner.get(..min_len)?, after_min.get(..max_len)?))
}

/// `line` with each `value(min-max)` roll as its value.
pub(crate) fn roll_values(line: &str) -> String {
    values_only(line, &rolls(line))
}

/// `line` with each number right before a `(` removed (Lua's `gsub("%-?%d+%.?%d*%(", "(")`).
pub(crate) fn drop_values_before_ranges(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut at = 0;
    let mut copied = 0;
    while at < line.len() {
        let rest = line.get(at..).unwrap_or_default();
        match number_len(rest) {
            Some(len) if rest.get(len..).is_some_and(|tail| tail.starts_with('(')) => {
                out.push_str(line.get(copied..at).unwrap_or_default());
                at += len;
                copied = at;
            }
            _ => at += hopeless_len(line, at),
        }
    }
    out.push_str(line.get(copied..).unwrap_or_default());
    out
}

/// Replaces each `value(base)` with its value.
pub(crate) fn drop_base_values(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut at = 0;
    let mut copied = 0;
    while at < line.len() {
        let found = line.get(at..).and_then(|s| {
            let value = number_len(s)?;
            let inner = s.get(value..)?.strip_prefix('(')?;
            let base = number_len(inner)?;
            inner
                .get(base..)?
                .starts_with(')')
                .then_some((value, value + base + 2))
        });
        match found {
            Some((value, len)) => {
                out.push_str(line.get(copied..at + value).unwrap_or_default());
                at += len;
                copied = at;
            }
            None => at += hopeless_len(line, at),
        }
    }
    out.push_str(line.get(copied..).unwrap_or_default());
    out
}

/// Removes advanced copies' enum ranges: a balanced parenthesis holding a `-` and no digit,
/// with the spaces before it (Lua's `gsub("(%s*)(%b())", …)`), in one pass.
pub(crate) fn drop_enum_ranges(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut copied = 0;
    let mut after = 0;
    for (open, close) in balanced_pairs(line.as_bytes(), b'(', b')') {
        if open < after {
            continue;
        }
        let group = line.get(open..=close).unwrap_or_default();
        if group.contains('-') && !group.contains(|c: char| c.is_ascii_digit()) {
            let head = line.get(copied..open).unwrap_or_default();
            out.push_str(head.trim_end_matches(is_space));
            copied = close + 1;
        }
        after = close + 1;
    }
    out.push_str(line.get(copied..).unwrap_or_default());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn has_roll_needs_a_digit_right_before_a_numeric_range() {
        assert!(has_roll("+12(10-15) to Strength"));
        assert!(has_roll("-5(-10--1.5)% x"));
        assert!(!has_roll("+(10-15) to Strength"));
        assert!(!has_roll("12 (10-15)"));
        assert!(!has_roll("12(10-x)"));
        assert!(!has_roll("12(10)"));
    }

    #[test]
    fn enum_ranges_go_with_their_spaces_and_unclosed_parentheses_stay() {
        assert_eq!(drop_enum_ranges("Fire  (Low-High) Res"), "Fire Res");
        assert_eq!(drop_enum_ranges("a (b (c-d) e"), "a (b e");
        assert_eq!(drop_enum_ranges("x ((a-b)(1-2))"), "x ((a-b)(1-2))");
    }

    #[test]
    fn line_tags_read_before_parsing_stand_for_every_tag_of_their_kind() {
        let tagged = selection_tags("{variant:1}{variant:2}x").unwrap();
        let marked = mark("{variant:1}{variant:2}x", Some(&tagged));
        assert_eq!(marked.selection.variants, Some(IdSet::from([1])));
        assert_eq!(
            mark("{variant:2}x", None).selection.variants,
            Some(IdSet::from([2]))
        );
    }

    #[test]
    fn mark_reads_tags_flags_and_selections() {
        let got = mark(
            "{variant:1,2}{tags:life,mana}{range:0.25}{crafted}{bogus}+10 to Life (fractured) (x)",
            None,
        );
        assert_eq!(got.text, "+10 to Life");
        assert_eq!(got.selection.variants, Some([1, 2].into()));
        assert_eq!(got.tags, [Box::from("life"), Box::from("mana")]);
        assert_eq!(got.range, Some(0.25));
        assert_eq!(got.flags, [LineFlag::Crafted, LineFlag::Fractured].into());
    }

    #[test]
    fn mark_prefers_the_selection_read_before_parsing() {
        let tagged = selection_tags("{variant:3}{group:0,2}x").unwrap();
        assert_eq!(tagged.groups, Some([2].into()));
        let got = mark("{variant:1}x", Some(&tagged));
        assert_eq!(got.selection.variants, Some([3].into()));
        assert!(selection_tags("plain").is_none());
        assert_eq!(mark("{range:x}a {unclosed", None).text, "a {unclosed");
    }

    #[test]
    fn mark_reads_version_base_and_positive_group_tags() {
        let got = mark("{version:2}{base:1,4}{group:0,3}x", None);
        assert_eq!(
            got.selection,
            LineSelection {
                variants: None,
                versions: Some([2].into()),
                groups: Some([3].into()),
                bases: Some([1, 4].into()),
            }
        );
        let tagged = selection_tags("{version:5}{base:6}{group:7}x").unwrap();
        assert_eq!(
            mark("{version:1}{base:1}{group:1}x", Some(&tagged)).selection,
            tagged
        );
    }

    #[test]
    fn mark_keeps_parentheses_that_are_not_a_lone_lowercase_word() {
        assert_eq!(
            mark("Adds (1-2) Fire (to foes) (crafted)", None).text,
            "Adds (1-2) Fire (to foes)"
        );
        assert_eq!(mark("Hits (Fire) (x", None).text, "Hits (Fire) (x");
    }

    #[test]
    fn resolve_rolls_reads_decimal_and_fixed_and_narrower_rolls() {
        assert_eq!(
            resolve_rolls("1.5(1.0-2.0)% more"),
            ("(1.0-2.0)% more".to_owned(), Some(0.5))
        );
        assert_eq!(
            resolve_rolls("5(5-5) Life"),
            ("(5-5) Life".to_owned(), Some(0.5))
        );
        assert_eq!(
            resolve_rolls("5(1-9) to 3(1-5)"),
            ("(1-9) to (1-5)".to_owned(), Some(0.5))
        );
    }

    #[test]
    fn resolve_rolls_turns_values_into_a_range_position() {
        let (line, range) = resolve_rolls("Adds 5(1-9) to 30(20-40) Damage");
        assert_eq!(line, "Adds (1-9) to (20-40) Damage");
        assert_eq!(range, Some(0.5));
        let (line, range) = resolve_rolls("-3(-5--1)% to Fire");
        assert_eq!((line.as_str(), range), ("+(-5--1)% to Fire", Some(0.5)));
        assert_eq!(
            resolve_rolls("+10 to Life"),
            ("+10 to Life".to_owned(), None)
        );
    }

    #[test]
    fn resolve_rolls_keeps_values_out_of_range_or_rolled_apart() {
        assert_eq!(
            resolve_rolls("50(1-10)% more"),
            ("50% more".to_owned(), None)
        );
        let (line, range) = resolve_rolls("1(1-9) to 40(20-40)");
        assert_eq!((line.as_str(), range), ("1 to 40", None));
    }

    #[test]
    fn base_values_and_enum_ranges_are_dropped() {
        assert_eq!(drop_base_values("+12(10) to Str 3(x)"), "+12 to Str 3(x)");
        assert_eq!(
            drop_enum_ranges("Cold  (Fire-Cold) Damage (1-2)"),
            "Cold Damage (1-2)"
        );
        assert_eq!(drop_enum_ranges("a ((b)-c) (d"), "a (d");
    }

    #[test]
    fn lua_number_reads_whole_decimal_strings() {
        assert_eq!(lua_number(" 0.5 "), Some(0.5));
        assert_eq!(lua_number("-2"), Some(-2.0));
        assert_eq!(lua_number("1e-06"), Some(1e-6));
        assert_eq!(lua_number("inf"), None);
        assert_eq!(lua_number("."), None);
    }
}
