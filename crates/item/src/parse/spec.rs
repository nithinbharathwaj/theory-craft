//! `Name: value` lines: the item's level, quality, sockets, runes, affixes and the specs left
//! aside.

use std::collections::BTreeSet;

use super::grammar::selection_number;
use super::lines::DEFAULT_RANGE;
use super::{ALTERNATES, IGNORED_SPECS, MORE_IGNORED_SPECS, Reader, SpecOutcome, Stage};
use crate::model::{Affix, AffixRange, Catalyst, LineFlag};
use crate::modline;
use crate::text::{is_space, spec_number};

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
            _ if is_catalyst_quality(name) => {
                let percent = value.find('%').and_then(|end| {
                    let head = value.get(..end)?;
                    let start = head.trim_end_matches(|c: char| c.is_ascii_digit()).len();
                    head.get(start..).filter(|digits| !digits.is_empty())
                });
                self.catalyst_quality = percent.and_then(spec_number);
                if let Some(catalyst) = Catalyst::ALL
                    .into_iter()
                    .find(|c| catalyst_kind(name) == Some(c.kind()))
                {
                    self.catalyst = Some(catalyst);
                }
            }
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
            "Catalyst" => {
                if let Some(catalyst) = Catalyst::ALL.into_iter().find(|c| c.name() == value) {
                    self.catalyst = Some(catalyst);
                }
            }
            "CatalystQuality" => self.catalyst_quality = number(),
            "Crafted" => self.state.crafted = true,
            "Prefix" => self.prefixes.push(affix(value)),
            "Suffix" => self.suffixes.push(affix(value)),
            "Attacks per Second" => self.reported_weapon.attack_rate = number(),
            "Critical Hit Chance" => self.reported_weapon.crit_chance = number(),
            "Physical Damage" => self.reported_weapon.physical = damage_range(value),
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

/// The kind of a catalyst quality spec: the first `Quality %(([%a%s]+) Modifiers%)`.
fn catalyst_kind(name: &str) -> Option<&str> {
    name.match_indices("Quality (").find_map(|(at, _)| {
        let rest = name.get(at + 9..)?;
        let len = rest
            .find(|c: char| !(c.is_ascii_alphabetic() || is_space(c)))
            .unwrap_or(rest.len());
        // The run takes in " Modifiers" too; Lua backtracks out of it when `)` follows.
        rest.get(len..)?.starts_with(')').then_some(())?;
        rest.get(..len)?
            .strip_suffix(" Modifiers")
            .filter(|kind| !kind.is_empty())
    })
}

/// The `^(%d+)%-(%d+)` of a `Physical Damage` value: its lowest and highest hits.
fn damage_range(value: &str) -> Option<(f64, f64)> {
    fn digits(text: &str) -> Option<(&str, &str)> {
        let len = text
            .find(|c: char| !c.is_ascii_digit())
            .unwrap_or(text.len());
        (len > 0).then(|| text.split_at(len))
    }
    let (min, rest) = digits(value)?;
    let (max, _) = digits(rest.strip_prefix('-')?)?;
    Some((min.parse().ok()?, max.parse().ok()?))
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
    let (flags, value) = affix_flags(value);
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
        flags,
    }
}

fn affix_flags(mut value: &str) -> (BTreeSet<LineFlag>, &str) {
    let mut flags = BTreeSet::new();
    while let Some((name, rest)) = value
        .strip_prefix('{')
        .and_then(|inner| inner.split_once('}'))
        && let Some(flag) = LineFlag::AFFIX.into_iter().find(|flag| flag.name() == name)
    {
        flags.insert(flag);
        value = rest;
    }
    (flags, value)
}
