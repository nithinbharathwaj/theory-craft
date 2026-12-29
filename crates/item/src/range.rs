//! A mod line's rolls at a range position: the text PoB parses for a line such as
//! `+(10-20) to Strength` at its range, catalyst and corruption scalars.
//!
//! Behaviour reference: Modules/ItemTools.lua itemLib.applyRange, applyValueScalar, formatValue,
//! isZeroValueLine;
//! Modules/Data.lua data.modScalability, data.highPrecisionMods @ 868135ae

use std::collections::BTreeMap;

use tc_core::RequestBudget;
use tc_core::budget::Counter;
use tc_core::calc::pob_math::helpers::{
    always_positive_round, floor_symmetric, round, round_symmetric, round_symmetric_to,
};
use tc_core::calc::pob_math::lua::{self, Conversion, Scalar};
use tc_core::canon::{CanonKey, CanonValue};
use tc_core::model::{ModKind, ModValue, Modifier};
use tc_core::{ModSource, ParseResult};
use tc_data::ModScalability;
use tc_moddb::Precision;

use crate::ItemError;
use crate::modline::number_len;

/// PoB's `data.highPrecisionMods` and `data.defaultHighPrecision`: the decimal digits a mod
/// line keeps when its rolls are not whole.
#[derive(Clone, Debug, Default)]
pub struct HighPrecision {
    digits: BTreeMap<String, Vec<(ModKind, f64)>>,
    default_digits: f64,
    /// The same digits, as `ScaleAddMod` rounds scaled mods with them.
    scaling: Precision,
}

impl HighPrecision {
    /// The table of the data's `high_precision_mods` record:
    /// `{defaultHighPrecision = n, highPrecisionMods = {[name] = {[type] = digits}}}`. Entries
    /// that are not of that shape are left out.
    #[must_use]
    pub fn from_table(table: &CanonValue) -> Self {
        let field = |value: &CanonValue, name: &str| match value {
            CanonValue::Object(fields) => fields.get(&CanonKey::Str(name.to_owned())).cloned(),
            _ => None,
        };
        let default_digits = match field(table, "defaultHighPrecision") {
            Some(CanonValue::Number(n)) => n,
            _ => 0.0,
        };
        let mut digits = BTreeMap::new();
        if let Some(CanonValue::Object(mods)) = field(table, "highPrecisionMods") {
            for (name, kinds) in mods {
                let (CanonKey::Str(name), CanonValue::Object(kinds)) = (name, kinds) else {
                    continue;
                };
                let list: Vec<(ModKind, f64)> = kinds
                    .iter()
                    .filter_map(|(kind, n)| match (kind, n) {
                        (CanonKey::Str(kind), CanonValue::Number(n)) => {
                            Some((ModKind::from_pob(kind)?, *n))
                        }
                        _ => None,
                    })
                    .collect();
                digits.insert(name, list);
            }
        }
        Self {
            digits,
            default_digits,
            scaling: Precision::from_table(table).unwrap_or_default(),
        }
    }

    /// The digits `ScaleAddMod` rounds scaled mods with.
    pub(crate) fn scaling(&self) -> &Precision {
        &self.scaling
    }

    fn of(&self, modifier: &Modifier) -> Option<f64> {
        let kinds = self.digits.get(&modifier.name.to_pob())?;
        kinds
            .iter()
            .find(|(kind, _)| *kind == modifier.kind)
            .map(|&(_, digits)| digits)
    }
}

/// The game data a line's rolls are read with, and the source that parses lines.
pub(crate) struct Rolls<'a> {
    pub scalability: &'a ModScalability,
    pub precision: &'a HighPrecision,
    pub source: &'a dyn ModSource,
}

/// What scales a line's numbers: PoB's `valueScalar` and `baseValueScalar`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Scalars {
    /// The catalyst's or magnitude's scalar.
    pub value: f64,
    /// The corruption's scalar, `{corruptedRange:…}`.
    pub base: Option<f64>,
}

impl Scalars {
    /// Whether either scalar changes a value.
    fn scale(self) -> bool {
        differs(self.value, 1.0) || self.base.is_some_and(|b| differs(b, 1.0))
    }
}

/// Lua's `a ~= b` on numbers.
#[expect(clippy::float_cmp, reason = "PoB compares these exactly")]
fn differs(a: f64, b: f64) -> bool {
    a != b
}

/// Lua's number coercion of a captured numeral.
fn num(text: &str) -> f64 {
    lua::tonumber(Scalar::String(text.as_bytes())).unwrap_or(f64::NAN)
}

/// One `(min-max)` range in a line: where it starts (its sign included), ends, and its parts.
struct Span<'a> {
    start: usize,
    end: usize,
    sign: Option<char>,
    min: &'a str,
    max: &'a str,
}

