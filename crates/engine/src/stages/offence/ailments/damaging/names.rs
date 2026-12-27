//! The mod names and skill keys `offence.damaging_ailments` reads.

use tc_core::calc::ailment::DamagingAilment;
use tc_core::calc::damage::{DamageType, DamageTypeMap};
use tc_core::model::ModName;
use tc_core::stats::OutStat;

use crate::CalcError;
use crate::stages::offence::ailments::source::AilmentSource;
use crate::stages::offence::ailments::{default_types, one};
use crate::stages::setup::tables::Tables;

/// The ground an ailment can leave: the mod giving the percent of its damage the ground deals,
/// and the stats of the ground's DPS and of the flag that the ailment made it.
#[derive(Debug)]
pub(super) struct Ground {
    pub(super) percent: [ModName; 1],
    pub(super) dps: OutStat,
    pub(super) from_ailment: OutStat,
}

impl Ground {
    fn of(ailment: DamagingAilment) -> Option<Self> {
        let (percent, dps, from_ailment) = match ailment {
            DamagingAilment::Bleed => return None,
            DamagingAilment::Poison => (
                "PoisonDpsAsCausticGround",
                OutStat::CausticGroundDPS,
                OutStat::CausticGroundFromPoison,
            ),
            DamagingAilment::Ignite => (
                "IgniteDpsAsBurningGround",
                OutStat::BurningGroundDPS,
                OutStat::BurningGroundFromIgnite,
            ),
        };
        Some(Self {
            percent: one(percent),
            dps,
            from_ailment,
        })
    }
}

/// The names of one damaging ailment.
#[derive(Debug)]
pub(super) struct AilmentNames {
    pub(super) ailment: DamagingAilment,
    pub(super) damage_type: DamageType,
    pub(super) type_can: DamageTypeMap<[ModName; 1]>,
    pub(super) can_stack: [ModName; 1],
    pub(super) can_stack_flag: Box<str>,
    pub(super) stacks: [ModName; 1],
    pub(super) faster: [ModName; 1],
    pub(super) enemy_faster: [ModName; 1],
    pub(super) slower: [ModName; 1],
    pub(super) skill_duration: Box<str>,
    pub(super) duration_base: [ModName; 1],
    pub(super) duration: DamageTypeMap<[ModName; 5]>,
    pub(super) enemy_duration: DamageTypeMap<[ModName; 3]>,
    pub(super) configured: [ModName; 1],
    pub(super) single: Box<str>,
    pub(super) flag: Box<str>,
    pub(super) to_chaos: [ModName; 1],
    pub(super) to_fire: [ModName; 1],
    pub(super) source: AilmentSource,
    pub(super) ground: Option<Ground>,
}

impl AilmentNames {
    fn new(tables: Tables<'_>, ailment: DamagingAilment) -> Result<Self, CalcError> {
        let (scales_from, damage_type) = default_types(tables, ailment)?;
        let name = ailment.name();
        let lower = name.to_lowercase();
        let named = |pattern: &str| one(&pattern.replace("{A}", name));
        Ok(Self {
            ailment,
            damage_type,
            type_can: DamageTypeMap::from_fn(|kind| one(&format!("{kind}Can{name}"))),
            can_stack: named("{A}CanStack"),
            can_stack_flag: format!("{lower}CanStack").into(),
            stacks: named("{A}Stacks"),
            faster: named("{A}Faster"),
            enemy_faster: named("Self{A}Faster"),
            slower: named("{A}Slower"),
            skill_duration: format!("{lower}DurationIsSkillDuration").into(),
            duration_base: named("{A}DurationBase"),
            duration: DamageTypeMap::from_fn(|kind| {
                [
                    format!("Enemy{name}Duration"),
                    "EnemyAilmentDuration".to_owned(),
                    format!("Enemy{}AilmentDuration", type_mod(kind)),
                    "DamagingAilmentDuration".to_owned(),
                    "Duration".to_owned(),
                ]
                .map(|pob| ModName::from_pob(&pob))
            }),
            enemy_duration: DamageTypeMap::from_fn(|kind| {
                [
                    format!("Self{name}Duration"),
                    "SelfAilmentDuration".to_owned(),
                    format!("Self{}AilmentDuration", type_mod(kind)),
                ]
                .map(|pob| ModName::from_pob(&pob))
            }),
            configured: named("Multiplier:{A}Stacks"),
            single: format!("Condition:Single{name}").into(),
            flag: lower.into(),
            to_chaos: named("{A}ToChaos"),
            to_fire: named("{A}ToFire"),
            source: AilmentSource::new(name, scales_from),
            ground: Ground::of(ailment),
        })
    }

