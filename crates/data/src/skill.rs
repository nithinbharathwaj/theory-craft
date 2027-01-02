//! Skill data: skills, gems, and the functions the data embeds.

// Behaviour reference: Data.lua skills and gems (lines 961-1116), CalcTools.lua
// buildSkillInstanceStats (lines 161-231), CalcActiveSkill.lua support levels (lines 756-800)
// @ 868135ae

mod global_effect;
mod instance;
mod level;
mod stat_set;

use serde::Deserialize;
use tc_core::canon::{CanonKey, CanonValue};
use tc_core::model::{FnRef, SkillTypeId};

use crate::class::Attributes;
use crate::error::RecordProblem;
use crate::read::{At, Problem};
use crate::stat_map::StatMap;

pub use instance::{AltQuality, Instance, InstanceError};
pub use level::{Interpolation, Levels, SkillLevel, StatSetLevel};
pub use stat_set::{StatSet, StatValue};

/// A skill, PoB's granted effect, from `data.skills`.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct Skill {
    /// PoB's key, such as `ArcPlayer`.
    pub id: Box<str>,
    /// The skill's name.
    pub name: Box<str>,
    /// Whether the skill is a support.
    pub support: bool,
    /// PoB's `hidden`: not shown as a support, nor counted by `Multiplier:SupportCount`.
    pub hidden: bool,
    /// Whether an item grants the skill.
    pub from_item: bool,
    /// Whether a passive grants the skill.
    pub from_tree: bool,
    /// PoB's `isTrigger`: a support that triggers the skills it supports.
    pub is_trigger: bool,
    /// PoB's `cannotBeSupported`.
    pub cannot_be_supported: bool,
    /// PoB's `supportContext`: the kind of skill this version of a support applies to, for a
    /// support with one version for attacks and one for spells.
    pub support_context: Option<SupportContext>,
    /// PoB's `gemFamily`: a support supersedes another of the same family.
    pub gem_family: Box<[Box<str>]>,
    /// PoB's `addFlags`: the skill flags a support sets on the skills it supports, ascending.
    pub add_flags: Box<[Box<str>]>,
    /// Whether one of the skill's mods is a global effect, as PoB's calculation sees it: its
    /// own mods, and those its stat sets take from the skill stat map.
    pub has_global_effect: bool,
    /// PoB's `grantsThornsDamage`.
    pub grants_thorns_damage: bool,
    /// PoB's `ignoreMinionTypes`: a support matches the skill's own types, not its minion's.
    pub ignore_minion_types: bool,
    /// The minions the skill summons, PoB's `minionList`, in order; `None` without one.
    pub minion_list: Option<Box<[Box<str>]>>,
    /// The skill's gem colour, if it has one.
    pub colour: Option<Colour>,
    /// The name of the item base whose skill this is, for an item's skill.
    pub base_type_name: Option<Box<str>>,
    /// The totem the skill summons, by the game's number, for a totem skill.
    pub skill_totem_id: Option<u32>,
    /// The base time of one use, in seconds, if the skill has one.
    pub cast_time: Option<f64>,
    /// The skill's types, ascending.
    pub skill_types: Box<[SkillTypeId]>,
    /// The types of the skill's minions, ascending, which a support's required types may match.
    pub minion_skill_types: Box<[SkillTypeId]>,
    /// The types a support adds to the skills it supports.
    pub add_skill_types: Box<[SkillTypeId]>,
    /// The types a support requires, as PoB's postfix expression of types and operators.
    pub require_skill_types: Box<[SkillTypeId]>,
    /// The types a support excludes, as PoB's postfix expression.
    pub exclude_skill_types: Box<[SkillTypeId]>,
    /// The weapon types the skill can use, ascending; empty for any.
    pub weapon_types: Box<[Box<str>]>,
    /// The stats quality grants.
    pub quality_stats: Box<[StatValue]>,
    /// The stats the alternate quality grants.
    pub alt_quality_stats: Box<[StatValue]>,
    /// The skill's levels.
    pub levels: Levels<SkillLevel>,
    /// The skill's stat sets, in PoB's order.
    pub stat_sets: Box<[StatSet]>,
    /// The skill's own stat map, outside its stat sets.
    pub stat_map: StatMap,
    /// PoB's `preDamageFunc`, run before the skill's damage is calculated.
    pub pre_damage: Option<FnRef>,
}

