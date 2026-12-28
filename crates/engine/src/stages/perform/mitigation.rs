//! The mitigation stage, `defence.mitigation`: each damage type's damage reduction and its
//! maximum, the recovery on block and suppression, and the chances to avoid damage
//! (design note 0031).

// Behaviour reference: CalcDefence.lua calcs.defence § Damage Reduction (lines 1875-1890),
// § recovery on block and damage avoidances (lines 1915-1944, 1977) @ 868135ae

use std::slice;

use tc_core::calc::damage::{DamageType, DamageTypeMap};
use tc_core::calc::pob_math::lua;
use tc_core::model::{ModKind, ModName};
use tc_data::GameData;

use super::db::Db;
use super::unmodelled;
use crate::stages::setup::new_mod::NewMod;
use crate::stages::setup::tables::Tables;
use crate::{CalcError, InvocationId, OutFamily, OutStat, Stage, StageCtx, StageId};

const ID: StageId = StageId::new("defence.mitigation");

const RECOVERY: [(&str, OutStat); 5] = [
    ("ManaOnBlock", OutStat::ManaOnBlock),
    ("WardOnBlock", OutStat::WardOnBlock),
    ("EnergyShieldOnBlock", OutStat::EnergyShieldOnBlock),
    (
        "EnergyShieldOnSpellBlock",
        OutStat::EnergyShieldOnSpellBlock,
    ),
    ("EnergyShieldOnSuppress", OutStat::EnergyShieldOnSuppress),
];

const READS: [&str; 14] = [
    "DamageReductionMax",
    "CannotRecoverLifeOutsideLeech",
    "LifeOnBlock",
    "LifeOnSuppress",
    "ManaOnBlock",
    "WardOnBlock",
    "EnergyShieldOnBlock",
    "EnergyShieldOnSpellBlock",
    "EnergyShieldOnSuppress",
    "AvoidProjectilesChance",
    "AvoidAllDamageFromHitsChance",
    "ImpaleImmune",
    "AvoidImpale",
    "ReduceCritExtraDamage",
];

#[derive(Clone, Copy, Debug)]
struct TypeStats {
    max: OutStat,
    reduction: OutStat,
    when_hit: OutStat,
    avoid: OutStat,
}

const fn type_stats(kind: DamageType) -> TypeStats {
    match kind {
        DamageType::Physical => TypeStats {
            max: OutStat::PhysicalDamageReductionMax,
            reduction: OutStat::BasePhysicalDamageReduction,
            when_hit: OutStat::BasePhysicalDamageReductionWhenHit,
            avoid: OutStat::AvoidPhysicalDamageChance,
        },
        DamageType::Lightning => TypeStats {
            max: OutStat::LightningDamageReductionMax,
            reduction: OutStat::BaseLightningDamageReduction,
            when_hit: OutStat::BaseLightningDamageReductionWhenHit,
            avoid: OutStat::AvoidLightningDamageChance,
        },
        DamageType::Cold => TypeStats {
            max: OutStat::ColdDamageReductionMax,
            reduction: OutStat::BaseColdDamageReduction,
            when_hit: OutStat::BaseColdDamageReductionWhenHit,
            avoid: OutStat::AvoidColdDamageChance,
        },
        DamageType::Fire => TypeStats {
            max: OutStat::FireDamageReductionMax,
            reduction: OutStat::BaseFireDamageReduction,
            when_hit: OutStat::BaseFireDamageReductionWhenHit,
            avoid: OutStat::AvoidFireDamageChance,
        },
        DamageType::Chaos => TypeStats {
            max: OutStat::ChaosDamageReductionMax,
            reduction: OutStat::BaseChaosDamageReduction,
            when_hit: OutStat::BaseChaosDamageReductionWhenHit,
            avoid: OutStat::AvoidChaosDamageChance,
        },
    }
}

#[derive(Debug)]
struct TypeNames {
    max: ModName,
    reduction: Box<[ModName]>,
    when_hit: ModName,
    avoid: ModName,
}

impl TypeNames {
    fn new(kind: DamageType) -> Self {
        let name = kind.name();
        let elemental = kind
            .is_elemental()
            .then(|| ModName::from_pob("ElementalDamageReduction"));
        let reduction = [ModName::from_pob(&format!("{name}DamageReduction"))];
        Self {
            max: ModName::from_pob(&format!("{name}DamageReductionMax")),
            reduction: reduction.into_iter().chain(elemental).collect(),
            when_hit: ModName::from_pob(&format!("{name}DamageReductionWhenHit")),
            avoid: ModName::from_pob(&format!("Avoid{name}DamageChance")),
        }
    }

    fn all(&self) -> impl Iterator<Item = &ModName> {
        [&self.max, &self.when_hit, &self.avoid]
            .into_iter()
            .chain(&self.reduction)
    }
}

/// The mitigation stage of one calculation.
#[derive(Debug)]
pub struct Mitigation<'d> {
    tables: Tables<'d>,
    names: DamageTypeMap<TypeNames>,
    reads: Box<[&'static str]>,
}

