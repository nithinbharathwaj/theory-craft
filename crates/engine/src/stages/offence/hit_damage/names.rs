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
    pub(super) taken: [ModName; 2],
    pub(super) resist: Box<[ModName]>,
    pub(super) resist_override: [ModName; 1],
    pub(super) resist_stat: Box<str>,
    pub(super) equal_to_yours: [ModName; 1],
    pub(super) ignore_resist: Box<[ModName]>,
    pub(super) enemy_ignores_resist: [ModName; 1],
    pub(super) pen: Box<[ModName]>,
    pub(super) min_pen: Box<[ModName]>,
    pub(super) has_damage: Box<str>,
    pub(super) highest: Box<str>,
    pub(super) hit_by: VarId,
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
        let pen: Box<[ModName]> = match kind {
            DamageType::Chaos => Box::new(one("ChaosPenetration")),
            _ => with_elemental(format!("{kind}Penetration"), "ElementalPenetration"),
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
            taken: [name("DamageTaken"), name(&format!("{kind}DamageTaken"))],
            resist: with_elemental(format!("{kind}Resist"), "ElementalResist"),
            resist_override: one(&format!("{kind}Resist")),
            resist_stat: format!("{kind}Resist").into(),
            equal_to_yours: one(&format!("Enemy{kind}ResistEqualToYours")),
            ignore_resist: with_elemental(
                format!("Ignore{kind}Resistance"),
                "IgnoreElementalResistances",
            ),
            enemy_ignores_resist: one(&format!("SelfIgnore{kind}Resistance")),
            pen,
            min_pen: with_elemental(
                format!("{kind}PenetrationMinimum"),
                "ElementalPenetrationMinimum",
            ),
            has_damage: format!("Condition:{kind}HasDamage").into(),
            highest: format!("Condition:{kind}IsHighestDamageType").into(),
            hit_by: VarId::from_pob(&format!("HitBy{kind}Damage")),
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
    pub(super) elemental_taken: [ModName; 1],
    pub(super) projectile_taken: [ModName; 1],
    pub(super) projectile_attack_taken: [ModName; 1],
    pub(super) trap_mine_taken: [ModName; 1],
    pub(super) chaos_lowest: [ModName; 1],
    pub(super) chaos_highest: [ModName; 1],
    pub(super) elemental_lowest: [ModName; 1],
    pub(super) invert_chance: [ModName; 1],
    pub(super) cannot_pen_ignore: [ModName; 1],
    pub(super) ignore_non_negative: [ModName; 1],
    pub(super) do_not_change_max_resist: [ModName; 1],
    pub(super) armour: [ModName; 1],
    pub(super) armour_name: ModName,
    pub(super) can_break_below_zero: VarId,
    pub(super) broken_below_zero_max: VarId,
    pub(super) ignore_armour_chance: [ModName; 1],
    pub(super) ignore_armour: [ModName; 1],
    pub(super) ignored_armour: ModName,
    pub(super) armour_as_though: [ModName; 1],
    pub(super) ignore_reduction_chance: [ModName; 1],
    pub(super) ignore_reduction: [ModName; 1],
    pub(super) physical_reduction: [ModName; 1],
    pub(super) enemy_physical_reduction: [ModName; 1],
    pub(super) partial_ignore_reduction: [ModName; 1],
    pub(super) equilibrium: [ModName; 1],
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
            elemental_taken: one("ElementalDamageTaken"),
            projectile_taken: one("ProjectileDamageTaken"),
            projectile_attack_taken: one("ProjectileAttackDamageTaken"),
            trap_mine_taken: one("TrapMineDamageTaken"),
            chaos_lowest: one("ChaosDamageUsesLowestResistance"),
            chaos_highest: one("ChaosDamageUsesHighestResistance"),
            elemental_lowest: one("ElementalDamageUsesLowestResistance"),
            invert_chance: one("HitsInvertEleResChance"),
            cannot_pen_ignore: one("CannotElePenIgnore"),
            ignore_non_negative: one("IgnoreNonNegativeEleRes"),
            do_not_change_max_resist: one("DoNotChangeMaxResFromConfig"),
            armour: one("Armour"),
            armour_name: name("Armour"),
            can_break_below_zero: VarId::from_pob("CanArmourBreakBelowZero"),
            broken_below_zero_max: VarId::from_pob("ArmourBrokenBelowZeroMax"),
            ignore_armour_chance: one("ChanceToIgnoreEnemyArmour"),
            ignore_armour: one("IgnoreEnemyArmour"),
            ignored_armour: name("IgnoreArmour"),
            armour_as_though: one("CalcArmourAsThoughDealing"),
            ignore_reduction_chance: one("ChanceToIgnoreEnemyPhysicalDamageReduction"),
            ignore_reduction: one("IgnoreEnemyPhysicalDamageReduction"),
            physical_reduction: one("PhysicalDamageReduction"),
            enemy_physical_reduction: one("EnemyPhysicalDamageReduction"),
            partial_ignore_reduction: one("PartialIgnoreEnemyPhysicalDamageReduction"),
            equilibrium: one("ElementalEquilibrium"),
            highest_override: one("IsHighestDamageTypeOVERRIDE"),
            critical_strike: VarId::from_pob("CriticalStrike"),
        }
    }
}