    /// The duration modifiers of `kind`, with the skill's duration's when the ailment lasts as
    /// long as the skill.
    pub(super) fn duration(&self, kind: DamageType, skill_duration: bool) -> &[ModName] {
        let names = &self.duration[kind];
        if skill_duration {
            names
        } else {
            names.split_at(4).0
        }
    }
}

/// The ailment duration modifiers of `kind` name it, or "Elemental" for an element.
const fn type_mod(kind: DamageType) -> &'static str {
    match kind {
        DamageType::Physical => "Physical",
        DamageType::Chaos => "Chaos",
        DamageType::Lightning | DamageType::Cold | DamageType::Fire => "Elemental",
    }
}

/// Every name `offence.damaging_ailments` reads.
#[derive(Debug)]
pub(super) struct Names {
    pub(super) ailments: [AilmentNames; 3],
    pub(super) deal_no: DamageTypeMap<[ModName; 2]>,
    pub(super) no_dot: [ModName; 1],
    pub(super) magnitude: [ModName; 1],
    pub(super) effect: [ModName; 1],
    pub(super) expire_faster: [ModName; 1],
    pub(super) totems_summoned: [ModName; 1],
    pub(super) totem_limits: [ModName; 2],
    pub(super) totem_limit: [ModName; 1],
    pub(super) taken: DamageTypeMap<Box<[ModName]>>,
    pub(super) fire_taken: Box<[ModName]>,
}

impl Names {
    pub(super) fn new(tables: Tables<'_>) -> Result<Self, CalcError> {
        let taken = |kind: DamageType, elemental: bool| -> Box<[ModName]> {
            let mut names = vec![
                "DamageTaken".to_owned(),
                "DamageTakenOverTime".to_owned(),
                format!("{kind}DamageTaken"),
                format!("{kind}DamageTakenOverTime"),
            ];
            if elemental {
                names.push("ElementalDamageTaken".to_owned());
            }
            names.iter().map(|pob| ModName::from_pob(pob)).collect()
        };
        let [bleed, poison, ignite] = DamagingAilment::ALL;
        Ok(Self {
            ailments: [
                AilmentNames::new(tables, bleed)?,
                AilmentNames::new(tables, poison)?,
                AilmentNames::new(tables, ignite)?,
            ],
            deal_no: DamageTypeMap::from_fn(|kind| {
                [
                    ModName::from_pob(&format!("DealNo{kind}")),
                    ModName::from_pob("DealNoDamage"),
                ]
            }),
            no_dot: one("DealNoDamageOverTime"),
            magnitude: one("AilmentMagnitude"),
            effect: one("AilmentEffect"),
            expire_faster: one("BuffExpireFaster"),
            totems_summoned: one("TotemsSummoned"),
            totem_limits: [
                ModName::from_pob("ActiveTotemLimit"),
                ModName::from_pob("ActiveBallistaLimit"),
            ],
            totem_limit: one("ActiveTotemLimit"),
            taken: DamageTypeMap::from_fn(|kind| taken(kind, kind.is_elemental())),
            fire_taken: taken(DamageType::Fire, false),
        })
    }
}
