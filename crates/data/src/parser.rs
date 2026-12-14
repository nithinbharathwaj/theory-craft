//! The pattern tables of PoB's mod parser (design note 0007 §3).
//!
//! Each table maps a Lua pattern, or for some tables a plain lookup key, to its value. PoB walks
//! every table with `pairs()`, whose order varies between processes, so the data holds the
//! entries by table, then by pattern bytes.

mod fragment;
mod names;

use fragment::only_fields;

use serde::{Deserialize, Serialize};
use tc_core::canon::CanonValue;
use tc_core::{Error as CoreError, ModProblem};

use crate::error::{Error, RecordProblem};
use crate::game_data::{in_record, records};
use crate::manifest::{FileName, Manifest};
use crate::read::{At, Problem};

pub use fragment::{Fragment, Misc, TagSpec};
pub use names::{FlagType, Form, NameEntry};

/// A pattern table of PoB's mod parser, an upvalue of `parseMod` in `Modules/ModParser.lua`.
///
/// Declared, and so ordered, by PoB's name of the table.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[non_exhaustive]
pub enum PatternList {
    /// `baseCostTypes`: resource name to its uncapped base cost stat.
    #[serde(rename = "baseCostTypes")]
    BaseCost,
    /// `costTypes`: resource name to its cost stat.
    #[serde(rename = "costTypes")]
    Cost,
    /// `degenTypes`: resource name to its degeneration stat.
    #[serde(rename = "degenTypes")]
    Degen,
    /// `dmgTypes`: damage type word to its name.
    #[serde(rename = "dmgTypes")]
    DamageType,
    /// `flagTypes`: the flags a `FLAG` form sets.
    #[serde(rename = "flagTypes")]
    Flag,
    /// `formList`: the mod forms.
    #[serde(rename = "formList")]
    Form,
    /// `jewelFuncList`: radius jewel functions.
    #[serde(rename = "jewelFuncList")]
    JewelFunc,
    /// `modFlagList`: mod flag and keyword flag phrases.
    #[serde(rename = "modFlagList")]
    ModFlag,
    /// `modNameList`: mod name phrases.
    #[serde(rename = "modNameList")]
    ModName,
    /// `modTagList`: tag phrases such as conditions and multipliers.
    #[serde(rename = "modTagList")]
    ModTag,
    /// `penTypes`: penetration phrases.
    #[serde(rename = "penTypes")]
    Penetration,
    /// `preFlagList`: phrases at the start of a line.
    #[serde(rename = "preFlagList")]
    PreFlag,
    /// `preSkillNameList`: skill names at the start of a line.
    #[serde(rename = "preSkillNameList")]
    PreSkillName,
    /// `regenTypes`: resource name to its regeneration stat.
    #[serde(rename = "regenTypes")]
    Regen,
    /// `skillNameList`: skill names within a line.
    #[serde(rename = "skillNameList")]
    SkillName,
    /// `specialModList`: whole lines with their own mods.
    #[serde(rename = "specialModList")]
    Special,
    /// `statusToEffectMap`: status word to the effect an immunity names.
    #[serde(rename = "statusToEffectMap")]
    StatusEffect,
    /// `suffixTypes`: phrases after a mod name.
    #[serde(rename = "suffixTypes")]
    Suffix,
    /// `unsupportedModList`: lines PoB knows and leaves unparsed.
    #[serde(rename = "unsupportedModList")]
    Unsupported,
}

impl PatternList {
    /// Every table, in order.
    pub const ALL: [Self; 19] = [
        Self::BaseCost,
        Self::Cost,
        Self::Degen,
        Self::DamageType,
        Self::Flag,
        Self::Form,
        Self::JewelFunc,
        Self::ModFlag,
        Self::ModName,
        Self::ModTag,
        Self::Penetration,
        Self::PreFlag,
        Self::PreSkillName,
        Self::Regen,
        Self::SkillName,
        Self::Special,
        Self::StatusEffect,
        Self::Suffix,
        Self::Unsupported,
    ];

    /// PoB's name of the table, such as `specialModList`.
    #[must_use]
    pub fn pob_name(self) -> &'static str {
        match self {
            Self::BaseCost => "baseCostTypes",
            Self::Cost => "costTypes",
            Self::Degen => "degenTypes",
            Self::DamageType => "dmgTypes",
            Self::Flag => "flagTypes",
            Self::Form => "formList",
            Self::JewelFunc => "jewelFuncList",
            Self::ModFlag => "modFlagList",
            Self::ModName => "modNameList",
            Self::ModTag => "modTagList",
            Self::Penetration => "penTypes",
            Self::PreFlag => "preFlagList",
            Self::PreSkillName => "preSkillNameList",
            Self::Regen => "regenTypes",
            Self::SkillName => "skillNameList",
            Self::Special => "specialModList",
            Self::StatusEffect => "statusToEffectMap",
            Self::Suffix => "suffixTypes",
            Self::Unsupported => "unsupportedModList",
        }
    }
}