/// `(min-max)` at the start of `s`: its length, min and max.
fn range_at(s: &str) -> Option<(usize, &str, &str)> {
    let inner = s.strip_prefix('(')?;
    let min_len = number_len(inner)?;
    let after = inner.get(min_len..)?.strip_prefix('-')?;
    let max_len = number_len(after)?;
    after.get(max_len..)?.strip_prefix(')')?;
    Some((
        min_len + max_len + 3,
        inner.get(..min_len)?,
        after.get(..max_len)?,
    ))
}

/// The `([signs]?)%((num)%-(num)%)` matches of `line`, left to right, as `gsub` finds them.
fn spans<'a>(line: &'a str, signs: &[char]) -> Vec<Span<'a>> {
    let mut found = Vec::new();
    let mut at = 0;
    while let Some(rest) = line.get(at..) {
        let Some(c) = rest.chars().next() else { break };
        let signed = signs
            .contains(&c)
            .then(|| range_at(rest.get(1..)?).map(|r| (Some(c), 1, r)))
            .flatten();
        match signed.or_else(|| range_at(rest).map(|r| (None, 0, r))) {
            Some((sign, lead, (len, min, max))) => {
                let end = at + lead + len;
                found.push(Span {
                    start: at,
                    end,
                    sign,
                    min,
                    max,
                });
                at = end;
            }
            None => at += c.len_utf8(),
        }
    }
    found
}

/// `line` with each span replaced by `with`.
fn replace(line: &str, spans: &[Span<'_>], mut with: impl FnMut(&Span<'_>) -> String) -> String {
    let mut out = String::with_capacity(line.len());
    let mut copied = 0;
    for span in spans {
        out.push_str(line.get(copied..span.start).unwrap_or_default());
        out.push_str(&with(span));
        copied = span.end;
    }
    out.push_str(line.get(copied..).unwrap_or_default());
    out
}

/// `gsub("%-(%d+%.?%d*%%) (%a+)", antonymFunc)`, or without the fraction when `fraction` is
/// false: `-10% increased` becomes `10% reduced`.
fn antonyms(line: &str, fraction: bool) -> String {
    let mut out = String::with_capacity(line.len());
    let mut at = 0;
    let mut copied = 0;
    while let Some(rest) = line.get(at..) {
        let Some(c) = rest.chars().next() else { break };
        let found = (c == '-').then(|| antonym_at(rest, fraction)).flatten();
        match found {
            Some((len, number, word)) => {
                out.push_str(line.get(copied..at).unwrap_or_default());
                match ["increased", "reduced", "more", "less"]
                    .iter()
                    .position(|w| *w == word)
                {
                    Some(i) => {
                        let other = ["reduced", "increased", "less", "more"];
                        out.push_str(&format!("{number} {}", other.get(i).unwrap_or(&"")));
                    }
                    None => out.push_str(&format!("-{number} {word}")),
                }
                at += len;
                copied = at;
            }
            None => at += c.len_utf8(),
        }
    }
    out.push_str(line.get(copied..).unwrap_or_default());
    out
}

/// At a `-`: the match's length, its number with `%`, and its word.
fn antonym_at(s: &str, fraction: bool) -> Option<(usize, &str, &str)> {
    let body = s.get(1..)?;
    if !body.starts_with(|c: char| c.is_ascii_digit()) {
        return None;
    }
    let len = if fraction {
        number_len(body)?
    } else {
        body.find(|c: char| !c.is_ascii_digit())
            .filter(|&n| n > 0)?
    };
    let after = body.get(len..)?.strip_prefix("% ")?;
    let word_len = after
        .find(|c: char| !c.is_ascii_alphabetic())
        .unwrap_or(after.len());
    (word_len > 0).then_some(())?;
    Some((
        1 + len + 2 + word_len,
        body.get(..=len)?,
        after.get(..word_len)?,
    ))
}

/// `line` with its numbers (`%-?%d+%.?%d*`) as `#`, and the numbers in order.
fn strip_numbers(line: &str) -> (String, Vec<String>) {
    let mut out = String::with_capacity(line.len());
    let mut values = Vec::new();
    let mut at = 0;
    while let Some(rest) = line.get(at..) {
        let Some(c) = rest.chars().next() else { break };
        match number_len(rest) {
            Some(len) => {
                values.push(rest.get(..len).unwrap_or_default().to_owned());
                out.push('#');
                at += len;
            }
            None => {
                out.push(c);
                at += c.len_utf8();
            }
        }
    }
    (out, values)
}

/// `gsub("+#", "#")`: the scalability key of a stripped line.
fn key(line: &str) -> String {
    line.replace("+#", "#")
}

