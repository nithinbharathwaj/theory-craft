//! Skill data: skills, gems, the skill stat map, and the functions the data embeds.
//!
//! Like the item data, each type holds the identity of its record, read straight from the
//! record's JSON with the rest skipped unparsed.

use serde::Deserialize;

/// A skill, PoB's granted effect, from `data.skills`.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[non_exhaustive]
pub struct Skill {
    /// PoB's key, such as `ArcPlayer`.
    pub id: Box<str>,
    /// The skill's name.
    pub name: Box<str>,
}

/// A gem, from PoB's `data.gems`.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[non_exhaustive]
pub struct Gem {
    /// PoB's key, such as `Metadata/Items/Gems/SkillGemArc`.
    pub id: Box<str>,
    /// The gem's name.
    pub name: Box<str>,
    /// The id of the [`Skill`] the gem grants first, PoB's `grantedEffectId`.
    #[serde(rename = "grantedEffectId")]
    pub granted_effect: Box<str>,
}

/// The mods a skill stat maps to, from PoB's `data.skillStatMap`.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[non_exhaustive]
pub struct StatMapEntry {
    /// The stat, such as `base_skill_effect_duration`.
    pub stat: Box<str>,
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skill_data_reads_its_identity_only() {
        let skill: Skill = serde_json::from_str(
            r#"{"castTime":1.1,"id":"ArcPlayer","name":"Arc","statSets":[{"label":"Arc"}]}"#,
        )
        .unwrap();
        assert_eq!((&*skill.id, &*skill.name), ("ArcPlayer", "Arc"));
        let gem: Gem = serde_json::from_str(
            r#"{"grantedEffectId":"ArcPlayer","grantedEffectIds":["ArcPlayer"],"id":"Metadata/Arc","name":"Arc"}"#,
        )
        .unwrap();
        assert_eq!(
            (&*gem.id, &*gem.name, &*gem.granted_effect),
            ("Metadata/Arc", "Arc", "ArcPlayer")
        );
        let entry: StatMapEntry =
            serde_json::from_str(r#"{"map":{"div":1000},"stat":"base_duration"}"#).unwrap();
        assert_eq!(&*entry.stat, "base_duration");
        let function: EmbeddedFunction = serde_json::from_str(
            r#"{"key":"skill:A/preDamageFunc","site":"Data/Skills/act_int.lua:7"}"#,
        )
        .unwrap();
        assert_eq!(&*function.site, "Data/Skills/act_int.lua:7");
        assert!(serde_json::from_str::<Gem>(r#"{"id":"Metadata/Arc","name":"Arc"}"#).is_err());
    }
}