impl PatternList {
    /// The table of PoB's name, matched exactly; `None` for any other string.
    #[must_use]
    pub fn from_pob(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|list| list.pob_name() == name)
    }

    /// Checks that the value of an entry of this table, unless a function, decodes into the
    /// table's type. A special entry may hold a mod with gapped tags, which PoB's
    /// `mod(name, type, value, nil, tag)` builds and the model cannot hold (design note 0007
    /// §4.6: the parser answers no result for it).
    fn check_static(self, value: &At<'_>) -> Result<(), Problem> {
        if let CanonValue::Function { .. } = value.value() {
            return Ok(());
        }
        match self {
            Self::Form => Form::decode(value).map(drop),
            Self::BaseCost
            | Self::Cost
            | Self::Degen
            | Self::ModName
            | Self::Penetration
            | Self::Regen => NameEntry::decode(value).map(drop),
            Self::ModFlag | Self::ModTag | Self::PreFlag | Self::PreSkillName | Self::SkillName => {
                Fragment::decode(value).map(drop)
            }
            Self::Flag => FlagType::decode(value).map(drop),
            Self::Special => match value.list(At::modifier) {
                Err(Problem {
                    problem:
                        RecordProblem::Mod(CoreError::InvalidMod {
                            problem: ModProblem::GappedTags,
                            ..
                        }),
                    ..
                }) => Ok(()),
                result => result.map(drop),
            },
            Self::DamageType | Self::StatusEffect | Self::Suffix => value.str().map(drop),
            Self::Unsupported => value.bool().map(drop),
            Self::JewelFunc => {
                only_fields(value, &["func", "type"])?;
                value.field("type")?.str()?;
                let func = value.field("func")?;
                match func.value() {
                    CanonValue::Function { .. } => Ok(()),
                    _ => func.fail(RecordProblem::WrongType),
                }
            }
        }
    }
}

/// Checks that the static value of every entry of the parser patterns file listed in
/// `manifest` decodes into its table's type (design note 0007 §3.2); `file` gives a file's bytes
/// by its manifest path.
///
/// # Errors
///
/// [`Error::MissingFile`], [`Error::Digest`] or [`Error::Records`] when the patterns file is
/// missing or is not the one the manifest lists, and [`Error::Record`] at the first entry whose
/// table is unknown or whose value does not decode, such as a fragment with a key `parseMod`
/// does not read.
pub fn check_parser_patterns<'a>(
    manifest: &Manifest,
    file: impl Fn(&str) -> Option<&'a [u8]>,
) -> Result<(), Error> {
    let name = FileName::ParserPatterns;
    for (record, value) in (1..).zip(records(manifest, name, &file)?) {
        let at = At::root(&value);
        let check = || {
            let list = at.field("list")?;
            let list = PatternList::from_pob(list.str()?)
                .map_or_else(|| list.fail(RecordProblem::WrongType), Ok)?;
            list.check_static(&at.field("value")?)
        };
        check().map_err(in_record(name, record))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pattern_list_all_ascends_by_pob_name_and_round_trips_through_serde() {
        let names = PatternList::ALL.map(PatternList::pob_name);
        assert!(names.is_sorted(), "{names:?}");
        assert!(PatternList::ALL.is_sorted());
        for list in PatternList::ALL {
            let json = serde_json::to_string(&list).unwrap();
            assert_eq!(json, format!("\"{}\"", list.pob_name()));
            assert_eq!(serde_json::from_str::<PatternList>(&json).unwrap(), list);
            assert_eq!(PatternList::from_pob(list.pob_name()), Some(list));
        }
        assert_eq!(PatternList::from_pob("formlist"), None);
    }

    #[test]
    fn check_static_decodes_each_table_into_its_type_and_skips_functions() {
        use PatternList::{
            DamageType, Flag, Form, JewelFunc, ModFlag, ModName, Special, Unsupported,
        };
        let check = |list: PatternList, text: &str| {
            let value = tc_core::canon::decode(text.as_bytes()).unwrap();
            list.check_static(&At::root(&value))
                .map_err(|Problem { path, problem }| format!("{path} {problem}"))
        };
        const FUNC: &str = r#"{"$fn":"Modules/ModParser.lua:1","key":"parser:x"}"#;
        let good = [
            (Form, r#""INC""#.to_owned()),
            (ModName, r#"["Life","Mana"]"#.to_owned()),
            (ModFlag, r#"{"flags":8}"#.to_owned()),
            (Flag, r#""Condition:Onslaught""#.to_owned()),
            (Special, r#"{"$t":"empty"}"#.to_owned()),
            (Special, FUNC.to_owned()),
            (
                Special,
                r##"[{"#2":{"type":"Condition","var":"X"},"flags":0,"keywordFlags":0,"name":"A","type":"BASE","value":1}]"##.to_owned(),
            ),
            (DamageType, r#""Chaos""#.to_owned()),
            (Unsupported, "true".to_owned()),
            (JewelFunc, format!(r#"{{"func":{FUNC},"type":"Other"}}"#)),
        ];
        for (list, text) in good {
            assert_eq!(check(list, &text), Ok(()), "{list:?} {text}");
        }
        let bad = [
            (Form, r#""Inc""#.to_owned(), " unknown form"),
            (
                ModFlag,
                r#"{"flag":8}"#.to_owned(),
                "/flag unexpected field",
            ),
            (
                Special,
                r#"[{"name":"Life"}]"#.to_owned(),
                "/#1 invalid mod",
            ),
            (DamageType, "1".to_owned(), " wrong value type"),
            (Unsupported, r#""yes""#.to_owned(), " wrong value type"),
            (
                JewelFunc,
                r#"{"func":1,"type":"Other"}"#.to_owned(),
                "/func wrong value type",
            ),
            (
                JewelFunc,
                format!(r#"{{"func":{FUNC},"radius":"Large","type":"Other"}}"#),
                "/radius unexpected field",
            ),
        ];
        for (list, text, want) in bad {
            assert_eq!(check(list, &text).unwrap_err(), want, "{list:?} {text}");
        }
    }
}
