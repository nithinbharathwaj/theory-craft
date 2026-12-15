//! `Name: value` lines: the item's level, quality, sockets, runes, affixes and the specs left
//! aside.

use super::grammar::selection_number;
use super::lines::DEFAULT_RANGE;
use super::{ALTERNATES, IGNORED_SPECS, MORE_IGNORED_SPECS, Reader, SpecOutcome, Stage};
use crate::model::{Affix, AffixRange};
use crate::modline;
use crate::text::spec_number;

impl<'k, 'c> Reader<'k, 'c> {
    /// Reads a `Name: value` line.
    pub(super) fn read_spec(&mut self, name: &str, value: &str) -> SpecOutcome {
        let number = || spec_number(value);
        let jewel = self.base.is_some_and(|base| &*base.kind == "Jewel");
        match name {
            "Unique ID" => return SpecOutcome::Consumed,
            "Base Type Id" => {
                match value
                    .split_once('=')
                    .and_then(|(i, id)| Some((selection_number(i)?, id)))
                {
                    Some((index, id)) if !id.is_empty() && i_is_digits(value) => {
                        self.base_type_ids.insert(index, id.to_owned());
                    }
                    _ => {
                        self.saved_base_id.get_or_insert_with(|| value.to_owned());
                    }
                }
                return SpecOutcome::Consumed;
            }
            "Item Level" => self.item_level = number(),
            "Requires Class" => self.class_restriction = Some(value.to_owned()),
            _ if is_catalyst_quality(name) => {}
            "Quality" => self.quality = number(),
            "Sockets" => {
                for c in value.chars() {
                    match c {
                        'S' => self.sockets += 1,
                        'J' => self.jewel_sockets += 1,
                        _ => {}
                    }
                }
            }
            "Rune" => self.runes.push(value.into()),
            "Radius" if jewel => self.radius_label = radius_label(value),
            "Limited to" if jewel => self.limit = number(),
            "Level" => self.imported_level = number(),
            "Requires Level" | "LevelReq" => self.level_requirement = number(),
            "Has Variants" | "Selected Variants" => return SpecOutcome::SkipNext,
            "League" => self.league = Some(value.to_owned()),
            "Crafted" => self.state.crafted = true,
            "Prefix" => self.prefixes.push(affix(value)),
            "Suffix" => self.suffixes.push(affix(value)),
            "Implicits" => {
                self.implicit_count = number().unwrap_or(0.0);
                self.stage = Stage::Explicit;
            }
            _ => return self.read_alternate(name, value),
        }
        SpecOutcome::Read
    }

    fn read_alternate(&mut self, name: &str, value: &str) -> SpecOutcome {
        let slots = self
            .alternates_enabled
            .iter_mut()
            .zip(&mut self.variants.alternates);
        for ((enable, select), (enabled, selected)) in ALTERNATES.iter().zip(slots) {
            if name == *enable {
                *enabled = true;
                return SpecOutcome::Read;
            }
            if name == *select {
                *selected = selection_number(value);
                return SpecOutcome::Read;
            }
        }
        if IGNORED_SPECS.contains(&name) || MORE_IGNORED_SPECS.contains(&name) {
            SpecOutcome::Read
        } else {
            SpecOutcome::Unknown
        }
    }
}

/// Whether `name` is a catalyst quality spec, `Quality (<Word> Modifiers)`.
fn is_catalyst_quality(name: &str) -> bool {
    name.match_indices("Quality (").any(|(at, _)| {
        let rest = name.get(at + 9..).unwrap_or_default();
        let len = rest
            .find(|c: char| !c.is_ascii_alphabetic())
            .unwrap_or(rest.len());
        len > 0
            && rest
                .get(len..)
                .is_some_and(|t| t.starts_with(" Modifiers)"))
    })
}

/// `^(%d+)=` holds for a `Base Type Id` value.
fn i_is_digits(value: &str) -> bool {
    value
        .split_once('=')
        .is_some_and(|(index, _)| !index.is_empty() && index.bytes().all(|b| b.is_ascii_digit()))
}

/// `^[%a ]+` of a radius value.
fn radius_label(value: &str) -> Option<String> {
    let len = value
        .find(|c: char| !(c.is_ascii_alphabetic() || c == ' '))
        .unwrap_or(value.len());
    (len > 0).then(|| value.get(..len).unwrap_or_default().to_owned())
}

/// A `Prefix:` or `Suffix:` value: `{fractured}`, then `{range:…}`, then the mod id.
fn affix(value: &str) -> Affix {
    let (fractured, value) = match value.strip_prefix("{fractured}") {
        Some(rest) => (true, rest),
        None => (false, value),
    };
    let ranged = value.find("{range:").and_then(|at| {
        let rest = value.get(at + 7..)?;
        let close = rest.find('}')?;
        let mod_id = rest.get(close + 1..)?;
        (close > 0 && !mod_id.is_empty()).then(|| (rest.get(..close).unwrap_or_default(), mod_id))
    });
    let (range, mod_id) = match ranged {
        Some((range, mod_id)) if range.contains(',') => {
            let rolls = range
                .split(',')
                .filter(|s| !s.is_empty())
                .filter_map(modline::lua_number);
            (Some(AffixRange::PerRoll(rolls.collect())), mod_id)
        }
        Some((range, mod_id)) => (modline::lua_number(range).map(AffixRange::All), mod_id),
        None => (None, value),
    };
    let range = match range {
        None if mod_id != "None" => Some(AffixRange::All(DEFAULT_RANGE)),
        range => range,
    };
    Affix {
        mod_id: mod_id.into(),
        range,
        fractured,
    }
}
