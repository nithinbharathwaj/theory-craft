//! The mod names, source keys and conditions `offence.hit_damage` reads and writes, built once.

use tc_core::calc::damage::{DamageType, DamageTypeMap};
use tc_core::model::{ModName, VarId};

fn name(pob: &str) -> ModName {
    ModName::from_pob(pob)
}

fn one(pob: &str) -> [ModName; 1] {
    [name(pob)]
}

/// The names of one damage type.
#[derive(Debug)]
pub(super) struct TypeNames {
    pub(super) deal_no: [ModName; 2],
    pub(super) source_min: Box<str>,
    pub(super) source_max: Box<str>,
    pub(super) bonus_min: Box<str>,
    pub(super) bonus_max: Box<str>,
    pub(super) added_min: [ModName; 1],
    pub(super) added_max: [ModName; 1],
    pub(super) enemy_added_min: [ModName; 1],
    pub(super) enemy_added_max: [ModName; 1],
    pub(super) added_mult: [ModName; 2],
    pub(super) damage: Box<[ModName]>,
    pub(super) more_min: [ModName; 1],
    pub(super) more_max: [ModName; 1],
    pub(super) lucky_chance: [ModName; 2],
    pub(super) has_damage: Box<str>,
    pub(super) highest: Box<str>,
}

impl TypeNames {
    fn new(kind: DamageType) -> Self {
        let with_elemental = |own: String, elemental: &str| -> Box<[ModName]> {
            let mut names = vec![name(&own)];
            if kind.is_elemental() {
                names.push(name(elemental));
            }
            names.into_boxed_slice()
        };
        Self {
            deal_no: [name(&format!("DealNo{kind}")), name("DealNoDamage")],
            source_min: format!("{kind}Min").into(),
            source_max: format!("{kind}Max").into(),
            bonus_min: format!("{kind}BonusMin").into(),
            bonus_max: format!("{kind}BonusMax").into(),
            added_min: one(&format!("{kind}Min")),
            added_max: one(&format!("{kind}Max")),
            enemy_added_min: one(&format!("Self{kind}Min")),
            enemy_added_max: one(&format!("Self{kind}Max")),
            added_mult: [name(&format!("Added{kind}Damage")), name("AddedDamage")],
            damage: [name("Damage")]
                .into_iter()
                .chain(with_elemental(format!("{kind}Damage"), "ElementalDamage"))
                .collect(),
            more_min: one(&format!("Min{kind}Damage")),
            more_max: one(&format!("Max{kind}Damage")),
            lucky_chance: [
                name(&format!("{kind}LuckyHitsChance")),
                name("LuckyHitsChance"),
            ],
            has_damage: format!("Condition:{kind}HasDamage").into(),
            highest: format!("Condition:{kind}IsHighestDamageType").into(),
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
    pub(super) warcry_max_hit: [ModName; 1],
    pub(super) lucky_hits: [ModName; 1],
    pub(super) lightning_no_crit_lucky: [ModName; 1],
    pub(super) crit_lucky: [ModName; 1],
    pub(super) elemental_lucky: [ModName; 1],
    pub(super) highest_override: [ModName; 1],
    pub(super) critical_strike: VarId,
}

impl Names {
    pub(super) fn new() -> Self {
        Self {
            types: DamageTypeMap::from_fn(TypeNames::new),
            life_reservation: one("LifeReservationPercent"),
            gain_only_cold: one("DamageGainIsOnlyCold"),
            base_multiplier: "baseMultiplier",
            warcry_max_hit: one("Condition:WarcryMaxHit"),
            lucky_hits: one("LuckyHits"),
            lightning_no_crit_lucky: one("LightningNoCritLucky"),
            crit_lucky: one("CritLucky"),
            elemental_lucky: one("ElementalLuckHits"),
            highest_override: one("IsHighestDamageTypeOVERRIDE"),
            critical_strike: VarId::from_pob("CriticalStrike"),
        }
    }
}
