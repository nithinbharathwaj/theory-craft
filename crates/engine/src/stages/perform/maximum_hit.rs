// Behaviour reference: CalcDefence.lua calcs.buildDefenceEstimations § maximum hit taken
// (lines 3608-3833), § effective health pool vs dots (lines 3835-3845) @ 868135ae

use std::slice;

use tc_core::calc::damage::{DamageType, DamageTypeMap};
use tc_core::calc::hit_pools::Defender;
use tc_core::calc::max_hit::{Constants, Hit, Taker};
use tc_core::calc::pob_math::lua;
use tc_core::model::ModName;
use tc_data::GameData;

use super::db::Db;
use super::defender::{self, ALLIES};
use super::ehp_pools::behind;
use super::hits_to_die::whole;
use super::shift::ShiftNames;
use super::{taken_from_hit, unmodelled};
use crate::stages::setup::tables::Tables;
use crate::{CalcError, InvocationId, OutFamily, OutStat, Stage, StageCtx, StageId};

const ID: StageId = StageId::new("defence.maximum_hit");

const PASSES: &str = "maxHitSmoothingPasses";

const READS: [&str; 1] = ["WardBypass"];

#[derive(Clone, Copy)]
struct TypeStats {
    hit_pool: OutStat,
    enemy_damage_mult: OutStat,
    maximum: OutStat,
}

const fn type_stats(kind: DamageType) -> TypeStats {
    match kind {
        DamageType::Physical => TypeStats {
            hit_pool: OutStat::PhysicalTotalHitPool,
            enemy_damage_mult: OutStat::PhysicalEnemyDamageMult,
            maximum: OutStat::PhysicalMaximumHitTaken,
        },
        DamageType::Lightning => TypeStats {
            hit_pool: OutStat::LightningTotalHitPool,
            enemy_damage_mult: OutStat::LightningEnemyDamageMult,
            maximum: OutStat::LightningMaximumHitTaken,
        },
        DamageType::Cold => TypeStats {
            hit_pool: OutStat::ColdTotalHitPool,
            enemy_damage_mult: OutStat::ColdEnemyDamageMult,
            maximum: OutStat::ColdMaximumHitTaken,
        },
        DamageType::Fire => TypeStats {
            hit_pool: OutStat::FireTotalHitPool,
            enemy_damage_mult: OutStat::FireEnemyDamageMult,
            maximum: OutStat::FireMaximumHitTaken,
        },
        DamageType::Chaos => TypeStats {
            hit_pool: OutStat::ChaosTotalHitPool,
            enemy_damage_mult: OutStat::ChaosEnemyDamageMult,
            maximum: OutStat::ChaosMaximumHitTaken,
        },
    }
}

const DOT: [[OutStat; 3]; 5] = [
    [
        OutStat::PhysicalTotalPool,
        OutStat::PhysicalTakenDotMult,
        OutStat::PhysicalDotEHP,
    ],
    [
        OutStat::LightningTotalPool,
        OutStat::LightningTakenDotMult,
        OutStat::LightningDotEHP,
    ],
    [
        OutStat::ColdTotalPool,
        OutStat::ColdTakenDotMult,
        OutStat::ColdDotEHP,
    ],
    [
        OutStat::FireTotalPool,
        OutStat::FireTakenDotMult,
        OutStat::FireDotEHP,
    ],
    [
        OutStat::ChaosTotalPool,
        OutStat::ChaosTakenDotMult,
        OutStat::ChaosDotEHP,
    ],
];

/// The maximum hit stage of one calculation.
#[derive(Debug)]
pub struct MaximumHit<'d> {
    tables: Tables<'d>,
    shifts: ShiftNames,
    ignore: DamageTypeMap<[ModName; 2]>,
}

impl<'d> MaximumHit<'d> {
    /// The stage, reading the game data's tables.
    #[must_use]
    pub fn new(data: &'d GameData) -> Self {
        Self {
            tables: Tables::new(data),
            shifts: ShiftNames::new(),
            ignore: DamageTypeMap::from_fn(|kind| {
                let name = kind.name();
                [
                    ModName::from_pob(&format!("SelfIgnoreBase{name}DamageReduction")),
                    ModName::from_pob(&format!("SelfIgnore{name}DamageReduction")),
                ]
            }),
        }
    }

    fn constants(&self, ctx: &StageCtx<'_>, db: Db) -> Result<Constants, CalcError> {
        Ok(Constants {
            armour_ratio: self.tables.constant("misc", "ArmourRatio")?,
            smoothing_passes: self.tables.constant("misc", PASSES)?,
            arctic_mitigation: db.written(ctx, OutStat::VaalArcticArmourMitigation)?,
        })
    }

