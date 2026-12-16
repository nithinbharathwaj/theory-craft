// Behaviour reference: Modules/ModParser.lua parseMod, the IMMUNE form (lines 6912-6965) and
// combineToUpper (lines 13-28) @ 868135ae

use std::borrow::Cow;

use tc_core::RequestBudget;
use tc_core::model::{ModKind, ModName, ModValue, OneOrList};

use crate::Rules;
use crate::assemble::Formed;
use crate::pipeline::{Scanned, Stop, early};

/// The effect line PoB does not read as an immunity: "Cannot be used manually".
const BLACKLIST: &[u8] = b"used manually";

/// The `IMMUNE` form: the rest of the line names one effect, or two joined by " and ", each a
/// `<Effect>Immune` flag; the rest of the line is consumed.
pub(super) fn immune<'r>(
    rules: &'r Rules,
    scanned: &mut Scanned<'r>,
    budget: &mut RequestBudget,
) -> Result<Option<Formed<'r>>, Stop> {
    let effect_line = effect_line(scanned.line.original(), budget)?;
    let split = split_and(&effect_line);
    let too_many = match split {
        Some((before, after)) => words(&effect_line) > 3 && (words(before) > 2 || words(after) > 2),
        None => !(1..=2).contains(&words(&effect_line)) || effect_line == BLACKLIST,
    };
    if too_many {
        return Err(early(Some(Vec::new()), &scanned.line, budget));
    }
    let effects = match split {
        Some((before, after)) => vec![before, after],
        None => vec![effect_line.as_slice()],
    };
    let names = effects
        .into_iter()
        .map(|effect| immunity(rules, effect, budget))
        .collect::<Result<Vec<_>, _>>()?;
    let names = match <[ModName; 1]>::try_from(names) {
        Ok([name]) => OneOrList::One(name),
        Err(names) => OneOrList::List(names),
    };
    scanned.line.clear();
    let value = Some(ModValue::Bool(true));
    Ok(Some(Formed::new(Cow::Owned(names), ModKind::Flag, value)))
}

/// `line:gsub("%s+$", ""):lower()`.
fn effect_line(line: &[u8], budget: &mut RequestBudget) -> Result<Vec<u8>, Stop> {
    let end = line
        .iter()
        .rposition(|&byte| !is_space(byte))
        .map_or(0, |at| at + 1);
    let trimmed = line.get(..end).unwrap_or_default();
    budget.reserve_bytes(trimmed.len())?;
    Ok(trimmed.to_ascii_lowercase())
}

/// `effectLine:match("^(.-) and (.*)")`: the text around the first " and ".
fn split_and(line: &[u8]) -> Option<(&[u8], &[u8])> {
    let at = line.windows(5).position(|window| window == b" and ")?;
    Some((line.get(..at)?, line.get(at + 5..)?))
}

/// `select(2, text:gsub("%S+", ""))`: how many runs of non-space bytes `text` has.
fn words(text: &[u8]) -> usize {
    text.split(|&byte| is_space(byte))
        .filter(|word| !word.is_empty())
        .count()
}

/// `combineToUpper(statusToEffectMap[effect:lower()] or effect) .. "Immune"`.
fn immunity(rules: &Rules, effect: &[u8], budget: &mut RequestBudget) -> Result<ModName, Stop> {
    let effect = str::from_utf8(effect).map_err(|_| Stop::Unanswered)?;
    let effect = rules
        .status_effects
        .get(effect)
        .map_or(effect, |mapped| mapped);
    let mut name: String = effect
        .split(|c: char| u8::try_from(c).is_ok_and(is_space))
        .filter(|word| !word.is_empty())
        .map(first_to_upper)
        .collect();
    name.push_str("Immune");
    Ok(ModName::intern(&name, budget)?)
}

/// `str:gsub("^%l", string.upper)`.
fn first_to_upper(word: &str) -> String {
    let mut word = word.to_owned();
    if let Some(first) = word.get_mut(..1) {
        first.make_ascii_uppercase();
    }
    word
}

/// C `isspace` in the C locale, Lua's `%s`.
fn is_space(byte: u8) -> bool {
    byte == b' ' || (b'\t'..=b'\r').contains(&byte)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use tc_core::ParseResult;
    use tc_data::Form;
    use tc_luapat::Search;

    use super::*;
    use crate::testing::{answer, list_mod, parse, rules, table};

    fn immune(names: &[&str]) -> Option<ParseResult> {
        let flag = |name: &&str| list_mod(name, ModKind::Flag, ModValue::Bool(true));
        answer(Some(names.iter().map(flag).collect()), None)
    }

    #[test]
    fn immune_names_one_or_two_effects_and_refuses_longer_lines() {
        let mut rules = rules();
        rules.forms = table(vec![("^immune to ", Form::Immune)], Search::Pattern);
        rules.status_effects = BTreeMap::from([("chilled".into(), "Chill".into())]);
        let cases = [
            ("Immune to Freeze", immune(&["FreezeImmune"])),
            ("Immune to Chilled\t", immune(&["ChillImmune"])),
            (
                "Immune to elemental ailments",
                immune(&["ElementalAilmentsImmune"]),
            ),
            (
                "Immune to Chilled and Shocked",
                immune(&["ChillImmune", "ShockedImmune"]),
            ),
            ("Immune to a b and c d", immune(&["ABImmune", "CDImmune"])),
            ("Immune to a b c", answer(Some(vec![]), Some("a b c "))),
            (
                "Immune to a b c and d",
                answer(Some(vec![]), Some("a b c and d ")),
            ),
            (
                "Immune to Used Manually",
                answer(Some(vec![]), Some("Used Manually ")),
            ),
            ("Immune to ", answer(Some(vec![]), Some(" "))),
        ];
        for (line, want) in cases {
            assert_eq!(parse(&rules, line), want, "{line}");
        }
    }
}
