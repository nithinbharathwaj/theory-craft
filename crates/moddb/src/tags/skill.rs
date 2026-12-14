//! The tags that match the skill, gem, slot or flags a query is for: `SkillType`, `SkillName`,
//! `SkillId`, `SkillPart`, `SlotName`, `GemTag`, `BaseFlag`, `ModFlagOr` and `KeywordFlagAnd`.

// Behaviour reference: Classes/ModStore.lua ModStoreClass:EvalMod (SkillName :892, SkillId :927,
// SkillPart :931, SkillType :952, GemTag :970, BaseFlag :989, SlotName :1002, ModFlagOr :1023,
// KeywordFlagAnd :1030); Modules/CalcTools.lua calcLib.getGameIdFromGemName @ 868135ae

use std::borrow::Cow;

use tc_core::model::{
    AnyOfTag, BaseFlagTag, KeywordFlagAndTag, ModFlagOrTag, ModValue, NameMatch, SkillIdTag,
    SkillNameTag, SkillTypeTag,
};

use super::{Rule, Scope, items};
use crate::query::flags_match;
use crate::{CfgForm, Error};

/// The value, kept when `matched` differs from `neg` (PoB's `if tag.neg then match = not
/// match end; if not match then return end`).
fn kept(matched: bool, neg: bool, value: Cow<'_, ModValue>) -> Option<Cow<'_, ModValue>> {
    (matched != neg).then_some(value)
}

impl Rule for SkillTypeTag {
    fn apply<'m>(
        &self,
        scope: &Scope<'_>,
        value: Cow<'m, ModValue>,
    ) -> Result<Option<Cow<'m, ModValue>>, Error> {
        let types = &scope.cfg.skill.types;
        let matched = self
            .types
            .as_ref()
            .is_some_and(|wanted| items(wanted).iter().any(|kind| types.contains(kind)));
        Ok(kept(matched, self.neg, value))
    }
}

impl Rule for SkillNameTag {
    fn apply<'m>(
        &self,
        scope: &Scope<'_>,
        value: Cow<'m, ModValue>,
    ) -> Result<Option<Cow<'m, ModValue>>, Error> {
        let skill = &scope.cfg.skill;
        let name = if self.summon {
            skill.summon_name.as_deref()
        } else {
            skill.name.as_deref()
        };
        let mut names = items(&self.names).iter();
        let matched = match self.matching {
            NameMatch::Transfigured => {
                let gem_ids = &scope.world.gem_ids;
                let wanted = name.and_then(|name| gem_ids.game_id(name)).unwrap_or("");
                names
                    .filter_map(|name| gem_ids.game_id(name))
                    .any(|id| id == wanted)
            }
            NameMatch::Exact => names.any(|wanted| wanted.eq_ignore_ascii_case(name.unwrap_or(""))),
            NameMatch::Partial => {
                names.any(|wanted| contains_ignoring_case(name.unwrap_or(""), wanted))
            }
        };
        Ok(kept(matched, self.neg, value))
    }
}

impl Rule for SkillIdTag {
    fn apply<'m>(
        &self,
        scope: &Scope<'_>,
        value: Cow<'m, ModValue>,
    ) -> Result<Option<Cow<'m, ModValue>>, Error> {
        let skill = scope.cfg.skill.id.as_deref();
        let matched = skill.is_some() && skill == self.skill_id.as_deref();
        Ok(matched.then_some(value))
    }
}

/// `SkillPart`: the skill part's number. A `nil` cfg drops the mod, `neg` or not.
pub(super) struct SkillPart<'t>(pub(super) &'t AnyOfTag<u32>);

impl Rule for SkillPart<'_> {
    fn apply<'m>(
        &self,
        scope: &Scope<'_>,
        value: Cow<'m, ModValue>,
    ) -> Result<Option<Cow<'m, ModValue>>, Error> {
        if scope.cfg.form() == CfgForm::Nil {
            return Ok(None);
        }
        let part = scope.cfg.skill.part;
        let matched = (items(&self.0.items).iter()).any(|wanted| Some(f64::from(*wanted)) == part);
        Ok(kept(matched, self.0.neg, value))
    }
}