/// `line` with its `n`-th `#`, 1-based, replaced by `value`.
fn replace_nth(line: &str, n: usize, value: &str) -> String {
    match line.match_indices('#').nth(n.wrapping_sub(1)) {
        Some((at, _)) => format!(
            "{}{value}{}",
            line.get(..at).unwrap_or_default(),
            line.get(at + 1..).unwrap_or_default()
        ),
        None => line.to_owned(),
    }
}

/// How one number is shown: PoB's `precision`, `displayPrecision` and `ifRequired`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Display {
    precision: Option<f64>,
    places: Option<u8>,
    if_required: bool,
}

impl Display {
    /// The display the formats give, each format changing what it names, in order.
    fn of(formats: &[Box<str>]) -> Self {
        let mut d = Self::default();
        for format in formats {
            let (precision, places, if_required) = match &**format {
                "divide_by_two_0dp" => (2.0, Some(0), true),
                "divide_by_three" => (3.0, None, false),
                "divide_by_four" => (4.0, None, false),
                "divide_by_five" => (5.0, None, false),
                "divide_by_six" => (6.0, None, false),
                "divide_by_ten_0dp" | "divide_by_twenty_then_double_0dp" => (10.0, Some(0), false),
                "divide_by_ten_1dp" | "locations_to_metres" => (10.0, Some(1), false),
                "divide_by_ten_1dp_if_required" => (10.0, Some(1), true),
                "divide_by_twelve" => (12.0, None, false),
                "divide_by_fifteen_0dp" => (15.0, Some(0), false),
                "divide_by_twenty" => (20.0, None, false),
                "divide_by_one_hundred" | "divide_by_one_hundred_and_negate" => {
                    (100.0, None, false)
                }
                "divide_by_one_hundred_0dp" => (100.0, Some(0), false),
                "divide_by_one_hundred_1dp" => (100.0, Some(1), false),
                "divide_by_one_hundred_2dp" => (100.0, Some(2), false),
                "divide_by_one_hundred_2dp_if_required" => (100.0, Some(2), true),
                "divide_by_one_thousand"
                | "milliseconds_to_seconds"
                | "milliseconds_to_seconds_halved" => (1000.0, None, false),
                "divide_by_ten_thousand_1dp" => (10000.0, Some(1), false),
                "per_minute_to_per_second" => (60.0, None, false),
                "per_minute_to_per_second_0dp" => (60.0, Some(0), false),
                "per_minute_to_per_second_1dp" => (60.0, Some(1), false),
                "per_minute_to_per_second_2dp" => (60.0, Some(2), false),
                "per_minute_to_per_second_2dp_if_required" => (60.0, Some(2), true),
                "milliseconds_to_seconds_0dp" => (1000.0, Some(0), false),
                "milliseconds_to_seconds_1dp" => (1000.0, Some(1), false),
                "milliseconds_to_seconds_2dp" => (1000.0, Some(2), false),
                "milliseconds_to_seconds_2dp_if_required" => (1000.0, Some(2), true),
                "deciseconds_to_seconds" => (10.0, None, false),
                _ => continue,
            };
            d.precision = Some(precision);
            if places.is_some() {
                d.places = places;
            }
            if if_required {
                d.if_required = true;
            }
        }
        d
    }
}

/// PoB's `itemLib.formatValue`.
fn format_value(value: f64, scalars: Option<Scalars>, display: Display) -> String {
    let precision = display.precision.unwrap_or(1.0);
    let mut value = round_symmetric(value * precision);
    if let Some(Scalars {
        value: scalar,
        base,
    }) = scalars
    {
        if let Some(base) = base.filter(|&b| differs(b, 1.0)) {
            value = always_positive_round(value * base).0;
        }
        if differs(scalar, 1.0) {
            value = floor_symmetric(value * scalar).0;
        }
    }
    value /= precision;
    match display.places {
        Some(places) => {
            value = round_symmetric_to(value, f64::from(places));
            if display.if_required {
                lua::tostring(value)
            } else {
                lua::format(Conversion::Fixed { precision: places }, value)
            }
        }
        None => lua::tostring(round_symmetric_to(
            value,
            f64::from(digits(precision).min(2)),
        )),
    }
}

/// `m_floor(math.log(precision, 10) + 0.001)`.
fn digits(precision: f64) -> u8 {
    let places = lua::floor(lua::log_base(precision, 10.0) + 0.001);
    if places <= 0.0 {
        0
    } else if places >= 2.0 {
        2
    } else {
        1
    }
}

