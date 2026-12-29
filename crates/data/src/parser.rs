//! The pattern tables of PoB's mod parser (design note 0007 §3).
//!
//! Each table maps a Lua pattern, or for some tables a plain lookup key, to its value. PoB walks
//! every table with `pairs()`, whose order varies between processes, so the data holds the
//! entries by table, then by pattern bytes.

mod fragment;
mod names;
mod tables;

use serde::{Deserialize, Serialize};

pub use fragment::{Fragment, Misc, TagSpec};
pub use names::{FlagType, Form, NameEntry};
pub(crate) use tables::handlers_of;
pub use tables::{
    Captured, Conqueror, Entry, Enums, HandlerRef, JewelFunc, Lookup, ParserTables, PatternTable,
    Upvalue,
};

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
}