/// The kind of skill a version of a support applies to, from the `(<<support_context_…>>)` its
/// name had in the data.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SupportContext {
    /// Attacks.
    Attack,
    /// Spells.
    Spell,
}

/// A gem colour, PoB's `color` 1 to 4.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Colour {
    /// Red, a strength gem.
    Red,
    /// Green, a dexterity gem.
    Green,
    /// Blue, an intelligence gem.
    Blue,
    /// White.
    White,
}

/// The fields of a skill record this crate does not read: gem selector and tooltip text, and
/// minion data, which minion skills read.
const SKILL_IGNORED: [&str; 8] = [
    "description",
    "flavourText",
    "icon",
    "isLineage",
    "legacy",
    "minionHasItemSet",
    "minionUses",
    "parts",
];

impl Skill {
    /// Reads a skills record, whose stat sets map the stats they do not map themselves through
    /// the skill stat map `global`.
    pub(crate) fn read(at: &At<'_>, global: &StatMap) -> Result<Self, Problem> {
        let stat_sets = at.field("statSets")?.list(StatSet::read)?;
        let skill = Self {
            id: at.field("id")?.text()?,
            name: at.field("name")?.text()?,
            support: flag(at, "support")?,
            hidden: flag(at, "hidden")?,
            from_item: flag(at, "fromItem")?,
            from_tree: flag(at, "fromTree")?,
            is_trigger: flag(at, "isTrigger")?,
            cannot_be_supported: flag(at, "cannotBeSupported")?,
            support_context: at
                .opt_field("supportContext")?
                .map(|context| match context.str()? {
                    "attack" => Ok(SupportContext::Attack),
                    "spell" => Ok(SupportContext::Spell),
                    _ => context.fail(RecordProblem::WrongType),
                })
                .transpose()?,
            gem_family: at
                .opt_field("gemFamily")?
                .map_or(Ok(Box::default()), |family| family.list(At::text))?,
            add_flags: name_set(at, "addFlags")?,
            has_global_effect: flag(at, "hasGlobalEffect")?
                || global_effect::inherits_global_effect(&stat_sets, global),
            grants_thorns_damage: flag(at, "grantsThornsDamage")?,
            ignore_minion_types: flag(at, "ignoreMinionTypes")?,
            minion_list: at
                .opt_field("minionList")?
                .map(|list| list.list(At::text))
                .transpose()?,
            colour: at
                .opt_field("color")?
                .map(|colour| match colour.u32()? {
                    1 => Ok(Colour::Red),
                    2 => Ok(Colour::Green),
                    3 => Ok(Colour::Blue),
                    4 => Ok(Colour::White),
                    _ => colour.fail(RecordProblem::WrongType),
                })
                .transpose()?,
            base_type_name: at
                .opt_field("baseTypeName")?
                .map(|name| name.text())
                .transpose()?,
            skill_totem_id: at
                .opt_field("skillTotemId")?
                .map(|id| id.u32())
                .transpose()?,
            cast_time: at.opt_field("castTime")?.map(|t| t.number()).transpose()?,
            skill_types: type_set(at, "skillTypes")?,
            minion_skill_types: type_set(at, "minionSkillTypes")?,
            add_skill_types: type_list(at, "addSkillTypes")?,
            require_skill_types: type_list(at, "requireSkillTypes")?,
            exclude_skill_types: type_list(at, "excludeSkillTypes")?,
            weapon_types: name_set(at, "weaponTypes")?,
            quality_stats: quality_stats(at, "qualityStats")?,
            alt_quality_stats: quality_stats(at, "altQualityStats")?,
            levels: Levels::read(&at.field("levels")?, SkillLevel::read)?,
            stat_sets,
            stat_map: StatMap::read(&at.field("statMap")?)?,
            pre_damage: at
                .opt_field("preDamageFunc")?
                .map(|f| f.function())
                .transpose()?,
        };
        at.only_fields(&[&SKILL_READ, &SKILL_IGNORED])?;
        Ok(skill)
    }
}

