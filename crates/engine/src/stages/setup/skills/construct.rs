//! The skill types, skill flags and effect list `createActiveSkill` gives an active effect and
//! its group's applied supports (design note 0013 §4).

// Behaviour reference: src/Modules/CalcActiveSkill.lua calcs.createActiveSkill (lines 154-248)
// @ 60e8e7c4. No skill is a summoned minion's yet (M5), so every support's `addFlags` applies;
// `isSupporting` and `activeSkillLevel` are left to the skill mod list (M3-07).

use tc_core::model::SkillTypeId;
use tc_data::{Skill, StatSet};

use super::supports::{ATTACK, has_type, taken};
use crate::SkillFlags;

/// PoB's `SkillType.Damage` and `SkillType.Projectile`.
const DAMAGE: f64 = 7.0;
const PROJECTILE: f64 = 3.0;

/// What `createActiveSkill` gives an active effect.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::stages::setup) struct Created {
    /// The skill's types with those its supports add.
    pub(in crate::stages::setup) types: Vec<SkillTypeId>,
    /// The skill's flags.
    pub(in crate::stages::setup) flags: SkillFlags,
    /// The indices into the supports given of those the skill takes, in their order; the effect
    /// list is the active effect followed by these.
    pub(in crate::stages::setup) supports: Vec<usize>,
    /// The ailment a `fakeHit` base flag lets the skill inflict.
    pub(in crate::stages::setup) fake_hit_ailment: Option<Box<str>>,
}

/// `createActiveSkill` for the active skill `active` with its stat set `stat_set`, if it has
/// one, and its group's applied supports `supports`. The flags start from the stat set's base
/// flags; `hit` is set for an attack, damage or projectile skill by the skill's own types unless
/// the stat set sets it false, and a `fakeHit` base flag inflicts ignite; each support the skill
/// takes sets its `addFlags`.
pub(in crate::stages::setup) fn create(
    active: &Skill,
    stat_set: Option<&StatSet>,
    supports: &[&Skill],
) -> Created {
    let mut flags = SkillFlags::default();
    for name in stat_set.iter().flat_map(|set| set.base_flags.iter()) {
        flags.set(name);
    }
    let hit_unset = stat_set.is_some_and(|set| set.false_base_flags.iter().any(|f| &**f == "hit"));
    let own = &active.skill_types;
    if !hit_unset
        && [ATTACK, DAMAGE, PROJECTILE]
            .iter()
            .any(|&t| has_type(own, t))
    {
        flags.set("hit");
    }
    let fake_hit_ailment = flags.contains("fakeHit").then(|| "Ignite".into());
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
        fake_hit_ailment,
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
    fn create_attack_without_base_flags_gets_only_hit_from_its_types() {
        let mut boneshatter = skill("BoneshatterPlayer");
        boneshatter.stat_sets = Box::default();
        let created = create(&boneshatter, None, &[]);
        assert_eq!(flags(&created), ["hit"]);
        assert_eq!(created.fake_hit_ailment, None);
    }

    #[test]
    fn create_stat_set_with_hit_false_gets_no_hit_from_its_types() {
        let mut boneshatter = skill("BoneshatterPlayer");
        let mut set = boneshatter.stat_sets[0].clone();
        set.base_flags = Box::new(["attack".into()]);
        set.false_base_flags = Box::new(["hit".into()]);
        boneshatter.stat_sets = Box::new([set]);
        let created = create(&boneshatter, boneshatter.stat_sets.first(), &[]);
        assert_eq!(flags(&created), ["attack"]);
    }

    #[test]
    fn create_fake_hit_base_flag_inflicts_ignite() {
        let incinerate = skill("IncineratePlayer");
        let set = incinerate.stat_sets.first();
        assert!(set.unwrap().base_flags.iter().any(|f| &**f == "fakeHit"));
        let created = create(&incinerate, set, &[]);
        assert_eq!(created.fake_hit_ailment.as_deref(), Some("Ignite"));
        let mut flare = skill("SupportManaFlarePlayer");
        flare.add_flags = Box::new(["fakeHit".into()]);
        let fireball = skill("FireballPlayer");
        let created = create(&fireball, fireball.stat_sets.first(), &[&flare]);
        assert!(created.flags.contains("fakeHit"));
        assert_eq!(created.fake_hit_ailment, None);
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