impl Rolls<'_> {
    /// PoB's `itemLib.applyRange(line, range, valueScalar, baseValueScalar)`, `range` a single
    /// position.
    pub(crate) fn apply(
        &self,
        line: &str,
        range: f64,
        scalars: Scalars,
        budget: &mut RequestBudget,
    ) -> Result<String, ItemError> {
        let ranged = replace(line, &spans(line, &['+', '-']), |span| {
            let min = num(span.min);
            let mut value = min + range * (num(span.max) - min);
            if span.sign == Some('-') {
                value = -value;
            }
            let sign = if span.sign == Some('+') && value > 0.0 {
                "+"
            } else {
                ""
            };
            format!("{sign}{}", lua::tostring(value))
        });
        let (stripped, values) = strip_numbers(&antonyms(&ranged, true));
        match self.scalable(&stripped, &values, budget)? {
            Some((mut scaled, mut kept)) => {
                let rules = self.scalability.get(&key(&scaled)).unwrap_or_default();
                for (value, rule) in kept.iter_mut().zip(rules) {
                    let scale = (rule.scalable && scalars.scale()).then_some(scalars);
                    *value = format_value(num(value), scale, Display::of(&rule.formats));
                }
                for value in &kept {
                    scaled = replace_nth(&scaled, 1, value);
                }
                Ok(scaled)
            }
            None => self.apply_unscaled(line, range, scalars, budget),
        }
    }

    /// PoB's `findScalableLine`: the line with as many numbers put back as must be for its
    /// key to have rules, most first, and the numbers left as `#`. Choices of a count are tried
    /// in lexicographic order of their positions, as `checkSubstitutionCombinations` does.
    fn scalable(
        &self,
        stripped: &str,
        values: &[String],
        budget: &mut RequestBudget,
    ) -> Result<Option<(String, Vec<String>)>, ItemError> {
        let n = values.len();
        if n > self.scalability.max_numbers() {
            return Ok(None);
        }
        for count in (1..=n).rev() {
            budget.charge_iter(Counter::Iterations, count)?;
            let mut chosen: Vec<usize> = (0..count).collect();
            loop {
                budget.charge_iter(Counter::Iterations, stripped.len().saturating_add(count))?;
                if let Some(found) = self.substituted(stripped, values, &chosen) {
                    return Ok(Some(found));
                }
                let Some(at) = (0..count)
                    .rev()
                    .find(|&i| chosen.get(i) < Some(&(n - count + i)))
                else {
                    break;
                };
                let first = chosen.get(at).map_or(0, |&i| i + 1);
                for (offset, slot) in chosen.iter_mut().skip(at).enumerate() {
                    *slot = first + offset;
                }
            }
        }
        Ok(self
            .scalability
            .get(&key(stripped))
            .map(|_| (stripped.to_owned(), values.to_vec())))
    }

    /// The line with the `chosen` numbers put back, and the numbers left, if its key has
    /// rules.
    fn substituted(
        &self,
        stripped: &str,
        values: &[String],
        chosen: &[usize],
    ) -> Option<(String, Vec<String>)> {
        let mut line = stripped.to_owned();
        for (put, &index) in chosen.iter().enumerate() {
            let value = values.get(index).map_or("", String::as_str);
            line = replace_nth(&line, index + 1 - put, value);
        }
        self.scalability.get(&key(&line))?;
        let rest = (0..values.len())
            .filter(|i| !chosen.contains(i))
            .filter_map(|i| values.get(i).cloned())
            .collect();
        Some((line, rest))
    }

    /// The rest of `applyRange` when no rules cover the line: rolls rounded to whole numbers,
    /// or to the precision of the mods the line parses into, then scaled.
    fn apply_unscaled(
        &self,
        line: &str,
        range: f64,
        scalars: Scalars,
        budget: &mut RequestBudget,
    ) -> Result<String, ItemError> {
        let mut whole = true;
        let test = if line.contains('-') {
            let rounded = replace(line, &spans(line, &['+']), |span| {
                let min = num(span.min);
                let exact = min + range * (num(span.max) - min);
                let value = lua::floor(exact + 0.5);
                whole &= !differs(value, exact);
                let sign = if value < 0.0 {
                    ""
                } else {
                    span.sign.map_or("", |_| "+")
                };
                format!("{sign}{}", lua::tostring(value))
            });
            antonyms(&rounded, false)
        } else {
            line.to_owned()
        };
        if whole && !scalars.scale() {
            return Ok(test);
        }
        let mut precision = None;
        if let Some(ParseResult {
            mods: Some(mods),
            extra: None,
        }) = self.source.parse(&test, budget).map_err(ItemError::Parse)?
        {
            for modifier in &mods {
                let inner = match &modifier.value {
                    ModValue::Table(table) => table.nested_mod().unwrap_or(modifier),
                    _ => modifier,
                };
                if matches!(inner.value, ModValue::Number(_))
                    && let Some(digits) = self.precision.of(inner)
                {
                    precision = Some(digits);
                }
            }
        }
        if precision.is_none() && has_decimal(line) {
            precision = Some(self.precision.default_digits);
        }
        let ranges = spans(line, &['+']);
        let power = lua::pow(10.0, precision.unwrap_or(0.0));
        let rounded = replace(line, &ranges, |span| {
            let min = num(span.min);
            let value = lua::floor((min + range * (num(span.max) - min)) * power + 0.5) / power;
            let sign = if value < 0.0 {
                ""
            } else {
                span.sign.map_or("", |_| "+")
            };
            format!("{sign}{}", lua::tostring(value))
        });
        let line = antonyms(&rounded, false);
        let numbers = if ranges.is_empty() && has_loose_number(&line) {
            1
        } else {
            ranges.len()
        };
        Ok(apply_value_scalar(&line, scalars, numbers, precision))
    }
}

