//! The small grammars of the lines the reader tells apart: rarity, variant and requirement
//! lines, granted skills and braces.

use crate::text::{is_space, spec_number, strip_balanced};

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
    let kept = strip_balanced(line.as_bytes(), b'{', b'}');
    String::from_utf8_lossy(&kept).into_owned()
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

/// Every `(%d+) ?%(?%a*%)? (%a%a%a)` of a requirements line, as Lua's `gmatch` finds them:
/// the attribute, lowercased, and its value.
pub(super) fn attribute_requirements(line: &str) -> Vec<(String, f64)> {
    let mut found = Vec::new();
    let mut at = 0;
    while let Some(s) = line.get(at..).filter(|s| !s.is_empty()) {
        let digits = s.find(|c: char| !c.is_ascii_digit()).unwrap_or(s.len());
        if digits == 0 {
            at += s.chars().next().map_or(1, char::len_utf8);
            continue;
        }
        // A match starting inside the run ends its digits where this one does, so it fails
        // or succeeds alike: the run is tried once.
        match attribute_after(s.get(digits..).unwrap_or_default()) {
            Some((len, word)) => {
                if let Ok(value) = s.get(..digits).unwrap_or_default().parse() {
                    found.push((word.to_ascii_lowercase(), value));
                }
                at += digits + len;
            }
            None => at += digits,
        }
    }
    found
}

/// ` ?%(?%a*%)? (%a%a%a)` at the start of `s`, trying the optional parts as Lua backtracks
/// through them, longest first: the length matched and the attribute word.
fn attribute_after(s: &str) -> Option<(usize, &str)> {
    // Each optional piece is tried taken, then left out. `%a*` takes the whole letter run: a
    // shorter one is followed by a letter, which neither `)` nor ` ` matches.
    let optional =
        |s: &str, c: char| -> &'static [usize] { if s.starts_with(c) { &[1, 0] } else { &[0] } };
    for &space in optional(s, ' ') {
        let s1 = s.get(space..)?;
        for &open in optional(s1, '(') {
            let s2 = s1.get(open..)?;
            let letters = s2
                .find(|c: char| !c.is_ascii_alphabetic())
                .unwrap_or(s2.len());
            let s3 = s2.get(letters..)?;
            for &close in optional(s3, ')') {
                let word = s3
                    .get(close..)
                    .and_then(|t| t.strip_prefix(' '))
                    .and_then(|t| t.get(..3))
                    .filter(|w| w.bytes().all(|b| b.is_ascii_alphabetic()));
                if let Some(word) = word {
                    return Some((space + open + letters + close + 4, word));
                }
            }
        }
    }
    None
}

/// Whether a flask's line is one of its properties as the game shows them:
/// `^Recovers .+ over .+ Seconds?$`, `^Consumes %d+.- of %d+.- Charges on use$` or
/// `^Currently has %d+ Charges$`.
pub(super) fn is_flask_property(line: &str) -> bool {
    let digit_first = |s: &str| s.starts_with(|c: char| c.is_ascii_digit());
    if let Some(rest) = line.strip_prefix("Recovers ") {
        let Some(middle) = rest
            .strip_suffix("Seconds")
            .or_else(|| rest.strip_suffix("Second"))
        else {
            return false;
        };
        return middle
            .get(1..)
            .and_then(|tail| tail.find(" over "))
            .is_some_and(|at| at + 1 + 6 < middle.len());
    }
    if let Some(middle) = line
        .strip_prefix("Consumes ")
        .and_then(|rest| rest.strip_suffix(" Charges on use"))
    {
        return digit_first(middle)
            && middle
                .match_indices(" of ")
                .any(|(at, _)| middle.get(at + 4..).is_some_and(digit_first));
    }
    line.strip_prefix("Currently has ")
        .and_then(|rest| rest.strip_suffix(" Charges"))
        .is_some_and(|digits| !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()))
}

/// Which affix list a line changes the size of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum AffixKind {
    Prefix,
    Suffix,
}

