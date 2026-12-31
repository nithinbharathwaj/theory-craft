//! A weapon as offence reads it, and the source of one offence pass
//! (docs/design/notes/0010-offence-framework.md §7.3).

// Behaviour reference: Classes/Item.lua ItemClass:BuildModListForSlotNum § weaponData
// (lines 2671-2726); Modules/Data.lua data.unarmedWeaponData (line 638); Modules/CalcOffence.lua
// calcs.offence § configure damage passes (lines 2666-2750) @ 868135ae

use std::borrow::Cow;
use std::collections::BTreeMap;

use tc_core::calc::damage::{DamageType, DamageTypeMap};
use tc_core::model::ModValue;

use crate::skill_calc::SkillData;

/// A hit's damage range of one type: `<Type>Min` and `<Type>Max`, each unset where PoB holds
/// `nil`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct HitRange {
    /// `<Type>Min`.
    pub min: Option<f64>,
    /// `<Type>Max`.
    pub max: Option<f64>,
}

/// A weapon, PoB's `weaponData1` or `weaponData2`, or a hand pass's copy of it.
#[derive(Clone, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct WeaponSource {
    /// `type`, such as `One Hand Mace`, or `None` for the unarmed weapon.
    pub weapon_type: Option<Box<str>>,
    /// `AttackRate`.
    pub attack_rate: Option<f64>,
    /// `AttackSpeedInc`.
    pub attack_speed_inc: Option<f64>,
    /// `CritChance`, of whatever Lua type it was set with.
    pub crit_chance: Option<ModValue>,
    /// `<Type>Min` and `<Type>Max` per damage type.
    pub damage: DamageTypeMap<HitRange>,
    /// `ReloadTime`.
    pub reload_time: Option<f64>,
    /// `range`.
    pub range: Option<f64>,
    /// Every other key and its value.
    pub extra: BTreeMap<Box<str>, ModValue>,
}

const TYPE: &str = "type";
const ATTACK_RATE: &str = "AttackRate";
const ATTACK_SPEED_INC: &str = "AttackSpeedInc";
const CRIT_CHANCE: &str = "CritChance";
const RELOAD_TIME: &str = "ReloadTime";
const RANGE: &str = "range";

/// The keys of a damage type's range: `<Type>Min` and `<Type>Max`.
const fn range_keys(kind: DamageType) -> (&'static str, &'static str) {
    match kind {
        DamageType::Physical => ("PhysicalMin", "PhysicalMax"),
        DamageType::Lightning => ("LightningMin", "LightningMax"),
        DamageType::Cold => ("ColdMin", "ColdMax"),
        DamageType::Fire => ("FireMin", "FireMax"),
        DamageType::Chaos => ("ChaosMin", "ChaosMax"),
    }
}

impl WeaponSource {
    /// The weapon a class holds when it has none, `data.unarmedWeaponData[class]`.
    #[must_use]
    pub fn unarmed(weapon: &tc_data::UnarmedWeapon) -> Self {
        let mut damage = DamageTypeMap::<HitRange>::default();
        damage[DamageType::Physical] = HitRange {
            min: Some(weapon.physical_min),
            max: Some(weapon.physical_max),
        };
        Self {
            weapon_type: Some(weapon.weapon_type.clone()),
            attack_rate: Some(weapon.attack_rate),
            crit_chance: Some(ModValue::Number(weapon.crit_chance)),
            damage,
            ..Self::default()
        }
    }

    /// The value of PoB's key `key`, whether a typed field or an extra key.
    #[must_use]
    pub fn get(&self, key: &str) -> Option<Cow<'_, ModValue>> {
        let number = |value: Option<f64>| value.map(|n| Cow::Owned(ModValue::Number(n)));
        match key {
            TYPE => self
                .weapon_type
                .as_ref()
                .map(|name| Cow::Owned(ModValue::Str(name.clone()))),
            ATTACK_RATE => number(self.attack_rate),
            ATTACK_SPEED_INC => number(self.attack_speed_inc),
            CRIT_CHANCE => self.crit_chance.as_ref().map(Cow::Borrowed),
            RELOAD_TIME => number(self.reload_time),
            RANGE => number(self.range),
            _ => match DamageType::ALL
                .into_iter()
                .find_map(|kind| match range_keys(kind) {
                    (min, _) if min == key => Some(self.damage[kind].min),
                    (_, max) if max == key => Some(self.damage[kind].max),
                    _ => None,
                }) {
                Some(value) => number(value),
                None => self.extra.get(key).map(Cow::Borrowed),
            },
        }
    }

    /// The bytes the weapon holds on the heap.
    pub(crate) fn heap_bytes(&self) -> usize {
        let text = |value: &ModValue| match value {
            ModValue::Str(text) => text.len(),
            _ => 0,
        };
        let extra: usize = self
            .extra
            .iter()
            .map(|(key, value)| {
                std::mem::size_of::<(Box<str>, ModValue)>() + key.len() + text(value)
            })
            .sum();
        self.weapon_type.as_ref().map_or(0, |name| name.len())
            + self.crit_chance.as_ref().map_or(0, text)
            + extra
    }
}

