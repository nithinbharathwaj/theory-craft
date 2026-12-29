//! An active skill's `skillData`: what its supports' and its own granted effect levels give,
//! then the `SkillData` mods that apply to it.

// Behaviour reference: src/Modules/CalcActiveSkill.lua calcs.buildActiveSkillModList support
// storedUses (lines 797-799), granted effect level (lines 833-869), skill data mods (lines
// 933-938) @ 868135ae

use tc_core::model::{ModValue, TableKey};
use tc_data::{SkillLevel, StatSetLevel};

use super::Unsupported;
use crate::SkillData;

/// The data a skill starts with: `inheritsGemLevel` when it inherits its level from the skill
/// its support gem supports, and a totem skill's `totemLevel`.
pub(super) fn start(inherited: bool, totem_level: Option<f64>) -> SkillData {
    let mut data = SkillData::default();
    if inherited {
        let set = data.set("inheritsGemLevel", ModValue::Bool(true));
        debug_assert!(set.is_ok(), "a boolean is skill data");
    }
    if let Some(level) = totem_level {
        set_number(&mut data, "totemLevel", level);
    }
    data
}

/// Sets what a taken support's level gives the skill: its `storedUses`.
pub(super) fn set_support_level(data: &mut SkillData, level: &SkillLevel) {
    if let Some(uses) = level.stored_uses {
        set_number(data, "storedUses", uses);
    }
}

/// Sets what the skill's own level gives, with the fields of its stat set's level in place of
/// the skill level's: `CritChance`, cleared without one, then `attackTime`,
/// `attackSpeedMultiplier`, `cooldown` and `storedUses` where the level has them.
pub(super) fn set_level(data: &mut SkillData, level: &SkillLevel, stat_set: Option<&StatSetLevel>) {
    match stat_set.and_then(|s| s.crit_chance).or(level.crit_chance) {
        Some(chance) => set_number(data, "CritChance", chance),
        None => data.remove("CritChance"),
    }
    for (key, value) in [
        ("attackTime", level.attack_time),
        ("attackSpeedMultiplier", level.attack_speed_multiplier),
        ("cooldown", level.cooldown),
        ("storedUses", level.stored_uses),
    ] {
        if let Some(value) = value {
            set_number(data, key, value);
        }
    }
}

/// Sets each `{ key, value }` of `values`, the `SkillData` mods in list order, clearing a key
/// without a value; one whose key is not a string or whose value is not a number, boolean or
/// string is reported.
pub(super) fn set_listed(
    data: &mut SkillData,
    values: Vec<ModValue>,
    unsupported: &mut Unsupported,
) {
    let key = TableKey::Str("key".into());
    let value = TableKey::Str("value".into());
    for listed in values {
        let ModValue::Table(table) = listed else {
            unsupported.add("skills.skill_data");
            continue;
        };
        let Some(ModValue::Str(name)) = table.get(&key) else {
            unsupported.add("skills.skill_data");
            continue;
        };
        match table.get(&value) {
            Some(set) => {
                if data.set(name, set.clone()).is_err() {
                    unsupported.add("skills.skill_data");
                }
            }
            None => data.remove(name),
        }
    }
}

fn set_number(data: &mut SkillData, key: &str, value: f64) {
    let set = data.set(key, ModValue::Number(value));
    debug_assert!(set.is_ok(), "a number is skill data");
}

#[cfg(test)]
mod tests {
    use tc_core::model::LuaTable;

    use super::*;

    fn level(crit: Option<f64>, uses: Option<f64>) -> SkillLevel {
        let mut level = SkillLevel::default();
        (level.crit_chance, level.stored_uses) = (crit, uses);
        level
    }

    fn listed(entries: &[(&str, ModValue)]) -> ModValue {
        let mut table = LuaTable::new();
        for (key, value) in entries {
            table
                .insert(TableKey::Str((*key).into()), value.clone())
                .unwrap();
        }
        ModValue::Table(table)
    }

