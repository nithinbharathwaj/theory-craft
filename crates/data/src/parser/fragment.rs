//! The partial mods the parser's phrase tables hold, and what `parseMod` reads of them.

// Behaviour reference: ModParser.lua parseMod, "Combine flags and tags" and the misc wrappers
// (lines 6994-7106) @ 868135ae

use tc_core::canon::{CanonKey, CanonValue};
use tc_core::model::{KeywordFlags, ModFlags, Tag};

use crate::error::RecordProblem;
use crate::read::{At, Problem};

/// What a phrase adds to every mod of its line: flags, tags and settings (design note 0007
/// §3.2). An empty table is the default, which is still a phrase that matched.
#[derive(Clone, Debug, PartialEq)]
pub struct Fragment {
    /// `flags`, or none.
    pub flags: ModFlags,
    /// `keywordFlags`, or none.
    pub keyword_flags: KeywordFlags,
    /// `tag`, `tagList` or the tags of each mod.
    pub tags: TagSpec,
    /// The settings PoB copies into `misc`.
    pub misc: Misc,
}

impl Default for Fragment {
    fn default() -> Self {
        Self {
            flags: ModFlags::empty(),
            keyword_flags: KeywordFlags::empty(),
            tags: TagSpec::None,
            misc: Misc::default(),
        }
    }
}

/// The tags a fragment adds.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum TagSpec {
    /// No tags.
    #[default]
    None,
    /// `tag`: one tag on every mod.
    One(Tag),
    /// `tagList`: these tags, in order, on every mod.
    List(Box<[Tag]>),
    /// `[i].tag` or `[i].tagList` beside `tag` or `tagList`: the tags of the `i`-th mod only.
    PerMod(Box<[Box<[Tag]>]>),
}

/// The fields of a fragment that PoB reads from `misc`, the merge of every fragment of a line.
///
/// A field is `None` when the fragment does not set it. `Some(false)` is kept: a later fragment's
/// `false` overrides an earlier one's `true`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Misc {
    /// `modSuffix`: appended to every mod name when the form sets no suffix.
    pub mod_suffix: Option<Box<str>>,
    /// `addToAura`: the mods add to the effect of auras.
    pub add_to_aura: Option<bool>,
    /// `onlyAddToBanners`: with `addToAura`, to banners only.
    pub only_add_to_banners: Option<bool>,
    /// `newAura`: the mods are an extra aura.
    pub new_aura: Option<bool>,
    /// `newAuraOnlyAllies`: with `newAura`, the aura affects allies only.
    pub new_aura_only_allies: Option<bool>,
    /// `addToMinion`: the mods apply to minions.
    pub add_to_minion: Option<bool>,
    /// `addToMinionTag`: with `addToMinion`, the tag of the wrapping mod.
    pub add_to_minion_tag: Option<Tag>,
    /// `playerTag`: with `addToMinion` or `applyToEnemy`, the first tag of the wrapping mod.
    pub player_tag: Option<Tag>,
    /// `playerTagList`: with `addToMinion` or `applyToEnemy`, more tags of the wrapping mod.
    pub player_tag_list: Option<Box<[Tag]>>,
    /// `addToSkill`: the mods apply to skills this tag selects.
    pub add_to_skill: Option<Tag>,
    /// `applyToEnemy`: the mods apply to enemies.
    pub apply_to_enemy: Option<bool>,
    /// `actorEnemy`: with `applyToEnemy`, the mod's first tag reads the enemy.
    pub actor_enemy: Option<bool>,
}

/// A table's sequence items `[1]..[n]` and its named fields.
pub(crate) type Split<'a> = (Vec<At<'a>>, Vec<(&'a str, At<'a>)>);

/// The table at `at`, split into its sequence items and named fields. Fails on integer keys that
/// are not `1..n`, which `ipairs` would not reach.
pub(crate) fn split<'a>(at: &At<'a>) -> Result<Split<'a>, Problem> {
    if let CanonValue::Array(_) = at.value() {
        return Ok((at.items()?, Vec::new()));
    }
    let (mut items, mut fields) = (Vec::new(), Vec::new());
    for (key, value) in at.entries()? {
        match key {
            CanonKey::Int(index) => {
                if usize::try_from(index.get()) != Ok(items.len() + 1) {
                    return value.fail(RecordProblem::UnexpectedField);
                }
                items.push(value);
            }
            CanonKey::Str(name) => fields.push((name.as_str(), value)),
        }
    }
    Ok((items, fields))
}