    fn takers(&self, ctx: &mut StageCtx<'_>, db: Db) -> Result<DamageTypeMap<Taker>, CalcError> {
        let mut takers = DamageTypeMap::default();
        for kind in DamageType::ALL {
            let stats = taken_from_hit::type_stats(kind);
            let [ignore_base, ignore] = &self.ignore[kind];
            let base_reduction = if db.flag_names(ctx, slice::from_ref(ignore_base))? {
                0.0
            } else {
                db.written(ctx, stats.reduction_when_hit)?
            };
            let overwhelm = if db.flag_names(ctx, slice::from_ref(ignore))? {
                0.0
            } else {
                db.written(ctx, stats.overwhelm)?
            };
            takers[kind] = Taker {
                hit_pool: db.written(ctx, type_stats(kind).hit_pool)?,
                flat: db.written(ctx, stats.flat)?,
                taken_multi: db.written(ctx, stats.after_reduction)?,
                armour: db.written(ctx, stats.armour)?,
                resist_multi: db.written(ctx, stats.resist_mult)?,
                reduction: db.written(ctx, stats.total_reduction)?,
                base_reduction,
                overwhelm,
            };
        }
        Ok(takers)
    }
}

impl Stage for MaximumHit<'_> {
    fn id(&self) -> StageId {
        ID
    }

    fn writes(&self) -> &'static [OutFamily] {
        &[OutFamily::MaximumHit, OutFamily::EhpPools]
    }

    fn run(&self, ctx: &mut StageCtx<'_>, invocation: &InvocationId) -> Result<(), CalcError> {
        let db = Db::of(ctx, invocation)?;
        unmodelled::report_reads(ctx, db, &READS)?;
        let constants = self.constants(ctx, db)?;
        let passes = whole(constants.smoothing_passes).ok_or(CalcError::MissingData {
            table: "misc",
            key: PASSES,
        })?;
        let types = DamageType::ALL.len();
        ctx.charge_iter(types * usize::from(passes) * types)?;
        let defender = defender::read(ctx, db)?;
        for kind in DamageType::ALL {
            let pool = total_hit_pool(ctx, db, &defender, kind)?;
            ctx.set_stat(db.actor, type_stats(kind).hit_pool, pool)?;
        }
        let takers = self.takers(ctx, db)?;
        let shifts = self.shifts.read(ctx, db)?;
        let (mut minimum, mut second) = (f64::INFINITY, f64::INFINITY);
        for kind in DamageType::ALL {
            let stats = type_stats(kind);
            let hit = Hit {
                shares: DamageTypeMap::from_fn(|to| shifts.share(kind, to)),
                takers: &takers,
                max_reduction: db.written(ctx, taken_from_hit::type_stats(kind).max)?,
                enemy_damage_mult: db.written(ctx, stats.enemy_damage_mult)?,
            };
            let maximum = hit.maximum(&defender, constants);
            ctx.set_stat(db.actor, stats.maximum, maximum)?;
            if maximum < minimum {
                (second, minimum) = (minimum, maximum);
            } else if maximum < second {
                second = maximum;
            }
        }
        ctx.set_stat(db.actor, OutStat::SecondMinimalMaximumHitTaken, second)?;
        for [pool, multi, ehp] in DOT {
            let value = db.written(ctx, pool)? / db.written(ctx, multi)?;
            ctx.set_stat(db.actor, ehp, value)?;
        }
        Ok(())
    }
}

fn total_hit_pool(
    ctx: &StageCtx<'_>,
    db: Db,
    defender: &Defender,
    kind: DamageType,
) -> Result<f64, CalcError> {
    let stats = type_stats(kind);
    let mut pool = db.written(ctx, stats.hit_pool)?;
    if defender.ward_applies {
        pool += defender.ward;
    }
    let aegis = defender.aegis[kind];
    let elemental = if kind.is_elemental() {
        aegis + defender.shared_elemental_aegis
    } else {
        0.0
    };
    pool += lua::max(lua::max(aegis, defender.shared_aegis), elemental);
    let guard = defender.shared_guard;
    if guard.rate >= 100.0 {
        pool += guard.absorb;
    } else if guard.rate > 0.0 {
        pool = protected_by(pool, guard.absorb, guard.rate);
    }
    let stats = ctx.state().stats(db.actor)?;
    for (life_stat, share) in ALLIES {
        let Some(life) = stats.get(life_stat).filter(|life| *life > 0.0) else {
            continue;
        };
        let share = stats.get(share).unwrap_or(0.0);
        pool = if life_stat == OutStat::TotalCompanionLife && share >= 100.0 {
            pool + life
        } else {
            protected_by(pool, life, share)
        };
    }
    Ok(pool)
}

fn protected_by(pool: f64, ahead: f64, share: f64) -> f64 {
    let kept = 1.0 - share / 100.0;
    behind(pool, ahead / (share / 100.0) * kept, kept)
}
