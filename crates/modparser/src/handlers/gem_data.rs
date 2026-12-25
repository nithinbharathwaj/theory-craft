//! The `data.skills` and `data.gems` records PoB's parser functions read, by id.

// Behaviour reference: Modules/Data.lua, the gem loop (lines 1029-1070) @ 868135ae

use std::collections::BTreeMap;

use tc_data::{Error, GameData, Gem, Skill};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SkillRecord {
    pub(crate) id: Box<str>,
    pub(crate) name: Box<str>,
    pub(crate) support: bool,
}

impl From<Skill> for SkillRecord {
    fn from(skill: Skill) -> Self {
        Self {
            id: skill.id,
            name: skill.name,
            support: skill.support,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct GemRecord {
    pub(crate) id: Box<str>,
    pub(crate) name: Box<str>,
    pub(crate) granted_effect: Box<str>,
    pub(crate) additional_granted_effects: Box<[Box<str>]>,
}

impl From<&Gem> for GemRecord {
    fn from(gem: &Gem) -> Self {
        Self {
            id: gem.id.clone(),
            name: gem.name.clone(),
            granted_effect: gem.granted_effect.clone(),
            additional_granted_effects: gem.additional_granted_effects.clone(),
        }
    }
}

/// `data.skills` and `data.gems`, by id; empty where no game data is given.
#[derive(Debug, Default)]
pub(crate) struct GemData {
    skills: BTreeMap<Box<str>, SkillRecord>,
    gems: BTreeMap<Box<str>, GemRecord>,
}

#[cfg_attr(
    not(any(test, feature = "fuzzing")),
    expect(
        dead_code,
        reason = "RustModParser (design note 0007 §4.1) reads the loaded game data"
    )
)]
impl GemData {
    /// The skills and gems of `data`.
    pub(crate) fn new(data: &GameData) -> Result<Self, Error> {
        let mut skills = Vec::new();
        for id in data.skill_ids() {
            skills.extend(data.skill(id)?.map(SkillRecord::from));
        }
        let gems: Vec<_> = data.gems().iter().map(GemRecord::from).collect();
        Ok(Self::from_records(&skills, &gems))
    }

    /// The records `skills` and `gems`, as PoB's data loading leaves them: a skill named
    /// `Command: {0} ` that a gem grants besides its first is renamed `Command`.
    pub(crate) fn from_records(skills: &[SkillRecord], gems: &[GemRecord]) -> Self {
        let mut skills: BTreeMap<_, _> = (skills.iter())
            .map(|skill| (skill.id.clone(), skill.clone()))
            .collect();
        let additional = gems.iter().flat_map(|gem| &gem.additional_granted_effects);
        for id in additional {
            if let Some(skill) = skills.get_mut(id)
                && &*skill.name == "Command: {0} "
            {
                skill.name = "Command".into();
            }
        }
        Self {
            skills,
            gems: (gems.iter())
                .map(|gem| (gem.id.clone(), gem.clone()))
                .collect(),
        }
    }

    /// `data.skills[id]`.
    pub(crate) fn skill(&self, id: &str) -> Option<&SkillRecord> {
        self.skills.get(id)
    }

    /// `data.gems[id]`.
    pub(crate) fn gem(&self, id: &str) -> Option<&GemRecord> {
        self.gems.get(id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn from_records_renames_a_command_skill_a_gem_grants_besides_its_first() {
        let skill = |id: &str| SkillRecord {
            id: id.into(),
            name: "Command: {0} ".into(),
            support: false,
        };
        let gem = GemRecord {
            id: "Gems/Banner".into(),
            name: "Banner".into(),
            granted_effect: "Banner".into(),
            additional_granted_effects: Box::from([Box::from("BannerCommand")]),
        };
        let skills = [skill("Banner"), skill("BannerCommand")];
        let data = GemData::from_records(&skills, &[gem]);
        let name = |id| data.skill(id).map(|skill| &*skill.name);
        assert_eq!(name("BannerCommand"), Some("Command"));
        assert_eq!(name("Banner"), Some("Command: {0} "));
        assert_eq!(
            data.gem("Gems/Banner").map(|gem| &*gem.name),
            Some("Banner")
        );
    }
}