/// Fails unless the table at `at` has named fields only, each one of `names`.
pub(crate) fn only_fields(at: &At<'_>, names: &[&str]) -> Result<(), Problem> {
    let (items, fields) = split(at)?;
    if let Some(item) = items.first() {
        return item.fail(RecordProblem::UnexpectedField);
    }
    match fields.iter().find(|(name, _)| !names.contains(name)) {
        Some((_, extra)) => extra.fail(RecordProblem::UnexpectedField),
        None => Ok(()),
    }
}

impl Fragment {
    /// Decodes a phrase table. Fails on any key `parseMod` does not read.
    pub(crate) fn decode(at: &At<'_>) -> Result<Self, Problem> {
        let (items, fields) = split(at)?;
        Self::from_fields(&fields, &items)
    }

    /// The fragment of a table's named `fields`; its sequence `items` are the tags of each mod.
    pub(crate) fn from_fields(
        fields: &[(&str, At<'_>)],
        items: &[At<'_>],
    ) -> Result<Self, Problem> {
        let mut fragment = Self::default();
        let (mut tag, mut tag_list) = (None, None);
        for (name, value) in fields {
            let misc = &mut fragment.misc;
            match *name {
                "flags" => fragment.flags = ModFlags::from_bits_retain(value.bits()?),
                "keywordFlags" => {
                    fragment.keyword_flags = KeywordFlags::from_bits_retain(value.bits()?);
                }
                "tag" => tag = Some(value.tag()?),
                "tagList" => tag_list = Some(value),
                "modSuffix" => misc.mod_suffix = Some(value.text()?),
                "addToAura" => misc.add_to_aura = Some(value.bool()?),
                "onlyAddToBanners" => misc.only_add_to_banners = Some(value.bool()?),
                "newAura" => misc.new_aura = Some(value.bool()?),
                "newAuraOnlyAllies" => misc.new_aura_only_allies = Some(value.bool()?),
                "addToMinion" => misc.add_to_minion = Some(value.bool()?),
                "addToMinionTag" => misc.add_to_minion_tag = Some(value.tag()?),
                "playerTag" => misc.player_tag = Some(value.tag()?),
                "playerTagList" => misc.player_tag_list = Some(value.list(At::tag)?),
                "addToSkill" => misc.add_to_skill = Some(value.tag()?),
                "applyToEnemy" => misc.apply_to_enemy = Some(value.bool()?),
                "actorEnemy" => misc.actor_enemy = Some(value.bool()?),
                _ => return value.fail(RecordProblem::UnexpectedField),
            }
        }
        fragment.tags = match (tag, tag_list, items) {
            (None, None, []) => TagSpec::None,
            (Some(_), Some(list), _) => return list.fail(RecordProblem::UnexpectedField),
            (Some(tag), None, []) => TagSpec::One(tag),
            (None, Some(list), []) => TagSpec::List(list.list(At::tag)?),
            (Some(_), None, _) => TagSpec::PerMod(per_mod(items, "tag")?),
            (None, Some(_), _) => TagSpec::PerMod(per_mod(items, "tagList")?),
            (None, None, [first, ..]) => return first.fail(RecordProblem::UnexpectedField),
        };
        Ok(fragment)
    }
}

/// The tags of each mod: `[i].tag` (optional) or `[i].tagList` (required), the only field of
/// each item; the first item must have it, or PoB would not read the items.
fn per_mod(items: &[At<'_>], field: &str) -> Result<Box<[Box<[Tag]>]>, Problem> {
    items
        .iter()
        .enumerate()
        .map(|(index, item)| {
            only_fields(item, &[field])?;
            match item.opt_field(field)? {
                Some(tag) if field == "tag" => Ok(Box::from([tag.tag()?])),
                Some(list) => list.list(At::tag),
                None if field == "tag" && index > 0 => Ok(Box::default()),
                None => item.field(field).map(|_| Box::default()),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use tc_core::canon::{self, CanonValue};
    use tc_core::model::TagKind;

    use super::*;

    const COND: &str = r#"{"type":"Condition","var":"FullLife"}"#;
    const SKILL: &str = r#"{"skillName":"Arc","type":"SkillName"}"#;

    fn decode(text: &str) -> Result<Fragment, String> {
        let value: CanonValue = canon::decode(text.as_bytes()).unwrap();
        Fragment::decode(&At::root(&value))
            .map_err(|Problem { path, problem }| format!("{path} {problem}"))
    }

    fn tag(text: &str) -> Tag {
        Tag::try_from(&canon::decode(text.as_bytes()).unwrap()).unwrap()
    }

    #[test]
    fn decode_reads_every_field_parse_mod_reads_and_keeps_false() {
        let text = format!(
            r#"{{"actorEnemy":false,"addToAura":true,"addToMinion":true,"addToMinionTag":{SKILL},"addToSkill":{SKILL},"applyToEnemy":true,"flags":8,"keywordFlags":2,"modSuffix":"Taken","newAura":true,"newAuraOnlyAllies":false,"onlyAddToBanners":true,"playerTag":{COND},"playerTagList":[{COND},{SKILL}],"tag":{COND}}}"#
        );
        let want = Fragment {
            flags: ModFlags::from_bits_retain(8),
            keyword_flags: KeywordFlags::from_bits_retain(2),
            tags: TagSpec::One(tag(COND)),
            misc: Misc {
                mod_suffix: Some("Taken".into()),
                add_to_aura: Some(true),
                only_add_to_banners: Some(true),
                new_aura: Some(true),
                new_aura_only_allies: Some(false),
                add_to_minion: Some(true),
                add_to_minion_tag: Some(tag(SKILL)),
                player_tag: Some(tag(COND)),
                player_tag_list: Some(Box::from([tag(COND), tag(SKILL)])),
                add_to_skill: Some(tag(SKILL)),
                apply_to_enemy: Some(true),
                actor_enemy: Some(false),
            },
        };
        assert_eq!(decode(&text), Ok(want));
        assert_eq!(decode(r#"{"$t":"empty"}"#), Ok(Fragment::default()));
    }

    #[test]
    fn decode_tags_are_one_a_list_or_per_mod() {
        let tags = |text: &str| decode(text).map(|fragment| fragment.tags);
        assert_eq!(
            tags(&format!(r#"{{"tagList":[{SKILL},{COND}]}}"#)),
            Ok(TagSpec::List(Box::from([tag(SKILL), tag(COND)])))
        );
        assert_eq!(
            tags(&format!(
                r##"{{"#1":{{"tag":{SKILL}}},"#2":{{"$t":"empty"}},"tag":{COND}}}"##
            )),
            Ok(TagSpec::PerMod(Box::from([
                Box::from([tag(SKILL)]),
                Box::default()
            ])))
        );
        assert_eq!(
            tags(&format!(
                r##"{{"#1":{{"tagList":[{SKILL},{COND}]}},"#2":{{"tagList":{{"$t":"empty"}}}},"tagList":{{"$t":"empty"}}}}"##
            )),
            Ok(TagSpec::PerMod(Box::from([
                Box::from([tag(SKILL), tag(COND)]),
                Box::default(),
            ])))
        );
        let one = tags(&format!(r#"{{"tag":{COND}}}"#)).unwrap();
        assert!(matches!(&one, TagSpec::One(t) if matches!(t.kind, TagKind::Condition(_))));
    }

    #[test]
    fn decode_fails_closed_at_the_path_of_the_first_problem() {
        let cases = [
            (r#""Taken""#.to_owned(), " wrong value type"),
            (
                r#"{"modsuffix":"Taken"}"#.to_owned(),
                "/modsuffix unexpected field",
            ),
            (r#"{"flags":"8"}"#.to_owned(), "/flags wrong value type"),
            (r#"{"flags":-1}"#.to_owned(), "/flags wrong value type"),
            (r#"{"newAura":1}"#.to_owned(), "/newAura wrong value type"),
            (r#"{"tag":"FullLife"}"#.to_owned(), "/tag invalid mod"),
            (
                format!(r#"{{"tag":{COND},"tagList":{{"$t":"empty"}}}}"#),
                "/tagList unexpected field",
            ),
            (
                format!(r#"[{{"tag":{COND}}}]"#),
                "/#1 unexpected field",
            ),
            (
                format!(r##"{{"#2":{{"tag":{COND}}},"tag":{COND}}}"##),
                "/#2 unexpected field",
            ),
            (
                format!(r##"{{"#1":{{"$t":"empty"}},"tag":{COND}}}"##),
                "/#1/tag missing field",
            ),
            (
                format!(r##"{{"#1":{{"tag":{COND},"x":1}},"tag":{COND}}}"##),
                "/#1/x unexpected field",
            ),
            (
                r##"{"#1":{"tagList":{"$t":"empty"}},"#2":{"$t":"empty"},"tagList":{"$t":"empty"}}"##
                    .to_owned(),
                "/#2/tagList missing field",
            ),
        ];
        for (text, want) in cases {
            assert_eq!(decode(&text).unwrap_err(), want, "{text}");
        }
    }
}
