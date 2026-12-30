// Behaviour reference: src/Modules/Common.lua cacheSkillUUID (lines 913-938) @ 60e8e7c4b

use std::fmt;

use tc_core::RequestBudget;
use tc_core::calc::pob_math::lua::tostring;
use tc_data::Skill;

use super::skills::{ActiveEffect, SkillSetup};
use crate::CalcError;

/// A skill's key across envs, PoB's `cacheSkillUUID`:
/// `<name>_<slot>_<slot index>_<group index>_WS<weapon set>`.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SkillUuid(Box<str>);

/// The slot of a skill without a group or a group without a slot.
const NO_SLOT: &str = "NO_SLOT";

impl SkillUuid {
    /// The key of `effect`, an active effect of `skills`.
    ///
    /// # Errors
    ///
    /// [`CalcError::BudgetExceeded`].
    pub fn of_effect(
        skills: &SkillSetup<'_>,
        effect: &ActiveEffect,
        budget: &mut RequestBudget,
    ) -> Result<Self, CalcError> {
        let Some(group) = skills.groups().get(effect.group) else {
            return Self::of_default(skills, &effect.skill, budget);
        };
        let slot_index = group
            .gems
            .get(effect.gem)
            .map_or(1, |_| effect.gem.saturating_add(1));
        let key = Key {
            name: &effect.skill.name,
            slot: group.slot.as_deref(),
            slot_index,
            group_index: effect.group.saturating_add(1),
            weapon_set: skills.group_weapon_set(group),
        };
        key.compose(budget)
    }

    /// The key of `skill` as a skill without a socket group, such as PoB's default main skill,
    /// in the env of `skills`.
    ///
    /// # Errors
    ///
    /// [`CalcError::BudgetExceeded`].
    pub fn of_default(
        skills: &SkillSetup<'_>,
        skill: &Skill,
        budget: &mut RequestBudget,
    ) -> Result<Self, CalcError> {
        let key = Key {
            name: &skill.name,
            slot: None,
            slot_index: 1,
            group_index: 1,
            weapon_set: skills.weapon_set(),
        };
        key.compose(budget)
    }

    /// The key as text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for SkillUuid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// The parts of a [`SkillUuid`].
struct Key<'a> {
    name: &'a str,
    slot: Option<&'a str>,
    slot_index: usize,
    group_index: usize,
    weapon_set: f64,
}

impl Key<'_> {
    fn compose(&self, budget: &mut RequestBudget) -> Result<SkillUuid, CalcError> {
        let slot = self.slot.unwrap_or(NO_SLOT);
        budget.reserve_bytes(
            self.name
                .len()
                .saturating_add(slot.len())
                .saturating_add(KEY_DIGITS),
        )?;
        let name = strip_spaces(self.name);
        let slot = strip_spaces(&slot.to_ascii_uppercase());
        let weapon_set = tostring(self.weapon_set);
        let (slot_index, group_index) = (self.slot_index, self.group_index);
        Ok(SkillUuid(
            format!("{name}_{slot}_{slot_index}_{group_index}_WS{weapon_set}").into(),
        ))
    }
}

/// Room for the separators and the numbers of a key.
const KEY_DIGITS: usize = 64;

/// `text` without the characters Lua's `%s` matches.
fn strip_spaces(text: &str) -> String {
    text.chars()
        .filter(|c| !matches!(c, ' ' | '\t' | '\n' | '\x0B' | '\x0C' | '\r'))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strip_spaces_removes_every_lua_space_class_character() {
        assert_eq!(strip_spaces(" a\tb\nc\x0Bd\x0Ce\rf\u{a0}"), "abcdef\u{a0}");
    }
}