/// `line:match("(%d+%.%d*)")`.
fn has_decimal(line: &str) -> bool {
    line.char_indices().any(|(at, c)| {
        c.is_ascii_digit() && line.get(at + 1..).is_some_and(|rest| rest.starts_with('.'))
    })
}

/// `line:match("(%d+%.?%d*)%%? ")`: a number followed by a space, or by `%` and a space.
fn has_loose_number(line: &str) -> bool {
    let mut at = 0;
    while let Some(rest) = line.get(at..) {
        let Some(c) = rest.chars().next() else { break };
        if c.is_ascii_digit() {
            if let Some(len) = number_len(rest) {
                let after = rest.get(len..).unwrap_or_default();
                if after.starts_with(' ') || after.starts_with("% ") {
                    return true;
                }
            }
            // A shorter match ends at a digit, never before a space, and a match from inside
            // the run of digits ends where the run's own does.
            at += rest
                .find(|c: char| !c.is_ascii_digit())
                .unwrap_or(rest.len());
            continue;
        }
        at += c.len_utf8();
    }
    false
}

/// PoB's `itemLib.applyValueScalar`: the first `numbers` numbers of `line` scaled.
fn apply_value_scalar(
    line: &str,
    scalars: Scalars,
    numbers: usize,
    precision: Option<f64>,
) -> String {
    if !scalars.scale() {
        return line.to_owned();
    }
    let mut out = String::with_capacity(line.len());
    let mut done = 0;
    let mut at = 0;
    let mut copied = 0;
    while done < numbers
        && let Some(rest) = line.get(at..)
    {
        let Some(c) = rest.chars().next() else { break };
        let digits = rest
            .find(|c: char| !c.is_ascii_digit())
            .unwrap_or(rest.len());
        if digits == 0 {
            at += c.len_utf8();
            continue;
        }
        let found = match precision {
            Some(places) => {
                let len = number_len(rest).unwrap_or(digits);
                let power = lua::pow(10.0, places);
                let mut value = num(rest.get(..len).unwrap_or_default());
                if let Some(base) = scalars.base {
                    value = round(value * base * power) / power;
                }
                value = lua::floor(value * scalars.value * power) / power;
                Some((len, lua::tostring(value)))
            }
            None => {
                // `(%d+)([^%.])`: the digits then a character that is not a point; before a
                // point or the end, Lua backtracks to take the last digit as that character.
                let whole = match rest.get(digits..).and_then(|t| t.chars().next()) {
                    Some(s) if s != '.' => Some((digits, s)),
                    _ if digits > 1 => rest
                        .get(digits - 1..)
                        .and_then(|t| t.chars().next())
                        .map(|s| (digits - 1, s)),
                    _ => None,
                };
                whole.map(|(len, s)| {
                    let mut value = num(rest.get(..len).unwrap_or_default());
                    if let Some(base) = scalars.base {
                        value = round(value * base);
                    }
                    value = lua::floor(value * scalars.value + 0.001);
                    (len + s.len_utf8(), format!("{}{s}", lua::tostring(value)))
                })
            }
        };
        match found {
            Some((len, text)) => {
                out.push_str(line.get(copied..at).unwrap_or_default());
                out.push_str(&text);
                at += len;
                copied = at;
                done += 1;
            }
            None => at += digits,
        }
    }
    out.push_str(line.get(copied..).unwrap_or_default());
    out
}

/// PoB's `itemLib.isZeroValueLine`: a line whose rolls came to zero.
pub(crate) fn is_zero_value(line: &str) -> bool {
    let zero_at = |s: &str| {
        let s = s.strip_prefix('+').unwrap_or(s);
        s.strip_prefix('0')
            .is_some_and(|t| t.strip_prefix('%').unwrap_or(t).starts_with(' '))
    };
    let inner = line
        .match_indices(' ')
        .any(|(at, _)| line.get(at + 1..).is_some_and(zero_at));
    zero_at(line)
        || (inner && !has_zero_to(line, false) && !has_zero_to(line, true))
        || line.contains(" 0-0 ")
        || line.contains(" 0 to 0 ")
}