impl<'d> Mitigation<'d> {
    /// The stage, reading the game data's tables.
    #[must_use]
    pub fn new(data: &'d GameData) -> Self {
        let names = DamageTypeMap::from_fn(TypeNames::new);
        let per_type = unmodelled::stat_names(names.iter().flat_map(|(_, names)| names.all()));
        Self {
            tables: Tables::new(data),
            reads: READS.into_iter().chain(per_type.iter().copied()).collect(),
            names,
        }
    }
}

impl Stage for Mitigation<'_> {
    fn id(&self) -> StageId {
        ID
    }

    fn writes(&self) -> &'static [OutFamily] {
        &[OutFamily::Mitigation]
    }

    fn run(&self, ctx: &mut StageCtx<'_>, invocation: &InvocationId) -> Result<(), CalcError> {
        ctx.charge_iter(DamageType::ALL.len().saturating_mul(2))?;
        let db = Db::of(ctx, invocation)?;
        unmodelled::report_reads(ctx, db, &self.reads)?;
        let cap = self.tables.constant("misc", "DamageReductionCap")?;
        self.damage_reduction(ctx, db, cap)?;
        recovery(ctx, db)?;
        let cap = self.tables.constant("misc", "AvoidChanceCap")?;
        self.avoidance(ctx, db, cap)
    }
}

impl Mitigation<'_> {
    fn damage_reduction(&self, ctx: &mut StageCtx<'_>, db: Db, cap: f64) -> Result<(), CalcError> {
        let max = db.max(ctx, "DamageReductionMax")?.unwrap_or(cap);
        ctx.set_stat(db.actor, OutStat::DamageReductionMax, max)?;
        let armour = NewMod::new("ArmourAppliesToPhysicalDamageTaken", ModKind::Base, 100.0);
        ctx.add_mod(db.actor, armour.build())?;
        for (kind, names) in self.names.iter() {
            let stats = type_stats(kind);
            let type_max = lua::min(db.max_name(ctx, &names.max)?.unwrap_or(cap), max);
            ctx.set_stat(db.actor, stats.max, type_max)?;
            let base = lua::max(0.0, db.sum_names(ctx, ModKind::Base, &names.reduction)?);
            let reduction = lua::min(base, type_max);
            ctx.set_stat(db.actor, stats.reduction, reduction)?;
            let when_hit = slice::from_ref(&names.when_hit);
            let when_hit = reduction + db.sum_names(ctx, ModKind::Base, when_hit)?;
            ctx.set_stat(db.actor, stats.when_hit, lua::min(when_hit, type_max))?;
        }
        Ok(())
    }

    fn avoidance(&self, ctx: &mut StageCtx<'_>, db: Db, cap: f64) -> Result<(), CalcError> {
        let mut specific = false;
        for (kind, names) in self.names.iter() {
            let avoid = slice::from_ref(&names.avoid);
            let chance = lua::min(db.sum_names(ctx, ModKind::Base, avoid)?, cap);
            ctx.set_stat(db.actor, type_stats(kind).avoid, chance)?;
            specific |= chance > 0.0;
        }
        ctx.set_flag(db.actor, OutStat::SpecificTypeAvoidance, specific)?;
        for (name, stat) in [
            ("AvoidProjectilesChance", OutStat::AvoidProjectilesChance),
            (
                "AvoidAllDamageFromHitsChance",
                OutStat::AvoidAllDamageFromHitsChance,
            ),
        ] {
            let chance = lua::min(db.sum(ctx, ModKind::Base, name)?, cap);
            ctx.set_stat(db.actor, stat, chance)?;
        }
        let impale = if db.flag(ctx, "ImpaleImmune")? {
            100.0
        } else {
            lua::min(db.sum(ctx, ModKind::Base, "AvoidImpale")?, 100.0)
        };
        ctx.set_stat(db.actor, OutStat::ImpaleAvoidChance, impale)?;
        let reduction = db.sum(ctx, ModKind::Base, "ReduceCritExtraDamage")?;
        ctx.set_stat(
            db.actor,
            OutStat::CritExtraDamageReduction,
            lua::min(reduction, 100.0),
        )
    }
}

fn recovery(ctx: &mut StageCtx<'_>, db: Db) -> Result<(), CalcError> {
    let life = [
        ("LifeOnBlock", OutStat::LifeOnBlock),
        ("LifeOnSuppress", OutStat::LifeOnSuppress),
    ];
    let leech_only = db.flag(ctx, "CannotRecoverLifeOutsideLeech")?;
    for (name, stat) in life {
        let value = if leech_only {
            0.0
        } else {
            db.sum(ctx, ModKind::Base, name)?
        };
        ctx.set_stat(db.actor, stat, value)?;
    }
    for (name, stat) in RECOVERY {
        let value = db.sum(ctx, ModKind::Base, name)?;
        ctx.set_stat(db.actor, stat, value)?;
    }
    Ok(())
}