/// The fields [`Skill::read`] reads.
const SKILL_READ: [&str; 32] = [
    "id",
    "name",
    "modSource",
    "support",
    "hidden",
    "fromItem",
    "fromTree",
    "isTrigger",
    "cannotBeSupported",
    "supportContext",
    "gemFamily",
    "addFlags",
    "hasGlobalEffect",
    "grantsThornsDamage",
    "ignoreMinionTypes",
    "minionList",
    "color",
    "baseTypeName",
    "skillTotemId",
    "castTime",
    "skillTypes",
    "minionSkillTypes",
    "addSkillTypes",
    "requireSkillTypes",
    "excludeSkillTypes",
    "weaponTypes",
    "qualityStats",
    "altQualityStats",
    "levels",
    "statSets",
    "statMap",
    "preDamageFunc",
];

/// A gem, from PoB's `data.gems`.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Gem {
    /// PoB's key, such as `Metadata/Items/Gems/SkillGemArc`.
    pub id: Box<str>,
    /// The gem's name.
    pub name: Box<str>,
    /// The game's id of the gem item.
    pub game_id: Box<str>,
    /// The game's id of this variant of the gem.
    pub variant_id: Box<str>,
    /// The name of the gem's base type, if PoB gives one.
    pub base_type_name: Option<Box<str>>,
    /// PoB's `secondaryEffectName`, set when the game gives the gem effect a secondary support
    /// name. A granted support's item skill is looked up by it instead of by the gem's name,
    /// which it may equal.
    pub secondary_effect_name: Option<Box<str>>,
    /// PoB's `gemType`, such as `Support`.
    pub gem_type: Box<str>,
    /// The gem's tags, ascending, such as `spell`.
    pub tags: Box<[Box<str>]>,
    /// The attributes the gem requires, in PoB's percentage weights.
    pub requirements: Attributes,
    /// The highest level the gem reaches without bonuses.
    pub natural_max_level: u32,
    /// Whether this is a unique item's own triggered version of a skill gem.
    pub unique_triggered: bool,
    /// The id of the [`Skill`] the gem grants first, PoB's `grantedEffectId`.
    pub granted_effect: Box<str>,
    /// The ids of every skill the gem grants, in PoB's `grantedEffectList` order.
    pub skills: Box<[Box<str>]>,
    /// The ids of the other skills the gem grants, PoB's `additionalGrantedEffectId1`, `…2`, …
    /// up to the first one missing.
    pub additional_granted_effects: Box<[Box<str>]>,
}

/// The fields of a gem record this crate does not read: display data and the additional skill
/// ids `skills` already lists.
const GEM_IGNORED: [&str; 12] = [
    "Tier",
    "additionalStatSet1",
    "additionalStatSet2",
    "additionalStatSet3",
    "additionalStatSet4",
    "additionalStatSet5",
    "gemFamily",
    "grantedEffectDisplayOrder",
    "tagString",
    "weaponRequirements",
    "id",
    "name",
];

/// The fields [`Gem::read`] reads, beside `id` and `name`.
const GEM_READ: [&str; 17] = [
    "gameId",
    "variantId",
    "baseTypeName",
    "secondaryEffectName",
    "gemType",
    "tags",
    "reqStr",
    "reqDex",
    "reqInt",
    "naturalMaxLevel",
    "uniqueTriggered",
    "grantedEffectId",
    "grantedEffectIds",
    "additionalGrantedEffectId1",
    "additionalGrantedEffectId2",
    "additionalGrantedEffectId3",
    "additionalGrantedEffectId4",
];

