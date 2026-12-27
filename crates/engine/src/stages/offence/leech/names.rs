//! The mod names and conditions the leech stages read, built once.

use tc_core::calc::damage::{DamageType, DamageTypeMap};
use tc_core::calc::leech::Resource;
use tc_core::model::{ModName, VarId};

fn name(pob: &str) -> ModName {
    ModName::from_pob(pob)
}

fn one(pob: &str) -> [ModName; 1] {
    [name(pob)]
}

/// The names of one resource's leech from one damage type (`getDmgTypeLeechPercent`).
#[derive(Debug)]
pub(super) struct TypeLeech {
    pub(super) excluded: [ModName; 1],
    pub(super) no_elemental: Option<[ModName; 1]>,
    pub(super) based_on_elemental: Option<[ModName; 1]>,
    pub(super) based_on_type: [ModName; 1],
    pub(super) leech: Box<[ModName]>,
}

impl TypeLeech {
    fn new(resource: Resource, kind: DamageType) -> Self {
        let res = resource.pob_name();
        let elemental = |pob: String| kind.is_elemental().then(|| one(&pob));
        let mut leech = vec![
            name(&format!("Damage{res}Leech")),
            name(&format!("{kind}Damage{res}Leech")),
        ];
        if kind.is_elemental() {
            leech.push(name(&format!("ElementalDamage{res}Leech")));
        }
        Self {
            excluded: one(&format!("Condition:No{res}LeechFrom{kind}Damage")),
            no_elemental: elemental(format!("No{res}LeechFromElementalDamage")),
            based_on_elemental: elemental(format!("{res}LeechBasedOnElementalDamage")),
            based_on_type: one(&format!("{res}LeechBasedOn{kind}Damage")),
            leech: leech.into_boxed_slice(),
        }
    }
}

/// The names of one resource.
#[derive(Debug)]
pub(super) struct ResourceNames {
    pub(super) types: DamageTypeMap<TypeLeech>,
    pub(super) cannot_leech: [ModName; 1],
    pub(super) cannot_leech_from_enemy: [ModName; 1],
    pub(super) cannot_gain: [ModName; 1],
    pub(super) enemy_leech: [ModName; 1],
    pub(super) instant: [ModName; 1],
    pub(super) rate: [ModName; 1],
    pub(super) amount: [ModName; 1],
    pub(super) on_hit: [ModName; 1],
    pub(super) enemy_on_hit: [ModName; 1],
    pub(super) on_kill: [ModName; 1],
    pub(super) regen: [ModName; 1],
    pub(super) recovery_rate: [ModName; 1],
}

impl ResourceNames {
    fn new(resource: Resource) -> Self {
        let res = resource.pob_name();
        Self {
            types: DamageTypeMap::from_fn(|kind| TypeLeech::new(resource, kind)),
            cannot_leech: one(&format!("CannotLeech{res}")),
            cannot_leech_from_enemy: one(&format!("CannotLeech{res}FromSelf")),
            cannot_gain: one(&format!("CannotGain{res}")),
            enemy_leech: one(&format!("SelfDamage{res}Leech")),
            instant: one(&format!("Instant{res}Leech")),
            rate: one(&format!("{res}LeechRate")),
            amount: one(&format!("{res}LeechAmount")),
            on_hit: one(&format!("{res}OnHit")),
            enemy_on_hit: one(&format!("Self{res}OnHit")),
            on_kill: one(&format!("{res}OnKill")),
            regen: one(&format!("{res}Regen")),
            recovery_rate: one(&format!("{res}RecoveryRate")),
        }
    }
}

/// Every name the leech stages use.
#[derive(Debug)]
pub(super) struct Names {
    life: ResourceNames,
    mana: ResourceNames,
    energy_shield: ResourceNames,
    pub(super) deal_no: DamageTypeMap<[ModName; 2]>,
    pub(super) ghost_reaver: [ModName; 1],
    pub(super) totem_leech: [ModName; 1],
    pub(super) mana_recovers_energy_shield: [ModName; 1],
    pub(super) life_only_from_leech: [ModName; 1],
    pub(super) unaffected_by_non_instant: [ModName; 1],
    pub(super) immortal_ambition: [ModName; 1],
    pub(super) critical_strike: VarId,
}

impl Names {
    pub(super) fn new() -> Self {
        Self {
            life: ResourceNames::new(Resource::Life),
            mana: ResourceNames::new(Resource::Mana),
            energy_shield: ResourceNames::new(Resource::EnergyShield),
            deal_no: DamageTypeMap::from_fn(|kind| {
                [name(&format!("DealNo{kind}")), name("DealNoDamage")]
            }),
            ghost_reaver: one("GhostReaver"),
            totem_leech: one("DamageLifeLeechToPlayer"),
            mana_recovers_energy_shield: one("ManaLeechRecoversEnergyShield"),
            life_only_from_leech: one("CannotRecoverLifeOutsideLeech"),
            unaffected_by_non_instant: one("UnaffectedByNonInstantLifeLeech"),
            immortal_ambition: one("ImmortalAmbition"),
            critical_strike: VarId::from_pob("CriticalStrike"),
        }
    }

    /// The names of `resource`.
    pub(super) const fn of(&self, resource: Resource) -> &ResourceNames {
        match resource {
            Resource::Life => &self.life,
            Resource::Mana => &self.mana,
            Resource::EnergyShield => &self.energy_shield,
        }
    }
}
