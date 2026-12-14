//! Item text before it is read: cleaning, splitting into lines, and the small grammars of its
//! lines (`Name: value` specs, numbers, id lists).
//!
//! Behaviour reference: Modules/Common.lua sanitiseText, escapeGGGString; Classes/Item.lua
//! specToNumber, parseItemSpec, parseIdSpec, ItemClass:ParseRaw § line split @ 868135ae

use crate::model::IdSet;

/// Lua's `%s`.
pub(crate) const fn is_space(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\r' | '\x0b' | '\x0c')
}

/// The replacements cleaning makes, in order, each over the whole text.
const REPLACEMENTS: [(&[u8], &[u8]); 16] = [
    (b"\xe2\x80\x90", b"-"),
    (b"\xe2\x80\x91", b"-"),
    (b"\xe2\x80\x92", b"-"),
    (b"\xe2\x80\x93", b"-"),
    (b"\xe2\x80\x94", b"-"),
    (b"\xe2\x80\x95", b"-"),
    (b"\xe2\x88\x92", b"-"),
    (b"\xe2\x80\xa2", b""),
    (b"\xc3\xa4", b"a"),
    (b"\xc3\xb6", b"o"),
    (b"\xc3\xad", b"i"),
    (b"\xc3\xb3", b"o"),
    (b"\x96", b"-"),
    (b"\x97", b"-"),
    (b"\xe4", b"a"),
    (b"\xf6", b"o"),
];

/// The bullet's replacement also takes one space after it.
const BULLET: &[u8] = b"\xe2\x80\xa2";

/// Cleans item text as PoB does when an item is read: text holding a byte above 127 or a `<`
/// loses its balanced `<…>` markup, dashes become `-`, a few accented letters lose their accent,
/// and every other byte above 127 becomes `?`. The result is ASCII when cleaning applies.
pub(crate) fn sanitise(text: &[u8]) -> Vec<u8> {
    if !text.iter().any(|&b| b >= 0x80 || b == b'<') {
        return text.to_vec();
    }
    let mut out = strip_balanced_markup(text);
    for (from, to) in REPLACEMENTS {
        out = replace_bytes(&out, from, to);
    }
    for b in &mut out {
        if *b >= 0x80 {
            *b = b'?';
        }
    }
    out
}

/// Every `from` in `text` replaced by `to`, left to right; a bullet also takes one space after it.
fn replace_bytes(text: &[u8], from: &[u8], to: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len());
    let mut rest = text;
    while let Some((&first, tail)) = rest.split_first() {
        if let Some(after) = rest.strip_prefix(from) {
            out.extend_from_slice(to);
            rest = match after.split_first() {
                Some((b' ', spaced)) if from == BULLET => spaced,
                _ => after,
            };
        } else {
            out.push(first);
            rest = tail;
        }
    }
    out
}

/// Removes every balanced `<…>` (Lua's `%b<>`), scanning left to right.
fn strip_balanced_markup(text: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len());
    let mut i = 0;
    while let Some(&b) = text.get(i) {
        if b == b'<'
            && let Some(end) = balanced_end(text, i)
        {
            i = end + 1;
            continue;
        }
        out.push(b);
        i += 1;
    }
    out
}

/// The index of the `>` that closes the `<` at `start`, if any.
fn balanced_end(text: &[u8], start: usize) -> Option<usize> {
    let mut depth = 0usize;
    for (offset, &b) in text.get(start..)?.iter().enumerate() {
        match b {
            b'<' => depth += 1,
            b'>' => {
                depth -= 1;
                if depth == 0 {
                    return Some(start + offset);
                }
            }
            _ => {}
        }
    }
    None
}

/// The text's non-blank lines, each trimmed of Lua whitespace.
pub(crate) fn lines(text: &str) -> impl Iterator<Item = &str> {
    text.split('\n')
        .map(|line| line.trim_matches(is_space))
        .filter(|line| !line.is_empty())
}

/// Removes the game's markup from a line: `<tag>{text}` becomes `text`, `[Term]` becomes `Term`
/// and `[Term|Shown]` becomes `Shown`.
pub(crate) fn unescape(line: &str) -> String {
    let tagged = replace_all(line, tagged_text);
    let plain = replace_all(&tagged, bracketed_term);
    replace_all(&plain, aliased_term)
}

/// Applies `matcher` at every position left to right, as a Lua `gsub` does: where it matches,
/// it gives the length matched and the replacement.
fn replace_all<'a>(text: &'a str, matcher: fn(&'a str) -> Option<(usize, &'a str)>) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        if let Some((len, with)) = matcher(rest) {
            out.push_str(with);
            rest = rest.get(len..).unwrap_or_default();
        } else {
            out.push(c);
            rest = rest.get(c.len_utf8()..).unwrap_or_default();
        }
    }
    out
}

/// `<[^>]+>{([^}]+)}` at the start of `s`.
fn tagged_text(s: &str) -> Option<(usize, &str)> {
    let tag_end = s.strip_prefix('<')?.find('>')? + 1;
    let body = s.get(tag_end + 1..)?.strip_prefix('{')?;
    let close = body.find('}')?;
    (tag_end > 1 && close > 0).then(|| (tag_end + 2 + close + 1, body.get(..close).unwrap_or("")))
}

/// `%[([^|%]]+)%]` at the start of `s`.
fn bracketed_term(s: &str) -> Option<(usize, &str)> {
    let body = s.strip_prefix('[')?;
    let end = body.find(['|', ']'])?;
    (end > 0 && body.get(end..)?.starts_with(']')).then(|| (end + 2, body.get(..end).unwrap_or("")))
}