impl From<&tc_item::WeaponData> for WeaponSource {
    /// An item's `weaponData[slot]`: its typed stats, and its name, range bonus, reload speed,
    /// damage per second and `WeaponData` mod keys as extra keys.
    fn from(item: &tc_item::WeaponData) -> Self {
        let mut extra = item.extra.clone();
        let mut number = |key: &str, value: Option<f64>| {
            if let Some(value) = value {
                extra.insert(key.into(), ModValue::Number(value));
            }
        };
        number("rangeBonus", item.range_bonus);
        number("ReloadSpeedInc", item.reload_speed_inc);
        number("ElementalDPS", item.elemental_dps);
        number("TotalDPS", Some(item.total_dps));
        let mut damage = DamageTypeMap::<HitRange>::default();
        for (kind, hit) in DamageType::ALL.into_iter().zip(&item.damage) {
            damage[kind] = HitRange {
                min: hit.min,
                max: hit.max,
            };
            number(&format!("{}DPS", kind.name()), hit.dps);
        }
        extra.insert("name".into(), ModValue::Str(item.name.clone()));
        Self {
            weapon_type: Some(item.kind.clone()),
            attack_rate: item.attack_rate,
            attack_speed_inc: item.attack_speed_inc,
            crit_chance: item.crit_chance.map(ModValue::Number),
            damage,
            reload_time: item.reload_time,
            range: item.range,
            extra,
        }
    }
}

