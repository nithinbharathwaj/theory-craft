//! Skill stat maps: how each skill stat becomes mods, from PoB's `data.skillStatMap` and each
//! stat set's own `statMap`.

// Behaviour reference: Data.lua makeSkillMod and the skill stat map (lines 58-73, 961-1020),
// CalcActiveSkill.lua mergeStatSet (lines 80-113) and skillFlag (lines 586-591) @ 868135ae

use tc_core::canon::{CanonKey, TypedPath};
use tc_core::model::ModTemplate;
use tc_core::{Error as CoreError, ModProblem};

use crate::error::RecordProblem;
use crate::read::{At, Problem};

/// Stats and the mods each maps to, ascending by stat.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StatMap {
    entries: Box<[(Box<str>, StatMapping)]>,
}

/// How one stat maps to mods: PoB's stat map entry.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct StatMapping {
    /// The mods and groups, in PoB's order.
    pub parts: Box<[MapPart]>,
    /// How the stat's value scales into the value of each mod of [`MapPart::Mod`].
    pub scale: Scale,
    /// PoB's `skillFlag`: the skill flag a nonzero stat sets.
    pub skill_flag: Option<Box<str>>,
    /// PoB's `fakeHitAilment`: the ailment a nonzero stat lets a skill without hits inflict.
    pub fake_hit_ailment: Option<Box<str>>,
}

/// One item of a stat map entry.
#[derive(Clone, Debug, PartialEq)]
pub enum MapPart {
    /// A mod, scaled by its entry's [`Scale`].
    Mod(ModTemplate),
    /// A group of mods that shares its own scale, PoB's `{ mod(…), …, div = 1000 }`.
    Group {
        /// The mods, in PoB's order.
        mods: Box<[ModTemplate]>,
        /// The group's scale, in place of its entry's.
        scale: Scale,
    },
    /// A group PoB merges with the fixed value `true`, `{ flag(…), …, value = true }`: each mod
    /// takes `true` as its value.
    FlagGroup {
        /// The mods, in PoB's order.
        mods: Box<[ModTemplate]>,
    },
    /// A mod table that is no valid template, such as one with its tag passed as `flags`. A
    /// skill that reaches it cannot be calculated as PoB does.
    Invalid {
        /// Where in the mod table the problem is.
        path: TypedPath,
        /// What is wrong there.
        problem: ModProblem,
    },
}

/// PoB's `value`, `mult`, `div` and `base` of a stat map entry or group, each absent unless
/// given: a mod's value is `value`, or else the stat's value times `mult` (and the skill's
/// scalar), divided by `div`, plus `base`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Scale {
    /// A fixed value that replaces the stat's.
    pub value: Option<f64>,
    /// A multiplier.
    pub mult: Option<f64>,
    /// A divisor.
    pub div: Option<f64>,
    /// An addend.
    pub base: Option<f64>,
}

impl StatMap {
    /// The mapping of `stat`, if it has one.
    #[must_use]
    pub fn get(&self, stat: &str) -> Option<&StatMapping> {
        let index = self
            .entries
            .binary_search_by(|(key, _)| (**key).cmp(stat))
            .ok()?;
        self.entries.get(index).map(|(_, mapping)| mapping)
    }

    /// Every stat and its mapping, ascending by stat.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &StatMapping)> {
        self.entries
            .iter()
            .map(|(stat, mapping)| (&**stat, mapping))
    }

    /// The number of stats.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether no stat is mapped.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// A map of `entries`, which must ascend strictly by stat.
    pub(crate) fn from_sorted(entries: Vec<(Box<str>, StatMapping)>) -> Self {
        Self {
            entries: entries.into_boxed_slice(),
        }
    }

    /// Reads a stat set's `statMap` table, keyed by stat.
    pub(crate) fn read(at: &At<'_>) -> Result<Self, Problem> {
        let entries = at
            .entries()?
            .into_iter()
            .map(|(key, entry)| match key {
                CanonKey::Str(stat) => Ok((stat.as_str().into(), StatMapping::read(&entry)?)),
                CanonKey::Int(_) => entry.fail(RecordProblem::UnexpectedField),
            })
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Self::from_sorted(entries))
    }

    /// Reads a record of the skill stat map file, `{ stat, map }`.
    pub(crate) fn read_record(at: &At<'_>) -> Result<(Box<str>, StatMapping), Problem> {
        let stat = at.field("stat")?.text()?;
        Ok((stat, StatMapping::read(&at.field("map")?)?))
    }
}