/// `%[[^|]+|([^|]+)%]` at the start of `s`: the shown text runs to the last `]` before the next
/// `|` or the end.
fn aliased_term(s: &str) -> Option<(usize, &str)> {
    let body = s.strip_prefix('[')?;
    let bar = body.find('|')?;
    let after = body.get(bar + 1..)?;
    let run = after.find('|').unwrap_or(after.len());
    let close = after.get(..run)?.rfind(']')?;
    (bar > 0 && close > 0).then(|| (1 + bar + 1 + close + 1, after.get(..close).unwrap_or("")))
}

/// A `Name: value` line, or `Requires <Word> value`: the name and the value.
pub(crate) fn spec(line: &str) -> Option<(&str, &str)> {
    let run = line
        .find(|c: char| !(c.is_ascii_alphabetic() || matches!(c, ' ' | '(' | ')')))
        .unwrap_or(line.len());
    let rest = line.get(run..).unwrap_or("");
    let named = if run == 0 {
        None
    } else if rest.starts_with(":: ") && rest.len() > 3 {
        Some((line.get(..=run)?, rest.get(3..)?))
    } else if rest.starts_with(": ") && rest.len() > 2 {
        Some((line.get(..run)?, rest.get(2..)?))
    } else {
        None
    };
    match named {
        Some(("Class:", value)) => Some(("Requires Class", value)),
        Some(named) => Some(named),
        None => requires(line),
    }
}

/// `^(Requires %a+) (.+)$`.
fn requires(line: &str) -> Option<(&str, &str)> {
    let word = line.strip_prefix("Requires ")?;
    let len = word
        .find(|c: char| !c.is_ascii_alphabetic())
        .unwrap_or(word.len());
    let value = word.get(len..)?.strip_prefix(' ')?;
    (len > 0 && !value.is_empty()).then(|| (line.get(..9 + len).unwrap_or(line), value))
}

/// The number a spec value starts with, as PoB reads it: an optional sign, then digits and dots
/// that must form one number.
pub(crate) fn spec_number(value: &str) -> Option<f64> {
    let signed = usize::from(value.starts_with(['+', '-']));
    let len = value
        .get(signed..)?
        .find(|c: char| !(c.is_ascii_digit() || c == '.'))
        .map_or(value.len(), |end| end + signed);
    if len == signed {
        return None;
    }
    value
        .get(..len)?
        .parse()
        .ok()
        .filter(|n: &f64| n.is_finite())
}

/// The ids of an id list such as `1,3`: every run of digits, or only those above 0 when
/// `positive_only`. Ids too large to select anything are left out.
pub(crate) fn id_set(spec: &str, positive_only: bool) -> IdSet {
    spec.split(|c: char| !c.is_ascii_digit())
        .filter(|digits| !digits.is_empty())
        .filter_map(|digits| digits.parse::<u32>().ok())
        .filter(|&id| !positive_only || id > 0)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitise_leaves_plain_ascii_without_markup_alone() {
        assert_eq!(sanitise(b"+5 to Strength"), b"+5 to Strength");
    }

    #[test]
    fn sanitise_strips_markup_replaces_dashes_and_accents_and_masks_the_rest() {
        let text = "<b>Kaom\u{2019}s</b> \u{2013} M\u{f6}rder \u{2022} x <unclosed".as_bytes();
        assert_eq!(sanitise(text), b"Kaom???s - Morder x <unclosed");
        assert_eq!(sanitise(b"a<<b>c>d"), b"ad");
        assert_eq!(sanitise(b"\x96\xff"), b"-?");
    }

    #[test]
    fn lines_trims_lua_whitespace_and_drops_blank_lines() {
        let got: Vec<&str> = lines("  Rarity: RARE\r\n\n\t \nName  \n").collect();
        assert_eq!(got, ["Rarity: RARE", "Name"]);
    }

    #[test]
    fn unescape_removes_tags_and_term_links() {
        assert_eq!(unescape("<rgb>{Fire} damage"), "Fire damage");
        assert_eq!(
            unescape("[Ignite] and [Shock|Shocked] foes"),
            "Ignite and Shocked foes"
        );
        assert_eq!(unescape("[a|b] [] [|x] <>{y}"), "b] [ [|x] <>{y}");
    }

    #[test]
    fn spec_reads_named_values_class_and_requires_lines() {
        assert_eq!(spec("Item Level: 82"), Some(("Item Level", "82")));
        assert_eq!(
            spec("Quality (Life Modifiers): +20%"),
            Some(("Quality (Life Modifiers)", "+20%"))
        );
        assert_eq!(spec("Class:: Warrior"), Some(("Requires Class", "Warrior")));
        assert_eq!(
            spec("Requires Class Monk"),
            Some(("Requires Class", "Monk"))
        );
        assert_eq!(spec("+5 to Strength"), None);
        assert_eq!(
            spec("Grants Skill: Level 5 Fireball"),
            Some(("Grants Skill", "Level 5 Fireball"))
        );
        assert_eq!(spec("Name:"), None);
        assert_eq!(spec("Requires Level"), None);
    }

    #[test]
    fn spec_number_reads_a_leading_signed_number() {
        assert_eq!(spec_number("20"), Some(20.0));
        assert_eq!(spec_number("+20% (augmented)"), Some(20.0));
        assert_eq!(spec_number("-1.5x"), Some(-1.5));
        assert_eq!(spec_number("1.2.3"), None);
        assert_eq!(spec_number("."), None);
        assert_eq!(spec_number("+"), None);
        assert_eq!(spec_number("Unique"), None);
    }

    #[test]
    fn id_set_reads_every_digit_run() {
        assert_eq!(id_set("1,3, 12", false), IdSet::from([1, 3, 12]));
        assert_eq!(id_set("0,2", true), IdSet::from([2]));
        assert_eq!(id_set("99999999999,1", false), IdSet::from([1]));
    }
}
