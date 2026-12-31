//! PoB's weapon types, the weapon a class holds when it has none and the default attacks of
//! each pair of weapon classes.

// Behaviour reference: src/Modules/Data.lua data.weaponTypeInfo and data.unarmedWeaponData
// (lines 616-650), data.characterMeleeSkills (lines 1025, 1130-1140) @ 868135ae.
// Behaviour reference: src/Modules/Data.lua data.weaponTypeInfo (lines 635-636),
// src/Modules/CalcSetup.lua (line 2307) @ 60e8e7c4: quarterstaves are `Quarterstaff`, not
// `Staff`.
// Behaviour reference: src/Modules/Data.lua data.characterSkillDisplayMods (lines 1147-1171)
// @ 60e8e7c4.

use tc_core::canon::CanonKey;

use crate::error::RecordProblem;
use crate::read::{At, Problem};

/// A weapon type, PoB's `data.weaponTypeInfo[name]`.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct WeaponType {
    /// The type's name, such as `One Hand Mace`, which items and skills name it by.
    pub name: Box<str>,
    /// Whether the weapon is held in one hand, PoB's `oneHand`.
    pub one_hand: bool,
    /// Whether the weapon is a melee weapon.
    pub melee: bool,
    /// The name of the `ModFlag` the type sets, such as `Mace`.
    pub flag: Box<str>,
    /// The name PoB shows for the type, when it is not `name`.
    pub label: Option<Box<str>>,
}

/// The weapon a class holds in its main hand when it has none, PoB's
/// `data.unarmedWeaponData[classId]`.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct UnarmedWeapon {
    /// The class's `integerId`.
    pub class: u32,
    /// The name of the weapon type, `None` at the pin.
    pub weapon_type: Box<str>,
    /// Attacks per second, PoB's `AttackRate`.
    pub attack_rate: f64,
    /// The base critical hit chance, in percent, PoB's `CritChance`.
    pub crit_chance: f64,
    /// The minimum physical damage, PoB's `PhysicalMin`.
    pub physical_min: f64,
    /// The maximum physical damage, PoB's `PhysicalMax`.
    pub physical_max: f64,
}

/// The default attacks a main-hand weapon class grants with an off-hand class, PoB's
/// `data.characterMeleeSkills[main_hand][off_hand]`.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct DefaultAttacks {
    /// The main-hand class, such as `One Hand Mace`, `Unarmed` or `Any`.
    pub main_hand: Box<str>,
    /// The off-hand class, such as `One Hand Mace`, `Buckler`, `Unarmed` or `Any`.
    pub off_hand: Box<str>,
    /// The id of each default attack's gem, in PoB's order; `None` where the data has no gem.
    pub gems: Box<[Option<Box<str>>]>,
}

impl DefaultAttacks {
    /// Reads `data.characterMeleeSkills` from the constants record, ascending by main-hand,
    /// then off-hand class.
    pub(crate) fn read_all(constants: &At<'_>) -> Result<Box<[Self]>, Problem> {
        let mut all = Vec::new();
        for (main_hand, at) in constants.field("characterMeleeSkills")?.entries()? {
            let CanonKey::Str(main_hand) = main_hand else {
                return at.fail(RecordProblem::WrongType);
            };
            for (off_hand, at) in at.entries()? {
                let CanonKey::Str(off_hand) = off_hand else {
                    return at.fail(RecordProblem::WrongType);
                };
                let gems = at.list(|gem| match gem.bool() {
                    Ok(false) => Ok(None),
                    Ok(true) => gem.fail(RecordProblem::WrongType),
                    Err(_) => gem.text().map(Some),
                })?;
                all.push(Self {
                    main_hand: main_hand.as_str().into(),
                    off_hand: off_hand.as_str().into(),
                    gems,
                });
            }
        }
        all.sort_by(|a, b| (&a.main_hand, &a.off_hand).cmp(&(&b.main_hand, &b.off_hand)));
        Ok(all.into_boxed_slice())
    }
}

/// A skill an item's implicit line shows, PoB's
/// `data.characterSkillDisplayMods[item_type][line]`.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct SkillDisplay {
    /// The item type, such as `Buckler`.
    pub item_type: Box<str>,
    /// The implicit line, lower case, such as `grants skill: parry`.
    pub line: Box<str>,
    /// The id of the skill's gem; `None` where the data has no gem.
    pub gem: Option<Box<str>>,
    /// Whether only an off-hand item grants the skill, PoB's `offHandOnly`.
    pub off_hand_only: bool,
    /// Whether a weapon pair of `data.characterMeleeSkills` grants the gem, PoB's
    /// `fromWeaponPair`.
    pub from_weapon_pair: bool,
}