impl StatMapping {
    fn read(at: &At<'_>) -> Result<Self, Problem> {
        let Split { items, named } = Split::read(at)?;
        let mut scale = Scale::default();
        let mut skill_flag = None;
        let mut fake_hit_ailment = None;
        for (name, field) in named {
            if name == "skillFlag" {
                skill_flag = Some(field.text()?);
            } else if name == "fakeHitAilment" {
                fake_hit_ailment = Some(field.text()?);
            } else {
                scale.read_field(name, &field)?;
            }
        }
        let parts = items.iter().map(MapPart::read).collect::<Result<_, _>>()?;
        Ok(Self {
            parts,
            scale,
            skill_flag,
            fake_hit_ailment,
        })
    }
}

impl MapPart {
    fn read(at: &At<'_>) -> Result<Self, Problem> {
        if at.opt_field("name").is_ok_and(|name| name.is_some()) {
            return Ok(match ModTemplate::try_from(at.value()) {
                Ok(template) => Self::Mod(template),
                Err(CoreError::InvalidMod { path, problem }) => Self::Invalid { path, problem },
                Err(err) => at.fail(RecordProblem::Mod(err))?,
            });
        }
        let Split { items, named } = Split::read(at)?;
        let mut scale = Scale::default();
        let mut flag = false;
        for (name, field) in named {
            // `modOrGroup.value or …`: `false` falls through to the stat's value.
            match (name, field.bool()) {
                ("value", Ok(value)) => flag = value,
                _ => scale.read_field(name, &field)?,
            }
        }
        let mods = items
            .iter()
            .map(|item| {
                ModTemplate::try_from(item.value())
                    .or_else(|err| item.fail(RecordProblem::Mod(err)))
            })
            .collect::<Result<_, _>>()?;
        Ok(if flag {
            Self::FlagGroup { mods }
        } else {
            Self::Group { mods, scale }
        })
    }
}

impl Scale {
    /// Reads the field `name` of an entry or group into the scale; any other field is an error.
    fn read_field(&mut self, name: &str, at: &At<'_>) -> Result<(), Problem> {
        let slot = match name {
            "value" => &mut self.value,
            "mult" => &mut self.mult,
            "div" => &mut self.div,
            "base" => &mut self.base,
            _ => return at.fail(RecordProblem::UnexpectedField),
        };
        *slot = Some(at.number()?);
        Ok(())
    }
}

/// A table read as its sequence items `1..n` and its named fields.
struct Split<'a> {
    items: Vec<At<'a>>,
    named: Vec<(&'a str, At<'a>)>,
}

impl<'a> Split<'a> {
    /// Splits a table, which must have no other keys.
    fn read(at: &At<'a>) -> Result<Self, Problem> {
        let Ok(entries) = at.entries() else {
            return Ok(Self {
                items: at.items()?,
                named: Vec::new(),
            });
        };
        let mut split = Self {
            items: Vec::new(),
            named: Vec::new(),
        };
        for (key, value) in entries {
            match key {
                CanonKey::Int(index)
                    if usize::try_from(index.get()) == Ok(split.items.len() + 1) =>
                {
                    split.items.push(value);
                }
                CanonKey::Int(_) => return value.fail(RecordProblem::UnexpectedField),
                CanonKey::Str(name) => split.named.push((name.as_str(), value)),
            }
        }
        Ok(split)
    }
}

#[cfg(test)]
mod tests {
    use tc_core::canon;
    use tc_core::model::{ModKind, ModName};

    use super::*;

    fn mapping(json: &str) -> Result<StatMapping, Problem> {
        StatMapping::read(&At::root(&canon::decode(json.as_bytes()).unwrap()))
    }

    fn problem(json: &str) -> String {
        let Problem { path, problem } = mapping(json).unwrap_err();
        format!("{path} {problem}")
    }

    const DAZE: &str = r#"{"flags":0,"keywordFlags":0,"name":"DazeChance","type":"BASE"}"#;

    #[test]
    fn read_list_of_mods_gives_templates_and_no_scale() {
        let got = mapping(&format!("[{DAZE}]")).unwrap();
        let [MapPart::Mod(daze)] = &*got.parts else {
            panic!("{got:?}");
        };
        assert_eq!(
            (&daze.name, daze.kind, &daze.value),
            (&ModName::from_pob("DazeChance"), Some(ModKind::Base), &None)
        );
        assert_eq!((got.scale, got.skill_flag), (Scale::default(), None));
    }

