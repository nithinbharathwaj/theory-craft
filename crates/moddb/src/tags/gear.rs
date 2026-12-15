//! The tags that match the gear and the minion a mod is evaluated for: `SocketedIn`,
//! `ItemCondition` and `MonsterTag`.

// Behaviour reference: Classes/ModStore.lua isValidSocket (:477), ModStoreClass:EvalMod
// (ItemCondition :800, SocketedIn :857, MonsterTag :1037); Modules/CalcTools.lua
// calcLib.gemIsType @ 868135ae

use std::borrow::Cow;
use std::sync::Arc;

use tc_core::model::{AnyOfTag, ItemConditionTag, ItemSlots, ModValue, SocketedInTag, Sockets};

use super::{Rule, Scope, items, kept, lower_case_of};
use crate::value::lua_eq;
use crate::{CfgForm, EquippedItem, Error, Gem, ItemList, SkillCfg};

impl Rule for SocketedInTag {
    fn apply<'m>(
        &self,
        scope: &Scope<'_>,
        value: Cow<'m, ModValue>,
    ) -> Result<Option<Cow<'m, ModValue>>, Error> {
        let reads_nothing = self.slot_name.is_none()
            && self.keyword.is_none()
            && self.socket_color.is_none()
            && self.slot_type.is_none();
        if scope.cfg.form() == CfgForm::Nil || reads_nothing {
            return Ok(None);
        }
        let skill = &scope.cfg.skill;
        let slot = match (&self.slot_type, &self.slot_name) {
            (Some(_), _) => Some(true),
            (None, Some(name)) => Some(skill.slot_name.as_ref() == Some(name)),
            (None, None) => None,
        };
        let gem = match (&self.keyword, &self.socket_color) {
            (Some(keyword), _) => Some(skill.gem.as_ref().is_some_and(|gem| is_type(gem, keyword))),
            // A socket colour is read here unless `sockets` is "all", which reads it itself.
            (None, Some(colour)) if self.sockets != Some(Sockets::All) => {
                Some(skill.socket_color.as_ref() == Some(colour))
            }
            (None, _) => None,
        };
        let sockets = match &self.sockets {
            None => None,
            Some(sockets) => match sockets_match(self, sockets, skill) {
                Some(matched) => Some(matched),
                // A socket list without the gem's socket drops the mod, `neg` or not.
                None => return Ok(None),
            },
        };
        let all_kept = [slot, gem, sockets]
            .into_iter()
            .flatten()
            .all(|matched| matched != self.neg);
        Ok(all_kept.then_some(value))
    }
}

/// Whether the sockets of `tag` match; `None` for a socket list when the cfg names no socket.
fn sockets_match(tag: &SocketedInTag, sockets: &Sockets, skill: &SkillCfg) -> Option<bool> {
    let count = match tag.socket_color.as_deref() {
        Some("R") => skill.strength_gems,
        Some("G") => skill.dexterity_gems,
        Some("B") => skill.intelligence_gems,
        _ => 0.0,
    };
    match sockets {
        Sockets::All => {
            let total = skill.intelligence_gems + skill.dexterity_gems + skill.strength_gems;
            Some(lua_eq(total, count) && total > 0.0)
        }
        Sockets::Numbered(numbers) => {
            let socket = skill.socket?;
            Some(
                numbers
                    .iter()
                    .any(|number| lua_eq(f64::from(*number), socket)),
            )
        }
        Sockets::Fewer(limit) => Some(count < *limit),
    }
}

/// The words `calcLib.gemIsType` reads as "an active skill gem".
const ACTIVE_SKILL: [&str; 3] = ["active skill", "grants_active_skill", "skill"];

/// `calcLib.gemIsType(gem, keyword)`, without `includeTransfigured`.
fn is_type(gem: &Gem, keyword: &str) -> bool {
    let tag = |name: &str| gem.tags.contains(name);
    let unprefixed = match gem.name.get(..5) {
        Some(prefix) if prefix.eq_ignore_ascii_case("vaal ") => gem.name.get(5..),
        _ => Some(&*gem.name),
    };
    let active = ACTIVE_SKILL.contains(&keyword);
    keyword == "all"
        || (keyword == "corrupted" && gem.corrupted)
        || (keyword == "elemental" && (tag("fire") || tag("cold") || tag("lightning")))
        || (keyword == "aoe" && tag("area"))
        || (keyword == "trap or mine" && (tag("trap") || tag("mine")))
        || (active && tag("grants_active_skill") && !tag("support"))
        || (keyword == "non-vaal" && !tag("vaal"))
        || lower_case_of(keyword, &gem.name)
        || unprefixed.is_some_and(|name| lower_case_of(keyword, name))
        || (!active && tag(keyword))
}

/// `MonsterTag`: a monster tag of the evaluating actor's minion data, whatever its ASCII case.
/// An actor without monster tags drops the mod, `neg` or not.
pub(super) struct MonsterTag<'t>(pub(super) &'t AnyOfTag<Box<str>>);

