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
    strip_balanced(text, b'<', b'>')
}

/// `text` without the balanced `open`…`close` groups that Lua's `gsub("%b<open><close>", "")`
/// removes, in one pass.
pub(crate) fn strip_balanced(text: &[u8], open: u8, close: u8) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len());
    let mut pairs = balanced_pairs(text, open, close).into_iter().peekable();
    let mut i = 0;
    while let Some(&b) = text.get(i) {
        while pairs.next_if(|&(start, _)| start < i).is_some() {}
        if let Some((_, end)) = pairs.next_if(|&(start, _)| start == i) {
            i = end + 1;
            continue;
        }
        out.push(b);
        i += 1;
    }
    out
}

/// Every `open` of `text` with the `close` that Lua's `%b<open><close>` matches from it, by
/// position. Lua counts depth from the `open` it starts at, so its match is the one bracket
/// matching with a stack gives; an `open` with no match is left out.
pub(crate) fn balanced_pairs(text: &[u8], open: u8, close: u8) -> Vec<(usize, usize)> {
    let mut pairs = Vec::new();
    let mut stack = Vec::new();
    for (at, &b) in text.iter().enumerate() {
        if b == open {
            stack.push(at);
        } else if b == close
            && let Some(start) = stack.pop()
        {
            pairs.push((start, at));
        }
    }
    pairs.sort_unstable();
    pairs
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

/// What a pattern finds at one position of a `gsub`.
enum Scan<'a> {
    /// A match of this many bytes, replaced by the text.
    Match(usize, &'a str),
    /// No match here, nor at the next this many bytes.
    Skip(usize),
    /// No match here or anywhere after.
    Stop,
}

/// Applies `matcher` left to right, as a Lua `gsub` does, in one pass: where it cannot match
/// it says how far no match can start, so each byte is scanned a bounded number of times.
fn replace_all<'a>(text: &'a str, matcher: fn(&'a str) -> Scan<'a>) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while !rest.is_empty() {
        let mut keep = match matcher(rest) {
            Scan::Match(len, with) => {
                out.push_str(with);
                rest = rest.get(len..).unwrap_or_default();
                continue;
            }
            Scan::Skip(len) => len.clamp(1, rest.len()),
            Scan::Stop => rest.len(),
        };
        while !rest.is_char_boundary(keep) {
            keep += 1;
        }
        let (kept, after) = rest.split_at(keep);
        out.push_str(kept);
        rest = after;
    }
    out
}

/// Where the next `c` of `s` is, past its first byte: a skip there, or the end of matches.
fn skip_to<'a>(s: &str, c: char) -> Scan<'a> {
    s.get(1..)
        .and_then(|tail| tail.find(c))
        .map_or(Scan::Stop, |at| Scan::Skip(at + 1))
}

/// `<[^>]+>{([^}]+)}` at the start of `s`. A `<` before the same `>` fails as this one does.
fn tagged_text(s: &str) -> Scan<'_> {
    let Some(body) = s.strip_prefix('<') else {
        return skip_to(s, '<');
    };
    let Some(gt) = body.find('>') else {
        return Scan::Stop;
    };
    if gt == 0 {
        return Scan::Skip(1);
    }
    let Some(text) = body.get(gt + 1..).and_then(|t| t.strip_prefix('{')) else {
        return Scan::Skip(gt + 1);
    };
    match text.find('}') {
        None => Scan::Stop,
        Some(0) => Scan::Skip(gt + 1),
        Some(close) => Scan::Match(gt + 3 + close + 1, text.get(..close).unwrap_or_default()),
    }
}

/// `%[([^|%]]+)%]` at the start of `s`. A `[` before the same `|` or `]` fails as this one does.
fn bracketed_term(s: &str) -> Scan<'_> {
    let Some(body) = s.strip_prefix('[') else {
        return skip_to(s, '[');
    };
    let Some(end) = body.find(['|', ']']) else {
        return Scan::Stop;
    };
    if end > 0 && body.get(end..).is_some_and(|t| t.starts_with(']')) {
        Scan::Match(end + 2, body.get(..end).unwrap_or_default())
    } else {
        Scan::Skip(end + 1)
    }
}

/// `%[[^|]+|([^|]+)%]` at the start of `s`: the shown text runs to the last `]` before the next
/// `|` or the end. A `[` before the same `|` fails as this one does.
fn aliased_term(s: &str) -> Scan<'_> {
    let Some(body) = s.strip_prefix('[') else {
        return skip_to(s, '[');
    };
    let Some(bar) = body.find('|') else {
        return Scan::Stop;
    };
    let after = body.get(bar + 1..).unwrap_or_default();
    let run = after.find('|').unwrap_or(after.len());
    match after.get(..run).and_then(|run| run.rfind(']')) {
        Some(close) if bar > 0 && close > 0 => {
            Scan::Match(bar + close + 3, after.get(..close).unwrap_or_default())
        }
        _ => Scan::Skip(bar + 1),
    }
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
    fn unescape_matches_lua_gsub_on_unclosed_and_repeated_markup() {
        assert_eq!(unescape("<<a>{b}"), "b");
        assert_eq!(unescape("<a><b>{c}"), "<a>c");
        assert_eq!(unescape("<a>{b"), "<a>{b");
        assert_eq!(unescape("[[a]"), "[a");
        assert_eq!(unescape("[x|[a|b]]"), "[x|b]");
        assert_eq!(unescape("[|a] [b|c]"), "[|a] c");
        assert_eq!(unescape("x <a"), "x <a");
        assert_eq!(unescape("<a>{}x"), "<a>{}x");
        assert_eq!(unescape("x [ab"), "x [ab");
    }

    #[test]
    fn sanitise_matches_balanced_markup_as_lua_does() {
        assert_eq!(sanitise(b"<a<b>c"), b"<ac");
        assert_eq!(sanitise(b"<<>>x<"), b"x<");
    }

    #[test]
    fn sanitise_leaves_plain_ascii_without_markup_alone() {
        assert_eq!(sanitise(b"+5 to Strength"), b"+5 to Strength");
    }

    #[test]
    fn sanitise_strips_markup_replaces_dashes_and_accents_and_masks_the_rest() {
        let text = "<b>Kaom\u{2019}s</b> \u{2013} Sch\u{f6}n \u{2022} x <unclosed".as_bytes();
        assert_eq!(sanitise(text), b"Kaom???s - Schon x <unclosed");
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