    #[test]
    fn read_entry_fields_give_its_scale_and_skill_flag() {
        let json = format!(
            r##"{{"#1":{DAZE},"base":-1,"div":1000,"mult":2,"skillFlag":"arrow","value":100}}"##
        );
        let got = mapping(&json).unwrap();
        let scale = Scale {
            value: Some(100.0),
            mult: Some(2.0),
            div: Some(1000.0),
            base: Some(-1.0),
        };
        assert_eq!((got.parts.len(), got.scale), (1, scale));
        assert_eq!(got.skill_flag.as_deref(), Some("arrow"));
        assert!(mapping(r#"{"$t":"empty"}"#).unwrap().parts.is_empty());
    }

    #[test]
    fn read_group_keeps_its_own_scale() {
        let json = format!(r##"[{{"#1":{DAZE},"#2":{DAZE},"div":1000}},{DAZE}]"##);
        let got = mapping(&json).unwrap();
        let [MapPart::Group { mods, scale }, MapPart::Mod(_)] = &*got.parts else {
            panic!("{got:?}");
        };
        assert_eq!((mods.len(), scale.div), (2, Some(1000.0)));
        assert_eq!(got.scale, Scale::default());
    }

    #[test]
    fn read_mod_that_is_no_template_is_an_invalid_part() {
        let json = r##"[{"flags":{"type":"Condition","var":"Leeching"},"keywordFlags":0,"name":"AvoidStun","type":"BASE","value":100}]"##;
        let got = mapping(json).unwrap();
        assert_eq!(
            &*got.parts,
            [MapPart::Invalid {
                path: TypedPath::parse("/flags").unwrap(),
                problem: ModProblem::WrongType
            }]
        );
    }

    #[test]
    fn read_entry_fake_hit_ailment_is_kept() {
        let got = mapping(r#"{"fakeHitAilment":"Chill"}"#).unwrap();
        assert_eq!(got.fake_hit_ailment.as_deref(), Some("Chill"));
        assert_eq!(
            mapping(&format!("[{DAZE}]")).unwrap().fake_hit_ailment,
            None
        );
    }

    #[test]
    fn read_group_with_a_true_value_is_a_flag_group_and_false_is_no_value() {
        let json = format!(
            r##"[{{"#1":{DAZE},"#2":{DAZE},"value":true}},{{"#1":{DAZE},"div":2,"value":false}}]"##
        );
        let got = mapping(&json).unwrap();
        let [MapPart::FlagGroup { mods }, MapPart::Group { scale, .. }] = &*got.parts else {
            panic!("{got:?}");
        };
        assert_eq!(mods.len(), 2);
        let halved = Scale {
            div: Some(2.0),
            ..Scale::default()
        };
        assert_eq!(*scale, halved);
    }

    #[test]
    fn read_unknown_or_malformed_fields_are_errors_at_their_path() {
        let cases = [
            (
                format!(r##"{{"#1":{DAZE},"scalar":2}}"##),
                "/scalar unexpected field",
            ),
            (
                format!(r##"{{"#1":{DAZE},"#3":{DAZE}}}"##),
                "/#3 unexpected field",
            ),
            (
                format!(r##"{{"#1":{DAZE},"div":"x"}}"##),
                "/div wrong value type",
            ),
            (
                r#"{"skillFlag":1}"#.to_owned(),
                "/skillFlag wrong value type",
            ),
            (
                format!(r##"[{{"#1":{DAZE},"mult":2,"x":1}}]"##),
                "/#1/x unexpected field",
            ),
            (r#"[[{"name":"A"}]]"#.to_owned(), "/#1/#1 invalid mod"),
            ("[1]".to_owned(), "/#1 wrong value type"),
            ("1".to_owned(), " wrong value type"),
        ];
        for (json, want) in cases {
            assert_eq!(problem(&json), want, "{json}");
        }
    }

    #[test]
    fn stat_map_get_finds_each_stat_of_a_stat_set_table() {
        let json = format!(r#"{{"a_stat":[{DAZE}],"b_stat":{{"$t":"empty"}}}}"#);
        let map = StatMap::read(&At::root(&canon::decode(json.as_bytes()).unwrap())).unwrap();
        assert_eq!(map.len(), 2);
        assert_eq!(map.get("a_stat").map(|m| m.parts.len()), Some(1));
        assert_eq!(map.get("b_stat").map(|m| m.parts.len()), Some(0));
        assert!(map.get("c_stat").is_none());
        let stats: Vec<&str> = map.iter().map(|(stat, _)| stat).collect();
        assert_eq!(stats, ["a_stat", "b_stat"]);
    }
}
