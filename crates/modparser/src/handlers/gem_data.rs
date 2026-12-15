//! The `data.skills` and `data.gems` records PoB's parser functions read, by id.

// Behaviour reference: Modules/Data.lua, the gem loop (lines 1029-1070) @ 868135ae

use std::collections::BTreeMap;

use tc_data::{GameData, Gem, Skill};

/// `data.skills` and `data.gems`, by id; empty where no game data is given.
#[derive(Debug, Default)]
pub(crate) struct GemData {
    skills: BTreeMap<Box<str>, Skill>,
    gems: BTreeMap<Box<str>, Gem>,
}

#[cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "RustModParser (design note 0007 §4.1) reads the loaded game data"
    )
)]
impl GemData {
    /// The skills and gems of `data`.
    pub(crate) fn new(data: &GameData) -> Self {
        Self::from_records(data.skills(), data.gems())
    }

    /// The records `skills` and `gems`, as PoB's data loading leaves them: a skill named
    /// `Command: {0} ` that a gem grants besides its first is renamed `Command`.
    pub(crate) fn from_records(skills: &[Skill], gems: &[Gem]) -> Self {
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
    pub(crate) fn skill(&self, id: &str) -> Option<&Skill> {
        self.skills.get(id)
    }

    /// `data.gems[id]`.
    pub(crate) fn gem(&self, id: &str) -> Option<&Gem> {
        self.gems.get(id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn from_records_renames_a_command_skill_a_gem_grants_besides_its_first() {
        let skill = |id: &str| {
            let skill = serde_json::json!({"id": id, "name": "Command: {0} "});
            serde_json::from_value(skill).unwrap()
        };
        let gem = serde_json::json!({
            "id": "Gems/Banner", "name": "Banner", "grantedEffectId": "Banner",
            "additionalGrantedEffectId1": "BannerCommand",
        });
        let skills = [skill("Banner"), skill("BannerCommand")];
        let data = GemData::from_records(&skills, &[serde_json::from_value(gem).unwrap()]);
        let name = |id| data.skill(id).map(|skill| &*skill.name);
        assert_eq!(name("BannerCommand"), Some("Command"));
        assert_eq!(name("Banner"), Some("Command: {0} "));
        assert_eq!(
            data.gem("Gems/Banner").map(|gem| &*gem.name),
            Some("Banner")
        );
    }
}
