//! An active skill's weapon flags, mod flags and keyword flags (design note 0013 §1).

// Behaviour reference: src/Modules/CalcActiveSkill.lua checkAsThoughWeaponTypes and
// getWeaponFlags (lines 307-357), calcs.buildActiveSkillModList (lines 592-668) @ 868135ae;
// calcs.buildActiveSkillModList (lines 704-707) @ 60e8e7c4, for the trap keyword of trap skills.
// `KeywordFlag.Brand` has no bit in the engine's flags, and no skill at the pin sets `brand`.

use tc_core::model::{KeywordFlags, ModFlags, SkillTypeId};
use tc_data::WeaponType;

use super::supports::{ATTACK, has_type};
use crate::SkillFlags;

/// The one-handed weapon types `countsAsAll1H` stands for.
const ONE_HANDED: [&str; 6] = [
    "Claw",
    "Dagger",
    "One Hand Axe",
    "One Hand Mace",
    "One Hand Sword",
    "Spear",
];

/// A hand's weapon as `getWeaponFlags` reads PoB's `weaponData`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(in crate::stages::setup) struct Weapon<'d> {
    /// `weaponTypeInfo[type]`; none for an empty hand's `{}`.
    pub(in crate::stages::setup) info: Option<(&'d str, &'d WeaponType)>,
    /// The types `asThoughUsing` holds true.
    pub(in crate::stages::setup) as_though: Vec<Box<str>>,
    /// `countsAsAll1H`.
    pub(in crate::stages::setup) counts_as_all_1h: bool,
}

/// What `getWeaponFlags` gives a hand.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::stages::setup) enum Hand<'d> {
    /// The hand's weapon has no type info.
    Empty,
    /// The skill cannot use the hand's weapon.
    Unusable(&'d WeaponType),
    /// The skill uses the weapon with these mod flags.
    Usable(ModFlags, &'d WeaponType),
}

/// `getWeaponFlags` for `weapon` and the weapon type lists `lists` of the skill and its
/// supports. Fails with the flag name when PoB's `ModFlag` has no bit for the type's flag.
pub(in crate::stages::setup) fn weapon_flags<'d>(
    weapon: &Weapon<'d>,
    lists: &[&[Box<str>]],
) -> Result<Hand<'d>, &'d str> {
    let Some((name, info)) = weapon.info else {
        return Ok(Hand::Empty);
    };
    let as_though = lists
        .iter()
        .any(|types| (weapon.as_though.iter()).any(|using| types.iter().any(|t| **t == **using)));
    let fits = |types: &[Box<str>]| {
        let listed = |name: &str| types.iter().any(|t| &**t == name);
        listed(name)
            || (weapon.counts_as_all_1h && ONE_HANDED.iter().any(|t| listed(t)))
            || as_though
    };
    if !lists.iter().all(|types| fits(types)) {
        return Ok(Hand::Unusable(info));
    }
    let mut flags = if weapon.counts_as_all_1h {
        ModFlags::AXE
            | ModFlags::CLAW
            | ModFlags::DAGGER
            | ModFlags::MACE
            | ModFlags::SWORD
            | ModFlags::SPEAR
    } else {
        ModFlags::from_name(&info.flag.to_ascii_uppercase()).ok_or(&*info.flag)?
    };
    if name != "None" {
        flags |= ModFlags::WEAPON;
        flags |= if info.one_hand {
            ModFlags::WEAPON_1H
        } else {
            ModFlags::WEAPON_2H
        };
        flags |= if info.melee {
            ModFlags::WEAPON_MELEE
        } else {
            ModFlags::WEAPON_RANGED
        };
    }
    Ok(Hand::Usable(flags, info))
}

/// PoB's skill type numbers the keyword flags read.
const KEYWORD_TYPES: [(f64, KeywordFlags); 10] = [
    (39.0, KeywordFlags::AURA),
    (69.0, KeywordFlags::CURSE),
    (63.0, KeywordFlags::WARCRY),
    (34.0, KeywordFlags::MOVEMENT),
    (38.0, KeywordFlags::VAAL),
    (30.0, KeywordFlags::LIGHTNING),
    (29.0, KeywordFlags::COLD),
    (28.0, KeywordFlags::FIRE),
    (42.0, KeywordFlags::CHAOS),
    (27.0, KeywordFlags::PHYSICAL),
];
/// PoB's `SkillType.Spell` and `SkillType.Triggered`.
const SPELL: f64 = 2.0;
const TRIGGERED: f64 = 37.0;
/// PoB's `SkillType.ThrowsTrap` and `SkillType.TriggeredByTrap`.
const TRAP_TYPES: [f64; 2] = [291.0, 33.0];