/// The change a lowercased line makes to the affixes allowed: the leftmost
/// `([+-]%d+) (%a+) modifiers? allowed`, when its word is `prefix` or `suffix`. A change too
/// large for an `i64` saturates.
pub(super) fn affix_limit_change(line: &str) -> Option<(AffixKind, i64)> {
    line.match_indices(['+', '-']).find_map(|(at, sign)| {
        let rest = line.get(at + 1..)?;
        let digits = rest
            .find(|c: char| !c.is_ascii_digit())
            .unwrap_or(rest.len());
        let rest = rest.get(digits..)?.strip_prefix(' ')?;
        let word_len = rest
            .find(|c: char| !c.is_ascii_alphabetic())
            .unwrap_or(rest.len());
        let tail = rest.get(word_len..)?.strip_prefix(" modifier")?;
        let tail = tail.strip_prefix('s').unwrap_or(tail);
        if digits == 0 || word_len == 0 || !tail.starts_with(" allowed") {
            return None;
        }
        let magnitude = line
            .get(at + 1..at + 1 + digits)?
            .parse::<i64>()
            .unwrap_or(i64::MAX);
        let change = if sign == "-" { -magnitude } else { magnitude };
        let kind = match rest.get(..word_len)? {
            "prefix" => Some(AffixKind::Prefix),
            "suffix" => Some(AffixKind::Suffix),
            _ => None,
        };
        // The leftmost match decides, whatever its word.
        Some(kind.map(|kind| (kind, change)))
    })?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn attribute_requirements_backtrack_through_the_optional_space_like_lua() {
        let read = |line| attribute_requirements(line);
        // TestItemParse_spec.lua:390 @ 868135ae (Path of Building Community, MIT, see NOTICE)
        assert_eq!(
            read("Requires: Level 78, 89 Str, 89 Dex"),
            [("str".to_owned(), 89.0), ("dex".to_owned(), 89.0)]
        );
        // TestItemParse_spec.lua:240 @ 868135ae
        assert_eq!(
            read("Requires: Level 59, 33 Str, 81 (unmet) Dex"),
            [("str".to_owned(), 33.0), ("dex".to_owned(), 81.0)]
        );
        assert_eq!(read("Requires Level 10 15 Int"), [("int".to_owned(), 15.0)]);
        assert!(read("Requires: Level 90 (unmet)").is_empty());
    }

    #[test]
    fn flask_properties_are_told_from_mod_lines() {
        // TestItemParse_spec.lua @ 868135ae (Path of Building Community, MIT, see NOTICE)
        assert!(is_flask_property("Recovers 1,000 Life over 3 Seconds"));
        assert!(is_flask_property("Recovers 50 Mana over 1 Second"));
        assert!(is_flask_property("Consumes 10 of 75 Charges on use"));
        assert!(is_flask_property(
            "Consumes 15 (augmented) of 60 Charges on use"
        ));
        assert!(is_flask_property("Currently has 75 Charges"));
        assert!(!is_flask_property("Recovers over 3 Seconds"));
        assert!(!is_flask_property("Consumes 10 of all Charges on use"));
        assert!(!is_flask_property("Currently has  Charges"));
        assert!(!is_flask_property("50% increased Life Recovered"));
    }

    #[test]
    fn affix_limit_changes_take_the_leftmost_match_only() {
        let read = affix_limit_change;
        assert_eq!(
            read("+1 prefix modifier allowed"),
            Some((AffixKind::Prefix, 1))
        );
        assert_eq!(
            read("-2 suffix modifiers allowed"),
            Some((AffixKind::Suffix, -2))
        );
        assert_eq!(
            read("x +1 crafted modifier allowed, +1 prefix modifier allowed"),
            None
        );
        assert_eq!(read("+(1-2) prefix modifiers allowed"), None);
        assert_eq!(read("+1 prefix modifiers"), None);
        assert_eq!(
            read("+99999999999999999999 prefix modifiers allowed"),
            Some((AffixKind::Prefix, i64::MAX))
        );
    }

    #[test]
    fn without_braces_keeps_an_unclosed_brace_and_drops_the_groups_after_it() {
        assert_eq!(without_braces("{a{b}c"), "{ac");
        assert_eq!(without_braces("x{y{z}}w}"), "xw}");
    }
}
