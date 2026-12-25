//! The mod names, source keys and conditions `offence.hit_damage` reads and writes, built once.

use tc_core::calc::damage::{DamageType, DamageTypeMap};
use tc_core::model::ModName;

fn name(pob: &str) -> ModName {
    ModName::from_pob(pob)
}

fn one(pob: &str) -> [ModName; 1] {
    [name(pob)]
}

/// The names of one damage type.
#[derive(Debug)]
pub(super) struct TypeNames {
    pub(super) source_min: Box<str>,
    pub(super) source_max: Box<str>,
    pub(super) bonus_min: Box<str>,
    pub(super) bonus_max: Box<str>,
    pub(super) added_min: [ModName; 1],
    pub(super) added_max: [ModName; 1],
    pub(super) enemy_added_min: [ModName; 1],
    pub(super) enemy_added_max: [ModName; 1],
    pub(super) added_mult: [ModName; 2],
}

impl TypeNames {
    fn new(kind: DamageType) -> Self {
        Self {
            source_min: format!("{kind}Min").into(),
            source_max: format!("{kind}Max").into(),
            bonus_min: format!("{kind}BonusMin").into(),
            bonus_max: format!("{kind}BonusMax").into(),
            added_min: one(&format!("{kind}Min")),
            added_max: one(&format!("{kind}Max")),
            enemy_added_min: one(&format!("Self{kind}Min")),
            enemy_added_max: one(&format!("Self{kind}Max")),
            added_mult: [name(&format!("Added{kind}Damage")), name("AddedDamage")],
        }
    }
}

/// Every name the stage uses.
#[derive(Debug)]
pub(super) struct Names {
    pub(super) types: DamageTypeMap<TypeNames>,
    pub(super) life_reservation: [ModName; 1],
    pub(super) gain_only_cold: [ModName; 1],
    pub(super) base_multiplier: &'static str,
}

impl Names {
    pub(super) fn new() -> Self {
        Self {
            types: DamageTypeMap::from_fn(TypeNames::new),
            life_reservation: one("LifeReservationPercent"),
            gain_only_cold: one("DamageGainIsOnlyCold"),
            base_multiplier: "baseMultiplier",
        }
    }
}
