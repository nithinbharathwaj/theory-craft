//! The small grammars of the lines the reader tells apart: rarity, variant and requirement
//! lines, granted skills and braces.

use crate::text::{is_space, spec_number};

/// `^Rarity: (%a+)`.
pub(super) fn rarity_word(line: &str) -> Option<&str> {
    let rest = line.strip_prefix("Rarity: ")?;
    let len = rest
        .find(|c: char| !c.is_ascii_alphabetic())
        .unwrap_or(rest.len());
    (len > 0).then(|| rest.get(..len)).flatten()
}

/// `^%(%a+`: a line of reminder text.
pub(super) fn is_reminder(line: &str) -> bool {
    line.strip_prefix('(')
        .is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_alphabetic()))
}

/// A `Variant:` value's name: the text after a `{word}` marker, else the whole value.
pub(super) fn variant_name(value: &str) -> &str {
    let mut rest = value;
    while let Some(open) = rest.find('{') {
        let after = rest.get(open + 1..).unwrap_or_default();
        let len = after
            .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
            .unwrap_or(after.len());
        if len > 0
            && let Some(name) = after.get(len..).and_then(|t| t.strip_prefix('}'))
            && !name.is_empty()
        {
            return name;
        }
        rest = after;
    }
    value
}

/// A selection index: a spec number that is a whole number from 0.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the number is whole and within u32, checked first"
)]
pub(super) fn selection_number(value: &str) -> Option<u32> {
    let n = spec_number(value)?;
    (n.fract() == 0.0 && (0.0..=f64::from(u32::MAX)).contains(&n)).then_some(n as u32)
}

/// `^(%d+)%s*=%s*(%d+)$`.
pub(super) fn group_selection(value: &str) -> Option<(u32, u32)> {
    let (group, variant) = value.split_once('=')?;
    let digits = |s: &str| {
        let s = s.trim_matches(is_space);
        (!s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())).then(|| s.parse().ok())?
    };
    let group = group.trim_end_matches(is_space);
    let variant = variant.trim_start_matches(is_space);
    (group.bytes().all(|b| b.is_ascii_digit()) && variant.bytes().all(|b| b.is_ascii_digit()))
        .then(|| Some((digits(group)?, digits(variant)?)))
        .flatten()
}

/// Whether 1-based `id` names an entry of a list of `len`.
pub(super) fn in_list(id: u32, len: usize) -> bool {
    id >= 1 && usize::try_from(id).is_ok_and(|id| id <= len)
}

/// `line` without its `{…}` groups (Lua's `gsub("%b{}", "")`).
pub(super) fn without_braces(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut depth = 0usize;
    let mut pending = String::new();
    for c in line.chars() {
        match c {
            '{' => {
                depth += 1;
                pending.push(c);
            }
            '}' if depth > 0 => {
                depth -= 1;
                pending.push(c);
                if depth == 0 {
                    pending.clear();
                }
            }
            _ if depth > 0 => pending.push(c),
            _ => out.push(c),
        }
    }
    out + &pending
}

/// Whether `line` is the `Grants Skill:` implicit `implicit` with each `(a-b)` range rolled to
/// a whole number.
pub(super) fn skill_line_matches(implicit: &str, line: &str) -> bool {
    let mut rest = line;
    let mut pattern = implicit;
    while !pattern.is_empty() {
        if let Some(len) = range_group(pattern) {
            let digits = rest
                .find(|c: char| !c.is_ascii_digit())
                .unwrap_or(rest.len());
            if digits == 0 {
                return false;
            }
            rest = rest.get(digits..).unwrap_or_default();
            pattern = pattern.get(len..).unwrap_or_default();
            continue;
        }
        let Some(c) = pattern.chars().next() else {
            break;
        };
        let Some(after) = rest.strip_prefix(c) else {
            return false;
        };
        rest = after;
        pattern = pattern.get(c.len_utf8()..).unwrap_or_default();
    }
    rest.is_empty()
}

/// The length of a `(digits-digits)` group at the start of `s`.
fn range_group(s: &str) -> Option<usize> {
    let body = s.strip_prefix('(')?;
    let close = body.find(')')?;
    let (low, high) = body.get(..close)?.split_once('-')?;
    let digits = |part: &str| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
    (digits(low) && digits(high)).then_some(close + 2)
}

/// `^Requires:? Level (%d+)`.
pub(super) fn level_requirement(line: &str) -> Option<f64> {
    let rest = line.strip_prefix("Requires")?;
    let rest = rest
        .strip_prefix(':')
        .unwrap_or(rest)
        .strip_prefix(" Level ")?;
    let len = rest
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(rest.len());
    rest.get(..len).filter(|d| !d.is_empty())?.parse().ok()
}

/// Every `(%d+) ?%(?%a*%)? (%a%a%a)` of a requirements line: the attribute, lowercased, and
/// its value.
pub(super) fn attribute_requirements(line: &str) -> Vec<(String, f64)> {
    let mut found = Vec::new();
    let bytes = line.as_bytes();
    let mut at = 0;
    while at < bytes.len() {
        match attribute_at(line, at) {
            Some((end, attribute, value)) => {
                found.push((attribute, value));
                at = end;
            }
            None => at += 1,
        }
    }
    found
}

fn attribute_at(line: &str, start: usize) -> Option<(usize, String, f64)> {
    let s = line.get(start..)?;
    let digits = s.find(|c: char| !c.is_ascii_digit()).unwrap_or(s.len());
    if digits == 0 {
        return None;
    }
    let mut rest = s.get(digits..)?;
    rest = rest.strip_prefix(' ').unwrap_or(rest);
    rest = rest.strip_prefix('(').unwrap_or(rest);
    let letters = rest
        .find(|c: char| !c.is_ascii_alphabetic())
        .unwrap_or(rest.len());
    rest = rest.get(letters..)?;
    rest = rest.strip_prefix(')').unwrap_or(rest);
    let word = rest.strip_prefix(' ')?.get(..3)?;
    if !word.bytes().all(|b| b.is_ascii_alphabetic()) {
        return None;
    }
    let end = line.len() - rest.len() + 4;
    Some((
        end,
        word.to_ascii_lowercase(),
        s.get(..digits)?.parse().ok()?,
    ))
}