impl Gem {
    /// Reads a gems record.
    pub(crate) fn read(at: &At<'_>) -> Result<Self, Problem> {
        let gem = Self {
            id: at.field("id")?.text()?,
            name: at.field("name")?.text()?,
            game_id: at.field("gameId")?.text()?,
            variant_id: at.field("variantId")?.text()?,
            base_type_name: at
                .opt_field("baseTypeName")?
                .map(|n| n.text())
                .transpose()?,
            secondary_effect_name: at
                .opt_field("secondaryEffectName")?
                .map(|n| n.text())
                .transpose()?,
            gem_type: at.field("gemType")?.text()?,
            tags: name_set(at, "tags")?,
            requirements: Attributes {
                strength: at.field("reqStr")?.u32()?,
                dexterity: at.field("reqDex")?.u32()?,
                intelligence: at.field("reqInt")?.u32()?,
            },
            natural_max_level: at.field("naturalMaxLevel")?.u32()?,
            unique_triggered: flag(at, "uniqueTriggered")?,
            granted_effect: at.field("grantedEffectId")?.text()?,
            skills: at.field("grantedEffectIds")?.list(At::text)?,
            additional_granted_effects: (1..)
                .map_while(|i| {
                    at.opt_field(&format!("additionalGrantedEffectId{i}"))
                        .transpose()
                })
                .map(|id| id?.text())
                .collect::<Result<_, _>>()?,
        };
        at.only_fields(&[&GEM_READ, &GEM_IGNORED])?;
        Ok(gem)
    }
}

/// A Lua function in the data, which the engine implements under its key (ADR-0002 §4).
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[non_exhaustive]
pub struct EmbeddedFunction {
    /// The function's stable key: the record it is in and its path there, such as
    /// `skill:ArcPlayer/statSets/1/preDamageFunc`.
    pub key: Box<str>,
    /// Where PoB defines it: `<file relative to PoB src/>:<line>`.
    pub site: Box<str>,
}

/// A boolean field that is false when absent.
fn flag(at: &At<'_>, name: &str) -> Result<bool, Problem> {
    at.opt_field(name)?.map_or(Ok(false), |field| field.bool())
}

/// The keys of a set table `{ [key] = true }`, in key order.
fn set_keys<'a>(at: &At<'a>, name: &str) -> Result<Vec<(&'a CanonKey, At<'a>)>, Problem> {
    let Some(set) = at.opt_field(name)? else {
        return Ok(Vec::new());
    };
    let entries = set.entries()?;
    for (_, member) in &entries {
        if member.value() != &CanonValue::Bool(true) {
            return member.fail(RecordProblem::WrongType);
        }
    }
    Ok(entries)
}

/// A set of names, such as `{ Bow = true }`.
pub(crate) fn name_set(at: &At<'_>, name: &str) -> Result<Box<[Box<str>]>, Problem> {
    set_keys(at, name)?
        .into_iter()
        .map(|(key, member)| match key {
            CanonKey::Str(text) => Ok(text.as_str().into()),
            CanonKey::Int(_) => member.fail(RecordProblem::WrongType),
        })
        .collect()
}

/// A set of skill types, keyed by PoB's numbers.
fn type_set(at: &At<'_>, name: &str) -> Result<Box<[SkillTypeId]>, Problem> {
    set_keys(at, name)?
        .into_iter()
        .map(|(key, member)| match key {
            CanonKey::Int(index) => match u32::try_from(index.get()) {
                Ok(number) => skill_type(&member, f64::from(number)),
                Err(_) => member.fail(RecordProblem::WrongType),
            },
            CanonKey::Str(_) => member.fail(RecordProblem::WrongType),
        })
        .collect()
}

/// A list of skill types and operators.
fn type_list(at: &At<'_>, name: &str) -> Result<Box<[SkillTypeId]>, Problem> {
    let Some(list) = at.opt_field(name)? else {
        return Ok(Box::default());
    };
    list.list(|item| skill_type(item, item.number()?))
}

fn skill_type(at: &At<'_>, value: f64) -> Result<SkillTypeId, Problem> {
    SkillTypeId::from_pob(value).map_or_else(|| at.fail(RecordProblem::WrongType), Ok)
}