    fn text(value: &str) -> ModValue {
        ModValue::Str(value.into())
    }

    fn entries(data: &SkillData) -> Vec<(&str, &ModValue)> {
        data.iter().collect()
    }

    #[test]
    fn set_level_takes_the_stat_set_levels_crit_chance_over_the_skill_levels() {
        let mut data = SkillData::default();
        let mut stat_set = StatSetLevel::default();
        stat_set.crit_chance = Some(12.0);
        set_level(&mut data, &level(Some(7.0), None), Some(&stat_set));
        assert_eq!(entries(&data), [("CritChance", &ModValue::Number(12.0))]);
        set_level(
            &mut data,
            &level(Some(7.0), None),
            Some(&StatSetLevel::default()),
        );
        assert_eq!(entries(&data), [("CritChance", &ModValue::Number(7.0))]);
    }

    #[test]
    fn set_level_clears_crit_chance_and_overrides_a_supports_stored_uses() {
        let mut data = SkillData::default();
        set_support_level(&mut data, &level(Some(5.0), Some(2.0)));
        assert_eq!(entries(&data), [("storedUses", &ModValue::Number(2.0))]);
        set_level(&mut data, &level(Some(5.0), None), None);
        let want = [
            ("CritChance", &ModValue::Number(5.0)),
            ("storedUses", &ModValue::Number(2.0)),
        ];
        assert_eq!(entries(&data), want);
        set_level(&mut data, &level(None, Some(3.0)), None);
        assert_eq!(entries(&data), [("storedUses", &ModValue::Number(3.0))]);
    }

    #[test]
    fn set_level_sets_the_attack_and_cooldown_fields_the_level_has() {
        let mut data = SkillData::default();
        let mut skill_level = level(None, None);
        skill_level.attack_time = Some(1000.0);
        skill_level.attack_speed_multiplier = Some(-20.0);
        skill_level.cooldown = Some(4.0);
        set_level(&mut data, &skill_level, None);
        let want = [
            ("attackSpeedMultiplier", &ModValue::Number(-20.0)),
            ("attackTime", &ModValue::Number(1000.0)),
            ("cooldown", &ModValue::Number(4.0)),
        ];
        assert_eq!(entries(&data), want);
    }

    #[test]
    fn set_listed_sets_in_order_and_clears_a_key_without_a_value() {
        let mut data = SkillData::default();
        let mut unsupported = Unsupported::default();
        let radius =
            |value: f64| listed(&[("key", text("radius")), ("value", ModValue::Number(value))]);
        let flag = listed(&[
            ("key", text("cannotKnockback")),
            ("value", ModValue::Bool(true)),
        ]);
        let values = vec![radius(1.0), flag, radius(2.0)];
        set_listed(&mut data, values, &mut unsupported);
        let want = [
            ("cannotKnockback", &ModValue::Bool(true)),
            ("radius", &ModValue::Number(2.0)),
        ];
        assert_eq!(entries(&data), want);
        set_listed(
            &mut data,
            vec![listed(&[("key", text("radius"))])],
            &mut unsupported,
        );
        assert_eq!(entries(&data), [("cannotKnockback", &ModValue::Bool(true))]);
        assert!(unsupported.0.is_empty());
    }

    #[test]
    fn set_listed_reports_a_value_that_is_not_skill_data() {
        let cases = [
            ModValue::Number(1.0),
            listed(&[
                ("key", ModValue::Number(1.0)),
                ("value", ModValue::Number(2.0)),
            ]),
            listed(&[("key", text("x")), ("value", listed(&[]))]),
        ];
        for value in cases {
            let (mut data, mut unsupported) = (SkillData::default(), Unsupported::default());
            set_listed(&mut data, vec![value.clone()], &mut unsupported);
            assert!(entries(&data).is_empty(), "{value:?}");
            assert_eq!(unsupported.0, ["skills.skill_data"], "{value:?}");
        }
    }
}