impl SkillDisplay {
    /// The display of `all`, as [`SkillDisplay::read_all`] orders them, for `line`, lower case,
    /// on an item of type `item_type`.
    #[must_use]
    pub fn find<'a>(all: &'a [Self], item_type: &str, line: &str) -> Option<&'a Self> {
        let index = all
            .binary_search_by(|d| (&*d.item_type, &*d.line).cmp(&(item_type, line)))
            .ok()?;
        all.get(index)
    }

    /// Reads `data.characterSkillDisplayMods` from the constants record, ascending by item type,
    /// then line; none when the record has no such table.
    pub(crate) fn read_all(constants: &At<'_>) -> Result<Box<[Self]>, Problem> {
        let mut all = Vec::new();
        let Some(types) = constants.opt_field("characterSkillDisplayMods")? else {
            return Ok(all.into_boxed_slice());
        };
        for (item_type, at) in types.entries()? {
            let CanonKey::Str(item_type) = item_type else {
                return at.fail(RecordProblem::WrongType);
            };
            for (line, at) in at.entries()? {
                let CanonKey::Str(line) = line else {
                    return at.fail(RecordProblem::WrongType);
                };
                at.only_fields(&[&["gem", "offHandOnly", "fromWeaponPair"]])?;
                let gem = at.field("gem")?;
                all.push(Self {
                    item_type: item_type.as_str().into(),
                    line: line.as_str().into(),
                    gem: match gem.bool() {
                        Ok(false) => None,
                        Ok(true) => return gem.fail(RecordProblem::WrongType),
                        Err(_) => Some(gem.text()?),
                    },
                    off_hand_only: at.field("offHandOnly")?.bool()?,
                    from_weapon_pair: at.field("fromWeaponPair")?.bool()?,
                });
            }
        }
        all.sort_by(|a, b| (&a.item_type, &a.line).cmp(&(&b.item_type, &b.line)));
        Ok(all.into_boxed_slice())
    }
}

/// The name PoB shows for quarterstaves.
const QUARTERSTAFF: &str = "Quarterstaff";

impl WeaponType {
    /// The name of the type of `types` that quarterstaves have: the one PoB shows as
    /// `Quarterstaff`, else `Quarterstaff`.
    pub(crate) fn quarterstaff(types: &[Self]) -> &str {
        types
            .iter()
            .find(|t| t.label.as_deref().unwrap_or(&t.name) == QUARTERSTAFF)
            .map_or(QUARTERSTAFF, |t| &t.name)
    }

    /// Reads `data.weaponTypeInfo` from the constants record, ascending by name.
    pub(crate) fn read_all(constants: &At<'_>) -> Result<Box<[Self]>, Problem> {
        constants
            .field("weaponTypeInfo")?
            .entries()?
            .into_iter()
            .map(|(key, at)| {
                let CanonKey::Str(name) = key else {
                    return at.fail(RecordProblem::WrongType);
                };
                at.only_fields(&[&["oneHand", "melee", "flag", "label"]])?;
                Ok(Self {
                    name: name.as_str().into(),
                    one_hand: at.field("oneHand")?.bool()?,
                    melee: at.field("melee")?.bool()?,
                    flag: at.field("flag")?.text()?,
                    label: at
                        .opt_field("label")?
                        .map(|label| label.text())
                        .transpose()?,
                })
            })
            .collect()
    }
}

impl UnarmedWeapon {
    /// Reads `data.unarmedWeaponData` from the constants record, ascending by class.
    pub(crate) fn read_all(constants: &At<'_>) -> Result<Box<[Self]>, Problem> {
        let mut weapons = constants
            .field("unarmedWeaponData")?
            .entries()?
            .into_iter()
            .map(|(key, at)| {
                let class = match key {
                    CanonKey::Int(index) => u32::try_from(index.get()).ok(),
                    CanonKey::Str(_) => None,
                };
                let Some(class) = class else {
                    return at.fail(RecordProblem::WrongType);
                };
                let fields = [
                    "type",
                    "AttackRate",
                    "CritChance",
                    "PhysicalMin",
                    "PhysicalMax",
                ];
                at.only_fields(&[&fields])?;
                Ok(Self {
                    class,
                    weapon_type: at.field("type")?.text()?,
                    attack_rate: at.field("AttackRate")?.f64()?,
                    crit_chance: at.field("CritChance")?.f64()?,
                    physical_min: at.field("PhysicalMin")?.f64()?,
                    physical_max: at.field("PhysicalMax")?.f64()?,
                })
            })
            .collect::<Result<Vec<_>, _>>()?;
        weapons.sort_by_key(|weapon| weapon.class);
        Ok(weapons.into_boxed_slice())
    }
}

