//! The order PoB shows an advanced copy's explicit lines in: fractured lines first, crafted and
//! custom lines last, and a unique's lines by the stat order of its unique mods.
//!
//! Behaviour reference: Classes/Item.lua normaliseModLine, sortCraftedModLines,
//! ItemClass:ParseRaw § uniqueModStatOrder @ 868135ae

use std::collections::BTreeMap;

use tc_data::ItemMod;

use crate::model::{LineFlag, ModLine, Section};

/// PoB's `uniqueModStatOrder`: the lowest stat order of each line of the unique mods, by its
/// exact lowercased text and by its text with numbers and ranges as `#`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StatOrder {
    exact: BTreeMap<Box<str>, f64>,
    normalised: BTreeMap<Box<str>, f64>,
}

/// `line` lowercased, its newlines as spaces.
fn exact(line: &str) -> String {
    line.to_lowercase().replace('\n', " ")
}

/// PoB's `normaliseModLine`: numbers (`%d+%.?%d*`) and then `(#-#)` ranges as `#`, lowercased,
/// newlines as spaces.
fn normalise(line: &str) -> String {
    let mut numbered = String::with_capacity(line.len());
    let mut rest = line;
    while let Some(start) = rest.find(|c: char| c.is_ascii_digit()) {
        numbered.push_str(rest.get(..start).unwrap_or_default());
        let tail = rest.get(start..).unwrap_or_default();
        let digits = |s: &str| s.find(|c: char| !c.is_ascii_digit()).unwrap_or(s.len());
        let mut len = digits(tail);
        if tail.get(len..).is_some_and(|t| t.starts_with('.')) {
            len += 1 + digits(tail.get(len + 1..).unwrap_or_default());
        }
        numbered.push('#');
        rest = tail.get(len..).unwrap_or_default();
    }
    numbered.push_str(rest);
    numbered
        .replace("(-#-#)", "#")
        .replace("(#-#)", "#")
        .to_lowercase()
        .replace('\n', " ")
}

impl StatOrder {
    /// The stat orders of the lines of `mods`' unique (`Exclusive`) mods.
    #[must_use]
    pub fn new(mods: &[ItemMod]) -> Self {
        let mut order = Self::default();
        for item_mod in mods.iter().filter(|m| &*m.set == "Exclusive") {
            for (line, &stat) in item_mod.lines.iter().zip(&item_mod.stat_order) {
                for (table, key) in [
                    (&mut order.exact, exact(line)),
                    (&mut order.normalised, normalise(line)),
                ] {
                    let slot = table.entry(key.into()).or_insert(stat);
                    *slot = slot.min(stat);
                }
            }
        }
        order
    }

    /// The stat order of a unique's line: by its exact text, else by its normalised text.
    fn of(&self, line: &str) -> Option<f64> {
        self.exact
            .get(exact(line).as_str())
            .or_else(|| self.normalised.get(normalise(line).as_str()))
            .copied()
    }
}

/// The group a line sorts in: fractured lines first, crafted and custom lines last.
fn group(line: &ModLine) -> u8 {
    if line.flags.contains(&LineFlag::Crafted) || line.flags.contains(&LineFlag::Custom) {
        3
    } else if line.flags.contains(&LineFlag::Fractured) {
        1
    } else {
        2
    }
}

/// Sorts an advanced copy's explicit lines, the tail of `lines`, as PoB's `sortCraftedModLines`
/// does: by group, then outside the crafted and custom group by stat order, a unique's lines
/// (`unique`) by `orders` and others by their own, then in text order.
pub(crate) fn sort_explicit(lines: &mut Vec<ModLine>, orders: &StatOrder, unique: bool) {
    let start = lines
        .iter()
        .position(|line| line.section == Section::Explicit)
        .unwrap_or(lines.len());
    let mut keyed: Vec<(u8, f64, ModLine)> = lines
        .split_off(start)
        .into_iter()
        .map(|line| {
            let group = group(&line);
            let order = match (group < 3, unique) {
                (true, true) => orders.of(&line.text),
                (true, false) => line.order,
                (false, _) => None,
            };
            let order = order.unwrap_or(f64::INFINITY);
            (group, order, line)
        })
        .collect();
    keyed.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.total_cmp(&b.1)));
    lines.extend(keyed.into_iter().map(|(_, _, line)| line));
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;
    use crate::model::LineSelection;

    fn orders() -> StatOrder {
        let mods: Vec<ItemMod> = serde_json::from_str(
            r##"[
{"id":"A","mod":{"#1":"+(10-20) to Strength","statOrder":[7]},"set":"Exclusive"},
{"id":"B","mod":{"#1":"+15 to Strength","statOrder":[3]},"set":"Exclusive"},
{"id":"C","mod":{"#1":"X","#2":"Fractured","statOrder":[1,5]},"set":"Exclusive"},
{"id":"D","mod":{"#1":"Y","statOrder":[2]},"set":"Exclusive"},
{"id":"E","mod":{"#1":"Gain 1 Life","statOrder":[0]},"set":"Item"}
]"##,
        )
        .unwrap();
        StatOrder::new(&mods)
    }

    #[test]
    fn normalised_lines_have_numbers_and_ranges_as_hashes() {
        assert_eq!(
            normalise("+(10-20) to Strength\nand 1.5% X"),
            "+# to strength and #% x"
        );
        assert_eq!(normalise("(-5-5) Y"), "# y");
    }

    #[test]
    fn a_line_takes_the_lowest_order_of_its_exact_then_its_normalised_text() {
        let orders = orders();
        assert_eq!(orders.of("+15 to Strength"), Some(3.0));
        assert_eq!(orders.of("+(12-14) to Strength"), Some(3.0));
        assert_eq!(orders.of("Gain 1 Life"), None);
    }

    fn line(section: Section, text: &str, flag: Option<LineFlag>) -> ModLine {
        ModLine {
            section,
            text: text.into(),
            range: None,
            flags: flag.into_iter().collect::<BTreeSet<_>>(),
            tags: Vec::new(),
            selection: LineSelection::default(),
            corrupted_range: None,
            active: true,
            copies: 1,
            mods: Vec::new(),
            extra: None,
            value_scalar: 1.0,
            order: None,
            augment: None,
            rune_effect: None,
        }
    }

    fn sorted(unique: bool) -> Vec<String> {
        let mut lines = vec![
            line(Section::Implicit, "I", None),
            line(Section::Explicit, "B", Some(LineFlag::Crafted)),
            line(Section::Explicit, "Y", None),
            line(Section::Explicit, "X", None),
            line(Section::Explicit, "Fractured", Some(LineFlag::Fractured)),
            line(Section::Explicit, "Z", None),
        ];
        sort_explicit(&mut lines, &orders(), unique);
        lines.iter().map(|line| line.text.to_string()).collect()
    }

    #[test]
    fn explicit_lines_sort_by_group_then_a_uniques_stat_order() {
        assert_eq!(sorted(true), ["I", "Fractured", "X", "Y", "Z", "B"]);
        assert_eq!(sorted(false), ["I", "Fractured", "Y", "X", "Z", "B"]);
    }
}