impl Rule for MonsterTag<'_> {
    fn apply<'m>(
        &self,
        scope: &Scope<'_>,
        value: Cow<'m, ModValue>,
    ) -> Result<Option<Cow<'m, ModValue>>, Error> {
        let Some(monster_tags) = scope.world.monster_tags(scope.actor) else {
            return Ok(None);
        };
        let wanted = items(&self.0.items);
        let matched = (monster_tags.iter())
            .any(|tag| wanted.iter().any(|wanted| wanted.eq_ignore_ascii_case(tag)));
        Ok(kept(matched, self.0.neg, value))
    }
}

/// The text a `Kalandra's Touch` ring has in its name.
const KALANDRA: &str = "Kalandra's Touch";

fn is_kalandra(item: &&Arc<dyn EquippedItem>) -> bool {
    item.name().contains(KALANDRA)
}

impl Rule for ItemConditionTag {
    fn apply<'m>(
        &self,
        scope: &Scope<'_>,
        value: Cow<'m, ModValue>,
    ) -> Result<Option<Cow<'m, ModValue>>, Error> {
        let slot = self.item_slot.trim_matches(is_lua_space);
        let read = Read::of(self, slot, scope)?;
        let mut own_buffer = [0; LOWERED];
        let own = lowered(slot, &mut own_buffer);
        // Every test made must differ from `neg`; the order they are made in reaches no result.
        let holds = |matched: bool| matched != self.neg;
        let searched = self.search.as_ref().is_none_or(|search| {
            let mut text_buffer = [0; LOWERED];
            let text = lowered(&search.text, &mut text_buffer);
            let made = |&(_, own, item): &(&str, bool, &Arc<dyn EquippedItem>)| {
                let jewel = self.slots == ItemSlots::All && item.is_jewel();
                (!jewel && !own) || !search.exclude_self
            };
            (read.each(slot, &own).filter(made))
                .all(|(lower, _, item)| holds(item.has_mod_text(&text, lower)))
        });
        let rarity = self.rarity.as_deref().is_none_or(|rarity| {
            (read.each(slot, &own)).all(|(_, _, item)| holds(item.rarity() == Some(rarity)))
        });
        let corrupted = !self.corrupted
            || (read.each(slot, &own)).all(|(_, _, item)| holds(item.is_corrupted()));
        let matched = searched && rarity && corrupted;
        let any = read.each(slot, &own).next().is_some();
        Ok((matched && (any || self.neg)).then_some(value))
    }
}

/// The length a slot name or search text is lower-cased in place up to; a longer one is
/// lower-cased on the heap.
const LOWERED: usize = 64;

/// `text` in ASCII lower case, written to `buffer` when it fits.
fn lowered<'b>(text: &str, buffer: &'b mut [u8; LOWERED]) -> Cow<'b, str> {
    let Some(out) = buffer.get_mut(..text.len()) else {
        return Cow::Owned(text.to_ascii_lowercase());
    };
    out.copy_from_slice(text.as_bytes());
    out.make_ascii_lowercase();
    // Lower-casing ASCII bytes keeps UTF-8 valid, so this always borrows.
    str::from_utf8(out).map_or_else(|_| Cow::Owned(text.to_ascii_lowercase()), Cow::Borrowed)
}