#[cfg(test)]
mod tests {
    use tc_core::canon;

    use super::*;

    fn decode(text: &str) -> tc_core::canon::CanonValue {
        canon::decode(text.as_bytes()).unwrap()
    }

    #[test]
    fn weapon_types_read_by_name_with_their_optional_label() {
        let constants = decode(
            r#"{"weaponTypeInfo":{"Bow":{"flag":"Bow","melee":false,"oneHand":false},"Staff":{"flag":"Staff","label":"Quarterstaff","melee":true,"oneHand":false}}}"#,
        );
        let types = WeaponType::read_all(&At::root(&constants)).unwrap();
        let bow = WeaponType {
            name: "Bow".into(),
            one_hand: false,
            melee: false,
            flag: "Bow".into(),
            label: None,
        };
        let staff = WeaponType {
            name: "Staff".into(),
            one_hand: false,
            melee: true,
            flag: "Staff".into(),
            label: Some("Quarterstaff".into()),
        };
        assert_eq!(&*types, [bow, staff]);
    }

    #[test]
    fn quarterstaff_is_the_type_shown_as_quarterstaff_by_label_or_name() {
        let read = |text: &str| {
            let constants = decode(&format!(r#"{{"weaponTypeInfo":{{{text}}}}}"#));
            WeaponType::read_all(&At::root(&constants)).unwrap()
        };
        let old = read(
            r#""Staff":{"flag":"Staff","label":"Quarterstaff","melee":true,"oneHand":false},"Warstaff":{"flag":"Warstaff","melee":true,"oneHand":false}"#,
        );
        let new = read(
            r#""Quarterstaff":{"flag":"Quarterstaff","melee":true,"oneHand":false},"Staff":{"flag":"Staff","melee":false,"oneHand":false}"#,
        );
        let none = read(r#""Bow":{"flag":"Bow","melee":false,"oneHand":false}"#);
        let got = [&old, &new, &none].map(|types| WeaponType::quarterstaff(types));
        assert_eq!(got, ["Staff", "Quarterstaff", "Quarterstaff"]);
    }

    #[test]
    fn weapon_type_with_an_unknown_field_or_without_a_flag_is_an_error() {
        let read = |text: &str| {
            let constants = decode(&format!(r#"{{"weaponTypeInfo":{{"Bow":{text}}}}}"#));
            WeaponType::read_all(&At::root(&constants))
                .unwrap_err()
                .problem
        };
        let extra = read(r#"{"flag":"Bow","melee":false,"oneHand":false,"x":1}"#);
        assert!(matches!(extra, RecordProblem::UnexpectedField), "{extra:?}");
        let missing = read(r#"{"melee":false,"oneHand":false}"#);
        assert!(
            matches!(missing, RecordProblem::MissingField),
            "{missing:?}"
        );
    }

    #[test]
    fn unarmed_weapons_read_by_class_id_ascending() {
        let weapon = |max| {
            format!(
                r#"{{"AttackRate":1.65,"CritChance":5,"PhysicalMax":{max},"PhysicalMin":2,"type":"None"}}"#
            )
        };
        let constants = decode(&format!(
            r##"{{"unarmedWeaponData":{{"#0":{},"#11":{},"#6":{}}}}}"##,
            weapon(6),
            weapon(5),
            weapon(8)
        ));
        let weapons = UnarmedWeapon::read_all(&At::root(&constants)).unwrap();
        let got: Vec<_> = weapons.iter().map(|w| (w.class, w.physical_max)).collect();
        assert_eq!(got, [(0, 6.0), (6, 8.0), (11, 5.0)]);
        let warrior = &weapons[1];
        assert_eq!(
            (
                &*warrior.weapon_type,
                warrior.attack_rate,
                warrior.crit_chance,
                warrior.physical_min
            ),
            ("None", 1.65, 5.0, 2.0)
        );
    }
}