/// What one offence pass reads its base values from.
#[derive(Clone, Copy, Debug)]
pub enum PassSource<'a> {
    /// The `Skill` pass's source, the skill's data itself.
    Skill(&'a SkillData),
    /// A hand pass's copy of its weapon.
    Hand(&'a WeaponSource),
}

impl<'a> PassSource<'a> {
    /// `source.CritChance`.
    #[must_use]
    pub fn crit_chance(self) -> Option<&'a ModValue> {
        match self {
            Self::Skill(data) => data.get(CRIT_CHANCE),
            Self::Hand(weapon) => weapon.crit_chance.as_ref(),
        }
    }

    /// `source.AttackRate` when it is a number.
    #[must_use]
    pub fn attack_rate(self) -> Option<f64> {
        self.number(ATTACK_RATE, |weapon| weapon.attack_rate)
    }

    /// `source.AttackSpeedInc` when it is a number.
    #[must_use]
    pub fn attack_speed_inc(self) -> Option<f64> {
        self.number(ATTACK_SPEED_INC, |weapon| weapon.attack_speed_inc)
    }

    /// `source.ReloadTime` when it is a number.
    #[must_use]
    pub fn reload_time(self) -> Option<f64> {
        self.number(RELOAD_TIME, |weapon| weapon.reload_time)
    }

    /// `source.<Type>Min` and `source.<Type>Max`, each when it is a number.
    #[must_use]
    pub fn damage(self, kind: DamageType) -> HitRange {
        match self {
            Self::Skill(data) => {
                let (min, max) = range_keys(kind);
                HitRange {
                    min: data.number(min),
                    max: data.number(max),
                }
            }
            Self::Hand(weapon) => weapon.damage[kind],
        }
    }

    /// `source.type` when it is a string.
    #[must_use]
    pub fn weapon_type(self) -> Option<&'a str> {
        match self {
            Self::Skill(data) => match data.get(TYPE) {
                Some(ModValue::Str(name)) => Some(name),
                _ => None,
            },
            Self::Hand(weapon) => weapon.weapon_type.as_deref(),
        }
    }

    /// `source[key]`.
    #[must_use]
    pub fn get(self, key: &str) -> Option<Cow<'a, ModValue>> {
        match self {
            Self::Skill(data) => data.get(key).map(Cow::Borrowed),
            Self::Hand(weapon) => weapon.get(key),
        }
    }

    fn number(self, key: &str, field: fn(&WeaponSource) -> Option<f64>) -> Option<f64> {
        match self {
            Self::Skill(data) => data.number(key),
            Self::Hand(weapon) => field(weapon),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn data() -> SkillData {
        let mut data = SkillData::default();
        for (key, value) in [
            (CRIT_CHANCE, ModValue::Str("100".into())),
            (ATTACK_RATE, ModValue::Number(1.5)),
            (ATTACK_SPEED_INC, ModValue::Number(10.0)),
            (RELOAD_TIME, ModValue::Number(0.8)),
            ("FireMin", ModValue::Number(3.0)),
            ("FireMax", ModValue::Str("9".into())),
            (TYPE, ModValue::Str("Bow".into())),
            ("other", ModValue::Bool(true)),
        ] {
            data.set(key, value).unwrap();
        }
        data
    }

    fn weapon() -> WeaponSource {
        let mut weapon = WeaponSource {
            weapon_type: Some("One Hand Mace".into()),
            attack_rate: Some(1.45),
            attack_speed_inc: Some(5.0),
            crit_chance: Some(ModValue::Number(5.0)),
            reload_time: Some(0.6),
            range: Some(11.0),
            ..WeaponSource::default()
        };
        weapon.damage[DamageType::Physical] = HitRange {
            min: Some(6.0),
            max: None,
        };
        weapon
            .extra
            .insert("name".into(), ModValue::Str("Hammer".into()));
        weapon
    }

    #[test]
    fn a_skill_source_reads_the_skill_data_keys() {
        let data = data();
        let source = PassSource::Skill(&data);
        assert_eq!(source.crit_chance(), Some(&ModValue::Str("100".into())));
        assert_eq!(source.attack_rate(), Some(1.5));
        assert_eq!(source.attack_speed_inc(), Some(10.0));
        assert_eq!(source.reload_time(), Some(0.8));
        let fire = HitRange {
            min: Some(3.0),
            max: None,
        };
        assert_eq!(source.damage(DamageType::Fire), fire);
        assert_eq!(source.damage(DamageType::Cold), HitRange::default());
        assert_eq!(source.weapon_type(), Some("Bow"));
        assert_eq!(source.get("other").as_deref(), Some(&ModValue::Bool(true)));
        assert_eq!(source.get("missing"), None);
    }

    #[test]
    fn a_skill_source_without_keys_reads_none() {
        let data = SkillData::default();
        let source = PassSource::Skill(&data);
        assert_eq!(source.crit_chance(), None);
        assert_eq!(source.attack_rate(), None);
        assert_eq!(source.weapon_type(), None);
    }

    #[test]
    fn a_hand_source_reads_the_weapon_fields() {
        let weapon = weapon();
        let source = PassSource::Hand(&weapon);
        assert_eq!(source.crit_chance(), Some(&ModValue::Number(5.0)));
        assert_eq!(source.attack_rate(), Some(1.45));
        assert_eq!(source.attack_speed_inc(), Some(5.0));
        assert_eq!(source.reload_time(), Some(0.6));
        let physical = HitRange {
            min: Some(6.0),
            max: None,
        };
        assert_eq!(source.damage(DamageType::Physical), physical);
        assert_eq!(source.weapon_type(), Some("One Hand Mace"));
        let get = |key| source.get(key).map(Cow::into_owned);
        assert_eq!(get("PhysicalMin"), Some(ModValue::Number(6.0)));
        assert_eq!(get("PhysicalMax"), None);
        assert_eq!(get("range"), Some(ModValue::Number(11.0)));
        assert_eq!(get("type"), Some(ModValue::Str("One Hand Mace".into())));
        assert_eq!(get("CritChance"), Some(ModValue::Number(5.0)));
        assert_eq!(get("name"), Some(ModValue::Str("Hammer".into())));
        assert_eq!(get("missing"), None);
    }

    #[test]
    fn a_string_crit_chance_override_stays_a_string() {
        let weapon = WeaponSource {
            crit_chance: Some(ModValue::Str("100".into())),
            ..WeaponSource::default()
        };
        let source = PassSource::Hand(&weapon);
        assert_eq!(source.crit_chance(), Some(&ModValue::Str("100".into())));
    }

    #[test]
    fn the_unarmed_weapon_has_type_rate_crit_and_physical_damage() {
        let unarmed = crate::test_data::DATA.unarmed_weapon(0).unwrap();
        let weapon = WeaponSource::unarmed(unarmed);
        assert_eq!(weapon.weapon_type.as_deref(), Some("None"));
        assert_eq!(weapon.attack_rate, Some(unarmed.attack_rate));
        let crit = Some(ModValue::Number(unarmed.crit_chance));
        assert_eq!(weapon.crit_chance, crit);
        let physical = HitRange {
            min: Some(2.0),
            max: Some(6.0),
        };
        assert_eq!(weapon.damage[DamageType::Physical], physical);
        assert_eq!(weapon.damage[DamageType::Fire], HitRange::default());
        assert!(weapon.extra.is_empty());
        assert!(weapon.heap_bytes() >= 4);
    }
}