/// `0 to [1-9]`, or with `percent`, `0%% to %d+%%`.
fn has_zero_to(line: &str, percent: bool) -> bool {
    let lead = if percent { "0% to " } else { "0 to " };
    line.match_indices(lead).any(|(at, _)| {
        let rest = line.get(at + lead.len()..).unwrap_or_default();
        if percent {
            let digits = rest
                .find(|c: char| !c.is_ascii_digit())
                .unwrap_or(rest.len());
            digits > 0 && rest.get(digits..).is_some_and(|t| t.starts_with('%'))
        } else {
            rest.starts_with(|c: char| ('1'..='9').contains(&c))
        }
    })
}

/// Whether `line` has a `(min-max)` range: `%((%-?%d+%.?%d*)%-(%-?%d+%.?%d*)%)`.
#[must_use]
pub fn has_range(line: &str) -> bool {
    !spans(line, &[]).is_empty()
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use tc_core::budget::BudgetLimits;
    use tc_core::model::{KeywordFlags, ModFlags, ModName};

    use super::*;

    /// A mod source answering from a table; every other line has no answer.
    struct Answers(BTreeMap<&'static str, &'static str>);

    impl ModSource for Answers {
        fn parse(
            &self,
            line: &str,
            _: &mut RequestBudget,
        ) -> Result<Option<ParseResult>, tc_core::Error> {
            Ok(self.0.get(line).map(|name| ParseResult {
                mods: Some(vec![Modifier {
                    name: ModName::from_pob(name),
                    kind: ModKind::Base,
                    value: ModValue::Number(1.0),
                    flags: ModFlags::empty(),
                    keyword_flags: KeywordFlags::empty(),
                    source: None,
                    tags: Box::default(),
                    hidden_tags: Default::default(),
                    source_slot: None,
                    parsed_line: None,
                }]),
                extra: None,
            }))
        }
    }

    fn scalability(rules: &str) -> ModScalability {
        let table = tc_core::canon::decode(rules.as_bytes()).unwrap();
        ModScalability::from_canon(&table).unwrap()
    }

    fn precision() -> HighPrecision {
        let table = tc_core::canon::decode(
            br#"{"defaultHighPrecision":1,"highPrecisionMods":{"Foo":{"BASE":2}}}"#,
        )
        .unwrap();
        HighPrecision::from_table(&table)
    }

    const PLAIN: Scalars = Scalars {
        value: 1.0,
        base: None,
    };

    fn apply(rules: &str, line: &str, range: f64, scalars: Scalars) -> String {
        let scalability = scalability(rules);
        let precision = precision();
        let source = Answers(BTreeMap::from([
            ("+13 to Strength", "Str"),
            ("+1 to Foo", "Foo"),
        ]));
        let rolls = Rolls {
            scalability: &scalability,
            precision: &precision,
            source: &source,
        };
        rolls
            .apply(line, range, scalars, &mut RequestBudget::default())
            .unwrap()
    }

    /// No value rules, as canon writes an empty table.
    const NONE: &str = r#"{"$t":"empty"}"#;

    const STRENGTH: &str = r#"{"~2 to Strength":[{"isScalable":true}]}"#;

    #[test]
    fn a_line_with_rules_rounds_its_rolls_half_away_from_zero() {
        assert_eq!(
            apply(STRENGTH, "+(10-20) to Strength", 0.5, PLAIN),
            "+15 to Strength"
        );
        let armour = r#"{"~2% increased Armour":[{"isScalable":true}]}"#;
        let got = apply(armour, "(10-15)% increased Armour", 0.5, PLAIN);
        assert_eq!(got, "13% increased Armour");
    }

    #[test]
    fn a_negative_roll_takes_the_antonym() {
        let fire = r#"{"~2% reduced Fire":[{"isScalable":true}]}"#;
        assert_eq!(
            apply(fire, "-(10-20)% increased Fire", 0.5, PLAIN),
            "15% reduced Fire"
        );
    }

    #[test]
    fn formats_divide_and_show_the_value() {
        let regen = r#"{"Regenerate ~2 Life per second":[{"isScalable":true,"formats":["per_minute_to_per_second"]}]}"#;
        let regen = regen.replace("~2 Life", "# Life");
        let got = apply(&regen, "Regenerate (1-2) Life per second", 0.5, PLAIN);
        assert_eq!(got, "Regenerate 1.5 Life per second");
        let shown = r#"{"x ~2":[{"isScalable":true,"formats":["divide_by_one_hundred_2dp"]}]}"#;
        let shown = shown.replace("x ~2", "x #");
        assert_eq!(apply(&shown, "x (1-1)", 1.0, PLAIN), "x 1.00");
    }

    #[test]
    fn scalars_scale_only_scalable_numbers() {
        let catalyst = Scalars {
            value: 1.2,
            base: None,
        };
        assert_eq!(
            apply(STRENGTH, "+(10-20) to Strength", 1.0, catalyst),
            "+24 to Strength"
        );
        let fixed = r#"{"~2 to Strength":[{"isScalable":false}]}"#;
        assert_eq!(
            apply(fixed, "+(10-20) to Strength", 1.0, catalyst),
            "+20 to Strength"
        );
    }

    #[test]
    fn numbers_are_put_back_until_a_line_has_rules() {
        let rules =
            r#"{"Adds 5 to ~2 Fire Damage":[{"isScalable":true}]}"#.replace("~2 Fire", "# Fire");
        let got = apply(&rules, "Adds (5-5) to (10-10) Fire Damage", 0.5, PLAIN);
        assert_eq!(got, "Adds 5 to 10 Fire Damage");
    }

    #[test]
    fn a_line_without_rules_rounds_to_its_mods_precision() {
        assert_eq!(
            apply(NONE, "+(10-20) to Strength", 0.5, PLAIN),
            "+15 to Strength"
        );
        assert_eq!(
            apply(NONE, "+(10-20) to Strength", 0.25, PLAIN),
            "+13 to Strength"
        );
        assert_eq!(apply(NONE, "+(1-2) to Foo", 0.25, PLAIN), "+1.25 to Foo");
        assert_eq!(apply(NONE, "+(1-2) to Bar", 0.25, PLAIN), "+1 to Bar");
        let doubled = Scalars {
            value: 2.0,
            base: None,
        };
        assert_eq!(apply(NONE, "+(10-20) to Bar", 1.0, doubled), "+40 to Bar");
    }

    #[test]
    fn value_scalar_without_precision_backtracks_before_a_point() {
        let doubled = Scalars {
            value: 2.0,
            base: None,
        };
        assert_eq!(
            apply_value_scalar("Gain 12.5 x", doubled, 1, None),
            "Gain 22.5 x"
        );
        assert_eq!(
            apply_value_scalar("Gain 12 x 3 y", doubled, 1, None),
            "Gain 24 x 3 y"
        );
        assert_eq!(
            apply_value_scalar("Gain 1.5 x", doubled, 1, Some(1.0)),
            "Gain 3 x"
        );
    }

    #[test]
    fn zero_value_lines_are_recognised() {
        assert!(is_zero_value("+0 to Strength"));
        assert!(is_zero_value("Adds 0 to 0 Fire Damage"));
        assert!(!is_zero_value("Adds 0 to 5 Fire Damage"));
        assert!(!is_zero_value("+10 to Strength"));
        assert!(is_zero_value("Gain 0% Life"));
        assert!(!is_zero_value("Gain 0% to 5% Life"));
        assert!(is_zero_value("Gain 0% to x Life"));
    }

    #[test]
    fn ranges_are_found_as_lua_patterns_find_them() {
        assert!(has_range("+(-5--1)% to Fire"));
        assert!(!has_range("(a-b) and (5-)"));
        assert_eq!(antonyms("-5% more x -y", false), "5% less x -y");
        assert_eq!(antonyms("-5.5% faster", true), "-5.5% faster");
        let (stripped, values) = strip_numbers("+12 to -3.5 x-");
        assert_eq!(
            (stripped.as_str(), values),
            ("+# to # x-", vec!["12".into(), "-3.5".into()])
        );
    }

    #[test]
    fn a_line_with_more_numbers_than_any_rule_skips_the_search() {
        let scalability = scalability(STRENGTH);
        let precision = precision();
        let source = Answers(BTreeMap::new());
        let rolls = Rolls {
            scalability: &scalability,
            precision: &precision,
            source: &source,
        };
        let line = "1 ".repeat(64);
        let limits = BudgetLimits::default().with(Counter::Iterations, 1 << 12);
        let mut budget = RequestBudget::new(limits);
        let got = rolls.apply(&line, 1.0, PLAIN, &mut budget).unwrap();
        assert_eq!(got, line);
        let few = "1 ".repeat(2);
        let got = rolls.apply(&few, 1.0, PLAIN, &mut RequestBudget::new(limits));
        assert_eq!(got.unwrap(), few);
    }

    #[test]
    fn high_precision_from_table_leaves_out_entries_of_another_shape() {
        let empty = HighPrecision::from_table(&CanonValue::Number(1.0));
        assert!(empty.digits.is_empty());
        assert_eq!(empty.default_digits.to_bits(), 0.0_f64.to_bits());
        let table = tc_core::canon::decode(
            br#"{"defaultHighPrecision":"x","highPrecisionMods":{"Aaa":3,"Bar":{"NOPE":2,"BASE":"x","INC":1}}}"#,
        )
        .unwrap();
        let got = HighPrecision::from_table(&table);
        let want = BTreeMap::from([("Bar".to_owned(), vec![(ModKind::Inc, 1.0)])]);
        assert_eq!((got.digits, got.default_digits), (want, 0.0));
    }

    #[test]
    fn display_of_each_format_sets_its_divisor_places_and_if_required() {
        #[rustfmt::skip]
        let cases = [
            ("divide_by_two_0dp", 2.0, Some(0), true), ("divide_by_three", 3.0, None, false),
            ("divide_by_four", 4.0, None, false), ("divide_by_five", 5.0, None, false),
            ("divide_by_six", 6.0, None, false), ("divide_by_ten_0dp", 10.0, Some(0), false),
            ("divide_by_twenty_then_double_0dp", 10.0, Some(0), false),
            ("divide_by_ten_1dp", 10.0, Some(1), false), ("locations_to_metres", 10.0, Some(1), false),
            ("divide_by_ten_1dp_if_required", 10.0, Some(1), true),
            ("divide_by_twelve", 12.0, None, false), ("divide_by_fifteen_0dp", 15.0, Some(0), false),
            ("divide_by_twenty", 20.0, None, false), ("divide_by_one_hundred", 100.0, None, false),
            ("divide_by_one_hundred_and_negate", 100.0, None, false),
            ("divide_by_one_hundred_0dp", 100.0, Some(0), false),
            ("divide_by_one_hundred_1dp", 100.0, Some(1), false),
            ("divide_by_one_hundred_2dp", 100.0, Some(2), false),
            ("divide_by_one_hundred_2dp_if_required", 100.0, Some(2), true),
            ("divide_by_one_thousand", 1000.0, None, false),
            ("milliseconds_to_seconds", 1000.0, None, false),
            ("milliseconds_to_seconds_halved", 1000.0, None, false),
            ("divide_by_ten_thousand_1dp", 10000.0, Some(1), false),
            ("per_minute_to_per_second", 60.0, None, false),
            ("per_minute_to_per_second_0dp", 60.0, Some(0), false),
            ("per_minute_to_per_second_1dp", 60.0, Some(1), false),
            ("per_minute_to_per_second_2dp", 60.0, Some(2), false),
            ("per_minute_to_per_second_2dp_if_required", 60.0, Some(2), true),
            ("milliseconds_to_seconds_0dp", 1000.0, Some(0), false),
            ("milliseconds_to_seconds_1dp", 1000.0, Some(1), false),
            ("milliseconds_to_seconds_2dp", 1000.0, Some(2), false),
            ("milliseconds_to_seconds_2dp_if_required", 1000.0, Some(2), true),
            ("deciseconds_to_seconds", 10.0, None, false),
        ];
        for (format, precision, places, if_required) in cases {
            let want = Display {
                precision: Some(precision),
                places,
                if_required,
            };
            assert_eq!(Display::of(&[format.into()]), want, "{format}");
        }
        let formats = [
            "divide_by_ten_1dp_if_required",
            "divide_by_three",
            "unknown",
        ]
        .map(Box::from);
        let want = Display {
            precision: Some(3.0),
            places: Some(1),
            if_required: true,
        };
        assert_eq!(Display::of(&formats), want);
    }

    #[test]
    fn format_value_scales_then_shows_places_or_up_to_two_digits() {
        let scaled = Scalars {
            value: 1.5,
            base: Some(2.0),
        };
        assert_eq!(format_value(10.0, Some(scaled), Display::default()), "30");
        let places = |if_required| Display {
            precision: Some(10.0),
            places: Some(2),
            if_required,
        };
        assert_eq!(format_value(1.5, None, places(true)), "1.5");
        assert_eq!(format_value(1.5, None, places(false)), "1.50");
        let precise = |precision| Display {
            precision: Some(precision),
            ..Display::default()
        };
        assert_eq!(format_value(1.2367, None, precise(1000.0)), "1.24");
        assert_eq!(format_value(1.26, None, precise(10.0)), "1.3");
    }

    #[test]
    fn value_scalars_scale_the_first_numbers_as_lua_matches_them() {
        assert!(has_loose_number("5 to x") && has_loose_number("1.5% more"));
        assert!(!has_loose_number("x5") && !has_loose_number("5%"));
        let scaled = Scalars {
            value: 1.5,
            base: Some(2.0),
        };
        assert_eq!(
            apply_value_scalar("10 to x", scaled, 1, Some(1.0)),
            "30 to x"
        );
        assert_eq!(apply_value_scalar("x 3 y", scaled, 1, None), "x 9 y");
        let plain = Scalars {
            value: 1.5,
            base: None,
        };
        assert_eq!(apply_value_scalar("x 25", plain, 1, None), "x 35");
        assert_eq!(apply_value_scalar("x 5 6 7", plain, 1, None), "x 7 6 7");
        assert_eq!(apply_value_scalar("x 5", plain, 1, None), "x 5");
    }
}