/// A list of `{ stat, value, … }` triples; the third item is not read at the pin.
fn quality_stats(at: &At<'_>, name: &str) -> Result<Box<[StatValue]>, Problem> {
    let Some(list) = at.opt_field(name)? else {
        return Ok(Box::default());
    };
    list.list(StatValue::read)
}

#[cfg(test)]
mod tests {
    use tc_core::canon;

    use super::*;

    const ARC: &str = r##"{"castTime":1.1,"color":3,"id":"ArcPlayer","levels":[{"cost":{"Mana":8},"levelRequirement":0}],"modSource":"Skill:ArcPlayer","name":"Arc","qualityStats":[["number_of_chains",0.1,[0]]],"requireSkillTypes":[1,2,4],"skillTypes":{"#2":true,"#19":true},"statMap":{"$t":"empty"},"statSets":[{"baseFlags":{"spell":true},"constantStats":[["shock_effect_+%",50]],"label":"Arc","levels":[{"#1":1,"#2":20,"actorLevel":1,"statInterpolation":[1,3]}],"statDescriptionScope":"s","statMap":{"x_stat":[{"flags":0,"keywordFlags":0,"name":"Damage","type":"MORE"}]},"stats":["spell_minimum_base_lightning_damage","spell_maximum_base_lightning_damage"]}],"support":false,"weaponTypes":{"Bow":true,"Staff":true}}"##;

    const GEM: &str = r#"{"Tier":2,"additionalGrantedEffectId1":"ArcTwo","gameId":"Metadata/G","gemType":"Spell","grantedEffectId":"ArcPlayer","grantedEffectIds":["ArcPlayer","ArcTwo"],"id":"Metadata/Arc","name":"Arc","naturalMaxLevel":20,"reqDex":0,"reqInt":100,"reqStr":0,"tagString":"Spell","tags":{"lightning":true,"spell":true},"variantId":"Arc"}"#;

    fn skill(at: &At<'_>) -> Result<Skill, Problem> {
        Skill::read(at, &StatMap::default())
    }

