//! The affix headers of an advanced copy, `{ Prefix Modifier "Name" (Tier: 1) — Life }`: what
//! they add to the lines after them.
//!
//! Behaviour reference: Classes/Item.lua ItemClass:ParseRaw § advanced copy/paste format
//! @ 868135ae

use crate::model::LineFlag;

/// What an affix header adds to each line after it, up to the next header or separator.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Header<'a> {
    /// The affix name the header gives, such as `Hale`, if any.
    pub affix: Option<&'a str>,
    /// The markers put before each line: its flags, then `{tags:…}`.
    pub prefix: String,
    /// What is put after each line: ` (enchant)` under an enhancement's header.
    pub postfix: &'static str,
}

/// Reads an affix header. `finds_affixes` is whether PoB would look the header's affix name up
/// among the base's mods, which this reader leaves to M2-29: such a header adds no ` (enchant)`.
pub(super) fn header(line: &str, finds_affixes: bool) -> Header<'_> {
    let mut header = Header::default();
    let Some((full_name, tags)) = split(line) else {
        return header;
    };
    header.affix = affix_name(full_name).filter(|name| !name.is_empty());
    if !(finds_affixes && header.affix.is_some()) && full_name.contains("Enhancement") {
        header.postfix = " (enchant)";
    }
    let full_name = full_name.replace("Vaal Unique", "Mutated");
    if let Some(at) = full_name.rfind("Modifier") {
        let words = full_name.get(..at).unwrap_or_default();
        for word in words
            .split(|c: char| !c.is_ascii_alphabetic())
            .filter(|w| !w.is_empty())
        {
            let word = word.to_ascii_lowercase();
            if LineFlag::from_name(&word).is_some() {
                header.prefix.push('{');
                header.prefix.push_str(&word);
                header.prefix.push('}');
            }
        }
    }
    if let Some(tags) = tags.filter(|t| !t.is_empty()) {
        header.prefix.push_str("{tags:");
        push_joined_words(&mut header.prefix, &tags.to_ascii_lowercase());
        header.prefix.push('}');
    }
    header
}

fn push_joined_words(out: &mut String, tags: &str) {
    let mut chars = tags.chars().peekable();
    while let Some(c) = chars.next() {
        out.push(c);
        if !c.is_ascii_alphabetic() || chars.peek() != Some(&' ') {
            continue;
        }
        let mut ahead = chars.clone();
        ahead.next();
        if let Some(next) = ahead.next().filter(char::is_ascii_alphabetic) {
            out.push('_');
            out.push(next);
            chars = ahead;
        }
    }
}

/// The header's full mod name and mod tags, as the first of PoB's three patterns that matches
/// finds them: `^{ (.-) %- (.-)  %- (%d*).*}$`, `^{ (.-) %- (.-) }$`, `^{ (.-) }$`.
fn split(line: &str) -> Option<(&str, Option<&str>)> {
    let inner = line.strip_prefix("{ ")?;
    let dash = inner.find(" - ");
    if inner.ends_with('}')
        && let Some(dash) = dash
        && let Some(tags_len) = inner.get(dash + 3..).and_then(|t| t.find("  - "))
    {
        let tags = inner.get(dash + 3..dash + 3 + tags_len)?;
        return Some((inner.get(..dash)?, Some(tags)));
    }
    let body = inner.strip_suffix(" }")?;
    if let Some(dash) = dash.filter(|&d| d + 3 <= body.len()) {
        return Some((body.get(..dash)?, body.get(dash + 3..)));
    }
    Some((body, None))
}

/// The affix name in the full mod name: `^.*Modifier "(.*)"`.
fn affix_name(full_name: &str) -> Option<&str> {
    let quote = full_name.rfind('"')?;
    let head = full_name.get(..quote)?;
    let at = head.rfind("Modifier \"")?;
    head.get(at + 10..)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(line: &str, finds_affixes: bool) -> (String, &'static str) {
        let header = header(line, finds_affixes);
        (header.prefix, header.postfix)
    }

    #[test]
    fn header_marks_the_flags_before_modifier_and_the_tags() {
        // The game's advanced copy, as in TestItemParse_spec.lua @ 868135ae (Path of Building
        // Community, MIT, see NOTICE).
        let got = read(
            "{ Fractured Prefix Modifier \"Hale\" (Tier: 9) - Life }",
            false,
        );
        assert_eq!(got, ("{fractured}{prefix}{tags:life}".to_owned(), ""));
        let got = read(
            "{ Desecrated Suffix Modifier \"of the Lich\" (Tier: 1) - Elemental, Fire  - 15% Increased }",
            true,
        );
        assert_eq!(got.0, "{desecrated}{suffix}{tags:elemental, fire}");
    }

    #[test]
    fn header_joins_the_words_of_a_tag_with_an_underscore() {
        let got = read("{ Corrupted Enhancement - Energy Shield, Life }", false);
        assert_eq!(got.0, "{tags:energy_shield, life}");
        assert_eq!(
            read("{ Prefix Modifier - a b c }", false).0,
            "{prefix}{tags:a_b c}"
        );
    }

    #[test]
    fn header_gives_the_affix_name_it_quotes() {
        let named = header("{ Prefix Modifier \"Bishop's\" (Tier: 3) — Life }", true);
        assert_eq!(named.affix, Some("Bishop's"));
        assert_eq!(header("{ Prefix Modifier \"\" }", true).affix, None);
        assert_eq!(header("{ Implicit Modifier }", true).affix, None);
    }

    #[test]
    fn header_reads_a_vaal_unique_modifier_as_mutated() {
        let got = read("{ Vaal Unique Modifier }", false);
        assert_eq!(got, ("{mutated}".to_owned(), ""));
    }

    #[test]
    fn enhancement_headers_mark_their_lines_enchanted_unless_an_affix_is_looked_up() {
        let got = read("{ Enhancement Modifier }", false);
        assert_eq!(got, (String::new(), " (enchant)"));
        assert_eq!(read("{ Enhancement Modifier \"x\" }", true).1, "");
        assert_eq!(read("{ Enhancement Modifier \"\" }", true).1, " (enchant)");
    }

    #[test]
    fn a_header_no_pattern_matches_adds_nothing() {
        assert_eq!(header("{ Prefix Modifier", false), Header::default());
        assert_eq!(read("{ Implicit Modifier - }", false).0, "{implicit}");
    }
}