/// The items an `ItemCondition` tag reads.
enum Read<'w> {
    /// None: the actor has no item list, or the slots read are empty.
    Nothing,
    /// `allSlots`: every item of the actor's list.
    All(&'w ItemList),
    /// `bothSlots`: the items read under the slots 1 and 2 of the pair, with those slots' names
    /// in lower case.
    Pair([(&'w str, &'w Arc<dyn EquippedItem>); 2]),
    /// The item read under the tag's own slot.
    One(&'w Arc<dyn EquippedItem>),
}

impl<'w> Read<'w> {
    /// The items `tag`, of the trimmed `slot`, reads: every item of the actor, both items of a
    /// pair, or the item in `slot`, else the cfg's item. A Kalandra's Touch reads the other item
    /// of its pair.
    fn of(tag: &ItemConditionTag, slot: &str, scope: &Scope<'w>) -> Result<Self, Error> {
        let list = match (tag.slots, scope.world.items(scope.actor)) {
            (ItemSlots::All, list) => return list.map(Read::All).ok_or(Error::NoItemList),
            (_, None) => return Ok(Read::Nothing),
            (_, Some(list)) => list,
        };
        if tag.slots == ItemSlots::Both {
            let [one, two] = [" 1", " 2"].map(|pair| list.find(|key| is_slot(key, slot, pair)));
            let (Some((_, lower1, item1)), Some((_, lower2, item2))) = (one, two) else {
                return Ok(Read::Nothing);
            };
            let first = if is_kalandra(&item1) { item2 } else { item1 };
            let second = if is_kalandra(&item2) { first } else { item2 };
            return Ok(Read::Pair([(lower1, first), (lower2, second)]));
        }
        let fallback = scope.cfg.item.as_ref();
        let own = list
            .find(|key| is_slot(key, slot, ""))
            .map(|(_, _, item)| item);
        let mut item = own.or(fallback);
        if item.is_some_and(|item| is_kalandra(&item)) {
            item = (list.find(|key| is_other_of_pair(key, slot))).map(|(_, _, item)| item);
        }
        Ok(item.or(fallback).map_or(Read::Nothing, Read::One))
    }

    /// Each item read, with the name in lower case of the slot PoB reads it under (`own` for the
    /// tag's own, `slot` lower-cased) and whether that is the tag's own slot.
    fn each<'s>(
        &'s self,
        slot: &'s str,
        own: &'s str,
    ) -> impl Iterator<Item = (&'s str, bool, &'s Arc<dyn EquippedItem>)> + 's {
        let all = match self {
            Read::All(list) => Some(list.iter()),
            Read::Nothing | Read::Pair(_) | Read::One(_) => None,
        };
        let all = (all.into_iter().flatten())
            .map(move |(key, lower, item)| (lower, is_slot(key, slot, ""), item));
        let pair = match self {
            Read::Pair(pair) => Some(*pair),
            Read::Nothing | Read::All(_) | Read::One(_) => None,
        };
        let pair = (pair.into_iter().flatten()).map(|(lower, item)| (lower, false, item));
        let one = match self {
            Read::One(item) => Some((own, true, *item)),
            Read::Nothing | Read::All(_) | Read::Pair(_) => None,
        };
        all.chain(pair).chain(one)
    }
}

/// Lua's `%s`.
const fn is_lua_space(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\x0b' | '\x0c' | '\r')
}

/// `slot:lower():gsub("(%l)(%w*)", upperFirst)`, a character at a time: each run of a lower-case
/// letter and the letters and digits after it starts upper case, as in `Body Armour`.
fn titled(slot: &str) -> impl Iterator<Item = char> + '_ {
    let mut in_word = false;
    slot.chars().map(move |c| {
        let c = c.to_ascii_lowercase();
        if in_word && c.is_ascii_alphanumeric() {
            return c;
        }
        in_word = c.is_ascii_lowercase();
        c.to_ascii_uppercase()
    })
}

/// Whether `key` is the trimmed `slot` title-cased, then `suffix`.
fn is_slot(key: &str, slot: &str, suffix: &str) -> bool {
    key.chars().eq(titled(slot).chain(suffix.chars()))
}

/// Whether `key` is the title-cased trimmed `slot` after `gsub("%d$", {["1"] = "2", ["2"] =
/// "1"})`: the other slot of a numbered pair.
fn is_other_of_pair(key: &str, slot: &str) -> bool {
    let swapped = (slot.strip_suffix('1').map(|rest| (rest, "2")))
        .or_else(|| slot.strip_suffix('2').map(|rest| (rest, "1")));
    match swapped {
        Some((rest, other)) => is_slot(key, rest, other),
        None => is_slot(key, slot, ""),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slots_title_case_each_run_from_a_lower_case_letter() {
        let titled = |slot: &str| titled(slot).collect::<String>();
        assert_eq!(titled("body ARMOUR"), "Body Armour");
        assert_eq!(titled("weapon 1swap"), "Weapon 1Swap");
        assert_eq!(titled("abc1def-ghi"), "Abc1def-Ghi");
        assert_eq!(titled("kalandra's"), "Kalandra'S");
        assert_eq!(titled("ÄbÖ x"), "ÄBÖ X");
    }

    #[test]
    fn lowered_borrows_its_buffer_up_to_the_limit_then_allocates() {
        let mut buffer = [0; LOWERED];
        let short = lowered("Body ÄRMOUR", &mut buffer);
        assert!(matches!(short, Cow::Borrowed("body Ärmour")));
        let long = "X".repeat(LOWERED + 1);
        let mut buffer = [0; LOWERED];
        assert_eq!(lowered(&long, &mut buffer), "x".repeat(LOWERED + 1));
        let mut buffer = [0; LOWERED];
        assert!(matches!(lowered(&long[1..], &mut buffer), Cow::Borrowed(_)));
    }

    #[test]
    fn other_of_pair_swaps_a_last_1_or_2_only() {
        assert!(is_other_of_pair("Ring 2", "ring 1"));
        assert!(is_other_of_pair("Ring 1", "RING 2"));
        assert!(is_other_of_pair("Ring 3", "ring 3"));
        assert!(is_other_of_pair("Helmet", "helmet"));
        assert!(!is_other_of_pair("Ring 1", "ring 1"));
        assert!(is_slot("Ring 1", "ring", " 1"));
    }
}
