//! The skill types, skill flags and effect list `createActiveSkill` gives an active effect and
//! its group's applied supports (design note 0013 §4).

// Behaviour reference: src/Modules/CalcActiveSkill.lua calcs.createActiveSkill (lines 144-237)
// @ 868135ae. No skill is a summoned minion's yet (M5), so every support's `addFlags` applies;
// `isSupporting` and `activeSkillLevel` are left to the skill mod list (M3-07).

use std::collections::BTreeSet;

use tc_core::model::SkillTypeId;
use tc_data::{Skill, StatSet};

use super::supports::{ATTACK, has_type, taken};

/// PoB's `SkillType.Damage` and `SkillType.Projectile`.
const DAMAGE: f64 = 7.0;
const PROJECTILE: f64 = 3.0;

/// An active skill's flags, PoB's `skillFlags`: the names it holds as true.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SkillFlags(BTreeSet<Box<str>>);

impl SkillFlags {
    /// Whether the flag `name` is set.
    #[must_use]
    pub fn contains(&self, name: &str) -> bool {
        self.0.contains(name)
    }

    /// The flags set, ascending.
    #[cfg_attr(
        not(test),
        expect(
            dead_code,
            reason = "the active skill record reads it from the next change on"
        )
    )]
    pub fn iter(&self) -> impl Iterator<Item = &str> {
        self.0.iter().map(|name| &**name)
    }

    /// Sets the flag `name`.
    pub(in crate::stages::setup) fn set(&mut self, name: &str) {
        if !self.0.contains(name) {
            self.0.insert(name.into());
        }
    }
}

/// What `createActiveSkill` gives an active effect.
#[cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "the active skills stage reads it from the next change on"
    )
)]
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::stages::setup) struct Created {
    /// The skill's types with those its supports add.
    pub(in crate::stages::setup) types: Vec<SkillTypeId>,
    /// The skill's flags.
    pub(in crate::stages::setup) flags: SkillFlags,
    /// The indices into the supports given of those the skill takes, in their order; the effect
    /// list is the active effect followed by these.
    pub(in crate::stages::setup) supports: Vec<usize>,
}

/// `createActiveSkill` for the active skill `active` with its stat set `stat_set`, if it has
/// one, and its group's applied supports `supports`. The flags start from the stat set's base
/// flags; `hit` is set for an attack, damage or projectile skill and `attack` for an attack that
/// is not a `nonWeaponAttack`, by the skill's own types; each support the skill takes sets its
/// `addFlags`.
#[cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "the active skills stage calls it from the next change on"
    )
)]
pub(in crate::stages::setup) fn create(
    active: &Skill,
    stat_set: Option<&StatSet>,
    supports: &[&Skill],
) -> Created {
    let mut flags = SkillFlags::default();
    for name in stat_set.iter().flat_map(|set| set.base_flags.iter()) {
        flags.set(name);
    }
    let own = &active.skill_types;
    if [ATTACK, DAMAGE, PROJECTILE]
        .iter()
        .any(|&t| has_type(own, t))
    {
        flags.set("hit");
    }
    if !flags.contains("nonWeaponAttack") && has_type(own, ATTACK) {
        flags.set("attack");
    }
    let taken = taken(active, supports);
    let chosen: Vec<usize> = (0..supports.len())
        .filter(|&at| taken.takes.get(at).copied().unwrap_or(false))
        .collect();
    for support in chosen.iter().filter_map(|&at| supports.get(at)) {
        for name in &support.add_flags {
            flags.set(name);
        }
    }
    Created {
        types: taken.types,
        flags,
        supports: chosen,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_data::DATA;

    fn skill(id: &str) -> Skill {
        DATA.skill(id).unwrap().unwrap()
    }

    fn flags(created: &Created) -> Vec<&str> {
        created.flags.iter().collect()
    }

    #[test]
    fn create_spell_takes_its_base_flags_and_hit_from_its_types() {
        let fireball = skill("FireballPlayer");
        let set = fireball.stat_sets.first();
        let base: Vec<&str> = set.unwrap().base_flags.iter().map(|f| &**f).collect();
        let created = create(&fireball, set, &[]);
        let mut want = base.clone();
        want.push("hit");
        want.sort_unstable();
        assert!(!base.contains(&"hit"), "{base:?}");
        assert_eq!(flags(&created), want);
        assert_eq!(created.types, fireball.skill_types.to_vec());
        assert!(created.supports.is_empty());
    }

    #[test]
    fn create_attack_without_base_flags_gets_attack_and_hit_from_its_types() {
        let mut boneshatter = skill("BoneshatterPlayer");
        boneshatter.stat_sets = Box::default();
        let created = create(&boneshatter, None, &[]);
        assert_eq!(flags(&created), ["attack", "hit"]);
    }

    #[test]
    fn create_non_weapon_attack_and_non_hit_skill_get_neither_flag() {
        let mut attack = skill("BoneshatterPlayer");
        let mut set = attack.stat_sets[0].clone();
        set.base_flags = Box::new(["nonWeaponAttack".into()]);
        attack.stat_sets = Box::new([set]);
        let created = create(&attack, attack.stat_sets.first(), &[]);
        assert_eq!(flags(&created), ["hit", "nonWeaponAttack"]);
        let mut plain = skill("FireballPlayer");
        plain.skill_types = Box::default();
        let created = create(&plain, None, &[]);
        assert!(flags(&created).is_empty(), "{:?}", flags(&created));
    }

    #[test]
    fn create_takes_supports_in_order_with_their_added_flags_and_types() {
        let fireball = skill("FireballPlayer");
        let mut flare = skill("SupportManaFlarePlayer");
        flare.add_flags = Box::new(["mine".into()]);
        let mut rejected = skill("SupportManaFlarePlayer");
        rejected.exclude_skill_types = fireball.skill_types[..1].into();
        rejected.add_flags = Box::new(["trap".into()]);
        let added = flare.add_skill_types.first().copied();
        let created = create(&fireball, None, &[&rejected, &flare, &flare]);
        assert_eq!(created.supports, [1, 2]);
        assert!(created.flags.contains("mine") && !created.flags.contains("trap"));
        if let Some(added) = added {
            assert!(created.types.contains(&added));
        }
    }
}