    fn read<T>(json: &str, read: fn(&At<'_>) -> Result<T, Problem>) -> Result<T, String> {
        let value = canon::decode(json.as_bytes()).unwrap();
        read(&At::root(&value)).map_err(|Problem { path, problem }| format!("{path} {problem}"))
    }

    #[test]
    fn skill_read_gives_each_field() {
        let arc = read(ARC, skill).unwrap();
        assert_eq!(
            (&*arc.id, &*arc.name, arc.cast_time),
            ("ArcPlayer", "Arc", Some(1.1))
        );
        assert!(!arc.support && !arc.hidden && arc.pre_damage.is_none());
        let types = |ids: &[SkillTypeId]| ids.iter().map(|t| t.pob_value()).collect::<Vec<_>>();
        assert_eq!(types(&arc.skill_types), [2.0, 19.0]);
        assert_eq!(types(&arc.require_skill_types), [1.0, 2.0, 4.0]);
        assert!(arc.add_skill_types.is_empty());
        assert_eq!(&*arc.weapon_types, [Box::from("Bow"), Box::from("Staff")]);
        assert_eq!(
            &*arc.quality_stats,
            [StatValue {
                stat: "number_of_chains".into(),
                value: 0.1
            }]
        );
        assert_eq!(arc.levels.get(1).map(|l| l.cost.len()), Some(1));
        let [set] = &*arc.stat_sets else {
            panic!("{:?}", arc.stat_sets);
        };
        assert_eq!(
            (&*set.label, &*set.base_flags),
            ("Arc", &[Box::from("spell")][..])
        );
        assert_eq!((set.stats.len(), set.constant_stats.len()), (2, 1));
        let level = set.levels.get(1).unwrap();
        assert_eq!(
            (&*level.values, &*level.interpolation),
            (
                &[1.0, 20.0][..],
                &[Interpolation::Fixed, Interpolation::Effectiveness][..]
            )
        );
        assert!(set.stat_map.get("x_stat").is_some());
        assert!(set.false_base_flags.is_empty());
    }

    #[test]
    fn skill_read_keeps_base_flags_set_false_apart() {
        let json = ARC.replacen(
            r#""baseFlags":{"spell":true}"#,
            r#""baseFlags":{"hit":false,"spell":true},"infoMessage":"i""#,
            1,
        );
        let arc = read(&json, skill).unwrap();
        let [set] = &*arc.stat_sets else {
            panic!("{:?}", arc.stat_sets);
        };
        assert_eq!(
            (&*set.base_flags, &*set.false_base_flags),
            (&[Box::from("spell")][..], &[Box::from("hit")][..])
        );
        let json = ARC.replacen(r#""spell":true"#, r#""spell":1"#, 1);
        assert_eq!(
            read(&json, skill).unwrap_err(),
            "/statSets/#1/baseFlags/spell wrong value type"
        );
    }

    #[test]
    fn skill_read_unknown_or_malformed_fields_are_errors_at_their_path() {
        let cases = [
            (
                r#""support":false"#,
                r#""support":false,"newField":1"#,
                "/newField unexpected field",
            ),
            (
                r##""#19":true"##,
                r##""#19":false"##,
                "/skillTypes/#19 wrong value type",
            ),
            (
                r#"[1,2,4]"#,
                r#"[1,2.5]"#,
                "/requireSkillTypes/#2 wrong value type",
            ),
            (
                r#""Bow":true"#,
                r#""Bow":1"#,
                "/weaponTypes/Bow wrong value type",
            ),
            (
                r#""statDescriptionScope":"s","#,
                r#""scope":"s","#,
                "/statSets/#1/scope unexpected field",
            ),
            (
                r#""support":false"#,
                r#""support":false,"preDamageFunc":1"#,
                "/preDamageFunc wrong value type",
            ),
            (
                r#""levels":[{"cost""#,
                r#""lvls":[{"cost""#,
                "/levels missing field",
            ),
        ];
        for (from, to, want) in cases {
            assert!(ARC.contains(from), "{from}");
            let json = ARC.replacen(from, to, 1);
            assert_eq!(read(&json, skill).unwrap_err(), want, "{to}");
        }
    }

    #[test]
    fn skill_read_gives_support_and_calculation_fields() {
        let json = ARC.replacen(
            r#""support":false"#,
            r##""addFlags":{"totem":true},"baseTypeName":"Arc Staff","gemFamily":["Chain","Arc"],"grantsThornsDamage":true,"ignoreMinionTypes":true,"minionList":["RaisedZombie"],"minionSkillTypes":{"#3":true,"#1":true},"skillTotemId":5,"support":true,"supportContext":"spell""##,
            1,
        );
        let arc = read(&json, skill).unwrap();
        assert_eq!(
            (arc.support_context, arc.colour, arc.skill_totem_id),
            (Some(SupportContext::Spell), Some(Colour::Blue), Some(5))
        );
        assert_eq!(&*arc.gem_family, [Box::from("Chain"), Box::from("Arc")]);
        assert_eq!(&*arc.add_flags, [Box::from("totem")]);
        assert_eq!(arc.base_type_name.as_deref(), Some("Arc Staff"));
        assert!(arc.grants_thorns_damage && arc.ignore_minion_types);
        let minion = arc.minion_skill_types.iter().map(|t| t.pob_value());
        assert_eq!(minion.collect::<Vec<_>>(), [1.0, 3.0]);
        assert_eq!(
            arc.minion_list.as_deref(),
            Some(&[Box::from("RaisedZombie")][..])
        );
        let bare = read(ARC, skill).unwrap();
        assert!(bare.minion_skill_types.is_empty());
        assert_eq!(bare.minion_list, None);
        assert_eq!((bare.support_context, bare.skill_totem_id), (None, None));
        assert!(bare.gem_family.is_empty() && bare.add_flags.is_empty());
        for (from, to, want) in [
            (
                r#""support":false"#,
                r#""support":false,"supportContext":"melee""#,
                "/supportContext wrong value type",
            ),
            (r#""color":3"#, r#""color":5"#, "/color wrong value type"),
        ] {
            let json = ARC.replacen(from, to, 1);
            assert_eq!(read(&json, skill).unwrap_err(), want, "{to}");
        }
    }

    const GLOBAL_EFFECT: &str = r##"{"#1":{"effectType":"Buff","type":"GlobalEffect"},"flags":0,"keywordFlags":0,"name":"Damage","type":"MORE"}"##;

    /// Whether ARC has a global effect under the skill stat map entry `entry` for `stat`.
    fn global_effect_through(stat: &str, entry: &str) -> bool {
        let global = canon::decode(format!(r#"{{"{stat}":{entry}}}"#).as_bytes()).unwrap();
        let global = StatMap::read(&At::root(&global)).unwrap();
        let arc = ARC.replacen(r#""stats":["#, r#""stats":["x_stat","#, 1);
        let value = canon::decode(arc.as_bytes()).unwrap();
        Skill::read(&At::root(&value), &global)
            .unwrap()
            .has_global_effect
    }

    #[test]
    fn skill_read_has_a_global_effect_its_stat_sets_take_from_the_skill_stat_map() {
        let tagged = format!("[{GLOBAL_EFFECT}]");
        assert!(global_effect_through(
            "spell_minimum_base_lightning_damage",
            &tagged
        ));
        assert!(global_effect_through("shock_effect_+%", &tagged));
        // The stat set maps x_stat itself; an untagged or grouped mod is no global effect.
        assert!(!global_effect_through("x_stat", &tagged));
        let untagged = r#"[{"flags":0,"keywordFlags":0,"name":"Damage","type":"MORE"}]"#;
        assert!(!global_effect_through("shock_effect_+%", untagged));
        let grouped = format!(r##"[{{"#1":{GLOBAL_EFFECT},"div":2}}]"##);
        assert!(!global_effect_through("shock_effect_+%", &grouped));
        assert!(!global_effect_through("unused_stat", &tagged));
        let own = ARC.replacen(
            r#""support":false"#,
            r#""hasGlobalEffect":true,"support":false"#,
            1,
        );
        assert!(read(&own, skill).unwrap().has_global_effect);
    }

    #[test]
    fn gem_read_gives_each_field_and_rejects_unknown_ones() {
        let gem = read(GEM, Gem::read).unwrap();
        assert_eq!(
            (&*gem.id, &*gem.game_id, &*gem.variant_id, &*gem.gem_type),
            ("Metadata/Arc", "Metadata/G", "Arc", "Spell")
        );
        assert_eq!(&*gem.tags, [Box::from("lightning"), Box::from("spell")]);
        assert_eq!(
            gem.requirements,
            Attributes {
                strength: 0,
                dexterity: 0,
                intelligence: 100
            }
        );
        assert_eq!(
            (
                gem.natural_max_level,
                gem.unique_triggered,
                gem.base_type_name
            ),
            (20, false, None)
        );
        assert_eq!(&*gem.skills, [Box::from("ArcPlayer"), Box::from("ArcTwo")]);
        assert_eq!(&*gem.additional_granted_effects, [Box::from("ArcTwo")]);
        assert_eq!(gem.secondary_effect_name, None);
        let secondary = GEM.replacen(
            r#""Tier":2"#,
            r#""Tier":2,"secondaryEffectName":"Arc Burst""#,
            1,
        );
        let secondary = read(&secondary, Gem::read).unwrap().secondary_effect_name;
        assert_eq!(secondary.as_deref(), Some("Arc Burst"));
        let unknown = GEM.replacen(r#""Tier":2"#, r#""Tier":2,"vaalGem":true"#, 1);
        assert_eq!(
            read(&unknown, Gem::read).unwrap_err(),
            "/vaalGem unexpected field"
        );
        let missing = GEM.replacen(r#""reqDex":0,"#, "", 1);
        assert_eq!(
            read(&missing, Gem::read).unwrap_err(),
            "/reqDex missing field"
        );
    }
}