/// `SlotName`: the item slot the gem is socketed in. A `nil` cfg drops the mod, `neg` or not.
pub(super) struct SlotName<'t>(pub(super) &'t AnyOfTag<Box<str>>);

impl Rule for SlotName<'_> {
    fn apply<'m>(
        &self,
        scope: &Scope<'_>,
        value: Cow<'m, ModValue>,
    ) -> Result<Option<Cow<'m, ModValue>>, Error> {
        if scope.cfg.form() == CfgForm::Nil {
            return Ok(None);
        }
        let slot = scope.cfg.skill.slot_name.as_deref();
        let matched = (items(&self.0.items).iter()).any(|wanted| Some(&**wanted) == slot);
        Ok(kept(matched, self.0.neg, value))
    }
}

/// `GemTag`: a tag of the skill's gem, whatever its ASCII case.
pub(super) struct GemTag<'t>(pub(super) &'t AnyOfTag<Box<str>>);

impl Rule for GemTag<'_> {
    fn apply<'m>(
        &self,
        scope: &Scope<'_>,
        value: Cow<'m, ModValue>,
    ) -> Result<Option<Cow<'m, ModValue>>, Error> {
        let tags = scope.cfg.skill.gem.as_ref().map(|gem| &gem.tags);
        let matched = tags.is_some_and(|tags| {
            let wanted = items(&self.0.items);
            (tags.iter()).any(|tag| wanted.iter().any(|wanted| lower_case_of(tag, wanted)))
        });
        Ok(kept(matched, self.0.neg, value))
    }
}

// The gem's first stat set's base flags when it has one, else the cfg's own.
impl Rule for BaseFlagTag {
    fn apply<'m>(
        &self,
        scope: &Scope<'_>,
        value: Cow<'m, ModValue>,
    ) -> Result<Option<Cow<'m, ModValue>>, Error> {
        let skill = &scope.cfg.skill;
        let gem_flags = skill.gem.as_ref().and_then(|gem| gem.base_flags.as_ref());
        let matched = gem_flags.unwrap_or(&skill.base_flags).contains(&self.flag);
        Ok(kept(matched, self.neg, value))
    }
}

// `band(cfg.flags, tag.modFlags) == 0` drops the mod; PoB's `AND64` keeps the low 53 bits, and a
// low half that `bit.band` gives back negative is still not 0.
impl Rule for ModFlagOrTag {
    fn apply<'m>(
        &self,
        scope: &Scope<'_>,
        value: Cow<'m, ModValue>,
    ) -> Result<Option<Cow<'m, ModValue>>, Error> {
        let shared = scope.cfg.flags.bits() & self.flags.bits() & ((1 << 53) - 1);
        Ok((shared != 0).then_some(value))
    }
}

// `band(cfg.keywordFlags, tag.keywordFlags) ~= tag.keywordFlags` drops the mod: the mod flags'
// test, so a tag with bit 31 never matches.
impl Rule for KeywordFlagAndTag {
    fn apply<'m>(
        &self,
        scope: &Scope<'_>,
        value: Cow<'m, ModValue>,
    ) -> Result<Option<Cow<'m, ModValue>>, Error> {
        let matched = (scope.cfg.keyword_flags)
            .is_some_and(|flags| flags_match(flags.bits(), self.flags.bits()));
        Ok(matched.then_some(value))
    }
}

/// Whether `haystack` contains `needle`, ignoring ASCII case, as Lua's `lower` then a plain
/// `find` does.
fn contains_ignoring_case(haystack: &str, needle: &str) -> bool {
    let needle = needle.as_bytes();
    needle.is_empty()
        || (haystack.as_bytes().windows(needle.len()))
            .any(|window| window.eq_ignore_ascii_case(needle))
}

/// Whether `key` is `text` with its ASCII letters in lower case, as Lua's `text:lower()` gives it.
fn lower_case_of(key: &str, text: &str) -> bool {
    key.len() == text.len()
        && (key.bytes().zip(text.bytes())).all(|(key, text)| key == text.to_ascii_lowercase())
}