/// The skill mod flags and keyword flags of a skill with the flags `flags` and the types
/// `types`, whose main hand attacks with `weapon1` when it does. Sets `chaining` for a
/// projectile skill that is not melee, and `selfCast` for one that is no totem, trap or mine
/// and not triggered.
pub(in crate::stages::setup) fn mod_flags(
    flags: &mut SkillFlags,
    types: &[SkillTypeId],
    weapon1: Option<ModFlags>,
) -> (ModFlags, KeywordFlags) {
    let mut mods = ModFlags::empty();
    let mut keywords = KeywordFlags::empty();
    if flags.contains("hit") {
        mods |= ModFlags::HIT;
        keywords |= KeywordFlags::HIT;
    }
    if flags.contains("attack") || flags.contains("nonWeaponAttack") {
        mods |= ModFlags::ATTACK;
    } else if flags.contains("thorns") {
        mods |= ModFlags::THORNS;
    } else {
        mods |= ModFlags::CAST;
        if flags.contains("spell") {
            mods |= ModFlags::SPELL;
        }
    }
    if flags.contains("melee") {
        mods |= ModFlags::MELEE;
    } else if flags.contains("projectile") {
        mods |= ModFlags::PROJECTILE;
        flags.set("chaining");
    }
    if flags.contains("area") {
        mods |= ModFlags::AREA;
    }
    for (value, flag) in KEYWORD_TYPES {
        if has_type(types, value) {
            keywords |= flag;
        }
    }
    if weapon1.is_some_and(|weapon| weapon.contains(ModFlags::BOW)) {
        keywords |= KeywordFlags::BOW;
    }
    if flags.contains("arrow") {
        keywords |= KeywordFlags::ARROW;
    }
    if flags.contains("totem") {
        keywords |= KeywordFlags::TOTEM;
    } else if flags.contains("trap") {
        keywords |= KeywordFlags::TRAP;
    } else if flags.contains("mine") {
        keywords |= KeywordFlags::MINE;
    } else if !has_type(types, TRIGGERED) {
        flags.set("selfCast");
    }
    if TRAP_TYPES.iter().any(|&value| has_type(types, value)) {
        keywords |= KeywordFlags::TRAP;
    }
    if has_type(types, ATTACK) {
        keywords |= KeywordFlags::ATTACK;
    }
    if has_type(types, SPELL) && !flags.contains("cast") {
        keywords |= KeywordFlags::SPELL;
    }
    (mods, keywords)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_data::DATA;

    fn weapon(name: &'static str) -> Weapon<'static> {
        Weapon {
            info: Some((name, DATA.weapon_type(name).unwrap())),
            ..Weapon::default()
        }
    }

    fn list(names: &[&str]) -> Box<[Box<str>]> {
        names.iter().map(|&name| name.into()).collect()
    }

    fn flags_of(hand: Hand<'_>) -> Option<ModFlags> {
        match hand {
            Hand::Usable(flags, _) => Some(flags),
            Hand::Empty | Hand::Unusable(_) => None,
        }
    }

    #[test]
    fn weapon_flags_of_a_weapon_add_its_hand_and_range_and_unarmed_adds_neither() {
        let mace = flags_of(weapon_flags(&weapon("One Hand Mace"), &[]).unwrap());
        let one_hand = ModFlags::WEAPON | ModFlags::WEAPON_1H | ModFlags::WEAPON_MELEE;
        assert_eq!(mace, Some(ModFlags::MACE | one_hand));
        let bow = flags_of(weapon_flags(&weapon("Bow"), &[&list(&["Bow"])]).unwrap());
        let ranged = ModFlags::WEAPON | ModFlags::WEAPON_2H | ModFlags::WEAPON_RANGED;
        assert_eq!(bow, Some(ModFlags::BOW | ranged));
        let unarmed = flags_of(weapon_flags(&weapon("None"), &[]).unwrap());
        assert_eq!(unarmed, Some(ModFlags::UNARMED));
        let empty = weapon_flags(&Weapon::default(), &[]).unwrap();
        assert_eq!(empty, Hand::Empty);
    }

    #[test]
    fn weapon_flags_need_every_list_to_hold_the_type_or_an_exception() {
        let (bows, staves) = (list(&["Bow"]), list(&["Staff", "None"]));
        let unarmed = weapon("None");
        let info = unarmed.info.unwrap().1;
        assert_eq!(
            weapon_flags(&unarmed, &[&bows]).unwrap(),
            Hand::Unusable(info)
        );
        assert_eq!(
            weapon_flags(&unarmed, &[&staves, &bows]).unwrap(),
            Hand::Unusable(info)
        );
        let palm = Weapon {
            as_though: vec!["Staff".into()],
            ..weapon("None")
        };
        let both = flags_of(weapon_flags(&palm, &[&staves, &bows]).unwrap());
        assert_eq!(both, Some(ModFlags::UNARMED));
        let all = Weapon {
            counts_as_all_1h: true,
            ..weapon("Claw")
        };
        let daggers = list(&["Dagger"]);
        let one_handed = ModFlags::AXE
            | ModFlags::CLAW
            | ModFlags::DAGGER
            | ModFlags::MACE
            | ModFlags::SWORD
            | ModFlags::SPEAR;
        let weapon_bits = ModFlags::WEAPON | ModFlags::WEAPON_1H | ModFlags::WEAPON_MELEE;
        let got = flags_of(weapon_flags(&all, &[&daggers]).unwrap());
        assert_eq!(got, Some(one_handed | weapon_bits));
        assert!(flags_of(weapon_flags(&all, &[&bows]).unwrap()).is_none());
    }

    fn skill_flags(names: &[&str]) -> SkillFlags {
        let mut flags = SkillFlags::default();
        for name in names {
            flags.set(name);
        }
        flags
    }

    fn types(values: &[f64]) -> Vec<SkillTypeId> {
        values
            .iter()
            .map(|&v| SkillTypeId::from_pob(v).unwrap())
            .collect()
    }

    #[test]
    fn mod_flags_of_a_projectile_spell_chain_and_self_cast() {
        let mut flags = skill_flags(&["hit", "projectile", "spell"]);
        let got = mod_flags(&mut flags, &types(&[2.0, 28.0]), None);
        let mods = ModFlags::HIT | ModFlags::CAST | ModFlags::SPELL | ModFlags::PROJECTILE;
        let keywords = KeywordFlags::HIT | KeywordFlags::FIRE | KeywordFlags::SPELL;
        assert_eq!(got, (mods, keywords));
        assert!(flags.contains("chaining") && flags.contains("selfCast"));
        let mut cast = skill_flags(&["cast", "melee", "projectile", "spell"]);
        let got = mod_flags(&mut cast, &types(&[2.0, 37.0]), None);
        assert_eq!(got.1, KeywordFlags::empty());
        assert!(!cast.contains("chaining") && !cast.contains("selfCast"));
    }

    #[test]
    fn mod_flags_of_a_skill_that_throws_or_is_triggered_by_a_trap_add_the_trap_keyword() {
        let tables = crate::stages::setup::tables::Tables::new(&DATA);
        for name in ["ThrowsTrap", "TriggeredByTrap"] {
            let value = tables.constant("SkillType", name).unwrap();
            let mut flags = skill_flags(&[]);
            let got = mod_flags(&mut flags, &types(&[value]), None);
            assert_eq!(got.1, KeywordFlags::TRAP, "{name}");
            assert!(flags.contains("selfCast"), "{name}");
        }
    }

    #[test]
    fn mod_flags_of_attacks_thorns_and_totems() {
        let mut attack = skill_flags(&["area", "attack"]);
        let bow = Some(ModFlags::BOW | ModFlags::WEAPON);
        let got = mod_flags(&mut attack, &types(&[1.0, 39.0]), bow);
        let keywords = KeywordFlags::ATTACK | KeywordFlags::AURA | KeywordFlags::BOW;
        assert_eq!(got, (ModFlags::ATTACK | ModFlags::AREA, keywords));
        let mut thorns = skill_flags(&["thorns", "totem", "trap"]);
        assert_eq!(
            mod_flags(&mut thorns, &[], None),
            (ModFlags::THORNS, KeywordFlags::TOTEM)
        );
        let mut trap = skill_flags(&["arrow", "mine", "nonWeaponAttack", "trap"]);
        assert_eq!(
            mod_flags(&mut trap, &[], None),
            (ModFlags::ATTACK, KeywordFlags::ARROW | KeywordFlags::TRAP)
        );
        let mut mine = skill_flags(&["mine"]);
        assert_eq!(
            mod_flags(&mut mine, &[], None),
            (ModFlags::CAST, KeywordFlags::MINE)
        );
        assert!(!thorns.contains("selfCast") && !trap.contains("selfCast"));
        assert!(!mine.contains("selfCast"));
    }
}
