// Behaviour reference: CalcDefence.lua calcs.buildDefenceEstimations § number of damaging hits
// to die, mitigated hits, total hits, effective hit pool and survival time (lines 3214-3412),
// § petrified blood degen and net recovery (lines 3503-3558) @ 868135ae

use tc_core::calc::damage::{DamageType, DamageTypeMap};
use tc_core::calc::hit_pools::{Defender, Gain, Incoming, Limits, Survival};
use tc_core::calc::pob_math::lua;
use tc_core::model::ModKind;
use tc_data::GameData;

use super::db::Db;
use super::{defender, unmodelled};
use crate::stages::setup::tables::Tables;
use crate::{
    CalcError, DiagnosticKind, InvocationId, OutFamily, OutStat, Stage, StageCtx, StageId,
};

const ID: StageId = StageId::new("defence.hits_to_die");

const ITERATIONS: &str = "ehpCalcMaxIterationsToCalc";

const READS: [&str; 6] = [
    "WardBypass",
    "LifeLossBelowHalfPrevented",
    "EternalLife",
    "ChaosNotDoubleESDamage",
    "LifeLossLost",
    "LifeLossBelowHalfLost",
];

const RECOUPED: [&str; 3] = ["Life", "Mana", "EnergyShield"];

const RUNS: usize = 2;

#[derive(Clone, Copy)]
struct TypeStats {
    hit: OutStat,
    avoid: OutStat,
}

const fn type_stats(kind: DamageType) -> TypeStats {
    match kind {
        DamageType::Physical => TypeStats {
            hit: OutStat::PhysicalTakenHit,
            avoid: OutStat::AvoidPhysicalDamageChance,
        },
        DamageType::Lightning => TypeStats {
            hit: OutStat::LightningTakenHit,
            avoid: OutStat::AvoidLightningDamageChance,
        },
        DamageType::Cold => TypeStats {
            hit: OutStat::ColdTakenHit,
            avoid: OutStat::AvoidColdDamageChance,
        },
        DamageType::Fire => TypeStats {
            hit: OutStat::FireTakenHit,
            avoid: OutStat::AvoidFireDamageChance,
        },
        DamageType::Chaos => TypeStats {
            hit: OutStat::ChaosTakenHit,
            avoid: OutStat::AvoidChaosDamageChance,
        },
    }
}

/// The hits-to-die stage of one calculation.
#[derive(Debug)]
pub struct HitsToDie<'d> {
    tables: Tables<'d>,
    recoup: Box<[Box<str>]>,
}

impl<'d> HitsToDie<'d> {
    /// The stage, reading the game data's tables.
    #[must_use]
    pub fn new(data: &'d GameData) -> Self {
        let typed = RECOUPED.into_iter().flat_map(|pool| {
            let types = DamageType::ALL.into_iter().map(DamageType::name);
            [""].into_iter()
                .chain(types)
                .map(move |t| format!("{t}{pool}Recoup").into())
        });
        let pseudo =
            RECOUPED.map(|pool| format!("PhysicalDamageMitigated{pool}PseudoRecoup").into());
        Self {
            tables: Tables::new(data),
            recoup: typed.chain(pseudo).collect(),
        }
    }

    fn limits(&self) -> Result<Limits, CalcError> {
        Ok(Limits {
            max_damage: self.tables.constant("misc", "ehpCalcMaxDamage")?,
            max_iterations: self.tables.constant("misc", ITERATIONS)?,
            speed_up: self.tables.constant("misc", "ehpCalcSpeedUp")?,
        })
    }

    fn any_recoup(&self, ctx: &mut StageCtx<'_>, db: Db) -> Result<bool, CalcError> {
        let mut any = false;
        for name in &self.recoup {
            any |= db.sum(ctx, ModKind::Base, name)? != 0.0;
        }
        Ok(any)
    }
}

pub(super) fn whole(value: f64) -> Option<u16> {
    if value.fract() != 0.0 || !(0.0..=f64::from(u16::MAX)).contains(&value) {
        return None;
    }
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "value is a whole number in [0, u16::MAX], checked above, so the cast is exact"
    )]
    Some(value as u16)
}

impl Stage for HitsToDie<'_> {
    fn id(&self) -> StageId {
        ID
    }

    fn writes(&self) -> &'static [OutFamily] {
        &[OutFamily::HitsToDie]
    }

    fn run(&self, ctx: &mut StageCtx<'_>, invocation: &InvocationId) -> Result<(), CalcError> {
        let db = Db::of(ctx, invocation)?;
        unmodelled::report_reads(ctx, db, &READS)?;
        let limits = self.limits()?;
        let iterations = whole(limits.max_iterations).ok_or(CalcError::MissingData {
            table: "misc",
            key: ITERATIONS,
        })?;
        ctx.charge_iter(RUNS * usize::from(iterations) * DamageType::ALL.len())?;
        let defender = defender::read(ctx, db)?;
        let prevented = defender.life_loss.prevented_total > 0.0;
        let arctic = (
            db.written(ctx, OutStat::VaalArcticArmourLife)?,
            db.written(ctx, OutStat::VaalArcticArmourMitigation)?,
        );
        let damage = taken_hits(ctx, db)?;
        let incoming = Incoming {
            damage,
            gain: None,
            limit_speedup: prevented,
            arctic_armour: arctic,
        };
        let hits = defender.hits_to_die(&incoming, limits).hits;
        ctx.set_stat(db.actor, OutStat::NumberOfDamagingHits, hits)?;
        let recoup = self.any_recoup(ctx, db)?;
        let mitigated = self.mitigated(ctx, db, &defender, &incoming, hits, recoup)?;
        let not_hit = db.written(ctx, OutStat::ConfiguredNotHitChance)?;
        let total = mitigated / (1.0 - not_hit / 100.0);
        ctx.set_stat(db.actor, OutStat::TotalNumberOfHits, total)?;
        let enemy_damage = db.written(ctx, OutStat::TotalEnemyDamageIn)?;
        ctx.set_stat(db.actor, OutStat::TotalEHP, total * enemy_damage)?;
        let survival = total * db.written(ctx, OutStat::EnemySkillTime)?;
        ctx.set_stat(db.actor, OutStat::EHPSurvivalTime, survival)?;
        if prevented {
            if recoup {
                ctx.diagnose(DiagnosticKind::Unsupported {
                    mechanic: "defence.recoup",
                })?;
            }
            life_loss_degen(ctx, db, survival)?;
        }
        Ok(())
    }
}

fn taken_hits(ctx: &StageCtx<'_>, db: Db) -> Result<DamageTypeMap<f64>, CalcError> {
    let mut damage = DamageTypeMap::default();
    for kind in DamageType::ALL {
        damage[kind] = db.written(ctx, type_stats(kind).hit)?;
    }
    Ok(damage)
}

struct Mitigation {
    damage: DamageTypeMap<f64>,
    chance: f64,
    gain: Gain,
}

fn mitigation(ctx: &StageCtx<'_>, db: Db, avoid_cap: f64) -> Result<Mitigation, CalcError> {
    let block = db.written(ctx, OutStat::EffectiveAverageBlockChance)? / 100.0;
    let block_effect = 1.0 - block * db.written(ctx, OutStat::BlockEffect)? / 100.0;
    let mut gain = Gain {
        life: db.written(ctx, OutStat::LifeOnBlock)? * block,
        mana: db.written(ctx, OutStat::ManaOnBlock)? * block,
        energy_shield: db.written(ctx, OutStat::EnergyShieldOnBlock)? * block,
        ward: db.written(ctx, OutStat::WardOnBlock)? * block,
    };
    gain.energy_shield += db.written(ctx, OutStat::EnergyShieldOnSpellBlock)? / 2.0 * block;
    let mut suppress = db.written(ctx, OutStat::EffectiveSpellSuppressionChance)? / 100.0;
    let on_suppress = (
        db.written(ctx, OutStat::EnergyShieldOnSuppress)?,
        db.written(ctx, OutStat::LifeOnSuppress)?,
    );
    let mut suppression = 1.0;
    if suppress < 1.0 {
        suppress /= 2.0;
        suppression = 1.0 - suppress * db.written(ctx, OutStat::SpellSuppressionEffect)? / 100.0;
    } else {
        suppress = 0.5;
    }
    gain.energy_shield += on_suppress.0 * suppress;
    gain.life += on_suppress.1 * suppress;
    let deflect = db.written(ctx, OutStat::DeflectChance)?;
    let deflection = if deflect < 100.0 {
        1.0 - deflect * db.written(ctx, OutStat::DeflectEffect)? / 10000.0
    } else {
        1.0
    };
    let extra = db.written(ctx, OutStat::AvoidProjectilesChance)? / 2.0;
    let specific = ctx
        .state()
        .stats(db.actor)?
        .flag(OutStat::SpecificTypeAvoidance)
        == Some(true);
    let taken = block_effect * suppression * deflection;
    let mut average = 0.0;
    let mut damage = DamageTypeMap::default();
    for kind in DamageType::ALL {
        let stats = type_stats(kind);
        let avoid = if specific {
            lua::min(db.written(ctx, stats.avoid)? + extra, avoid_cap)
        } else {
            0.0
        };
        average += avoid;
        damage[kind] = db.written(ctx, stats.hit)? * (taken * (1.0 - avoid / 100.0));
    }
    let average = average / 5.0;
    Ok(Mitigation {
        damage,
        chance: 100.0 * (taken * (1.0 - average / 100.0)),
        gain,
    })
}

impl HitsToDie<'_> {
    #[expect(
        clippy::float_cmp,
        reason = "PoB compares the damage chance with 100 exactly"
    )]
    fn mitigated(
        &self,
        ctx: &mut StageCtx<'_>,
        db: Db,
        defender: &Defender,
        unmitigated: &Incoming,
        hits: f64,
        recoup: bool,
    ) -> Result<f64, CalcError> {
        let avoid_cap = self.tables.constant("misc", "AvoidChanceCap")?;
        let mitigation = mitigation(ctx, db, avoid_cap)?;
        let gains = mitigation.gain;
        let any_gain = [gains.life, gains.mana, gains.energy_shield, gains.ward]
            .iter()
            .any(|gain| *gain != 0.0);
        let track_life_loss = defender.life_loss.prevented_total > 0.0;
        let incoming = Incoming {
            damage: mitigation.damage,
            gain: any_gain.then_some(gains),
            limit_speedup: recoup || track_life_loss || any_gain,
            arctic_armour: unmitigated.arctic_armour,
        };
        ctx.set_stat(db.actor, OutStat::ConfiguredDamageChance, mitigation.chance)?;
        let rerun = mitigation.chance != 100.0 || recoup || track_life_loss || any_gain;
        let mitigated = if rerun {
            defender.hits_to_die(&incoming, self.limits()?)
        } else {
            Survival {
                hits,
                life_loss_over_time: (0.0, 0.0),
            }
        };
        if track_life_loss {
            let (above, below) = mitigated.life_loss_over_time;
            ctx.set_stat(db.actor, OutStat::LifeLossLostOverTime, above)?;
            ctx.set_stat(db.actor, OutStat::LifeBelowHalfLossLostOverTime, below)?;
        }
        ctx.set_stat(
            db.actor,
            OutStat::NumberOfMitigatedDamagingHits,
            mitigated.hits,
        )?;
        Ok(mitigated.hits)
    }
}

fn life_loss_degen(ctx: &mut StageCtx<'_>, db: Db, survival: f64) -> Result<(), CalcError> {
    let above = db.written(ctx, OutStat::LifeLossLostOverTime)?;
    let below = db.written(ctx, OutStat::LifeBelowHalfLossLostOverTime)?;
    let lost = db.sum(ctx, ModKind::Base, "LifeLossLost")? / 100.0;
    let below_lost = db.sum(ctx, ModKind::Base, "LifeLossBelowHalfLost")? / 100.0;
    let total = above * lost + below * below_lost;
    let (max, average) = (total / 4.0, total / (survival + 4.0));
    let written = [
        (OutStat::LifeLossLostMax, max),
        (OutStat::LifeLossLostAvg, average),
        (OutStat::NetLifeRecoupAndLossLostOverTimeMax, 0.0 - max),
        (OutStat::NetLifeRecoupAndLossLostOverTimeAvg, 0.0 - average),
    ];
    for (stat, value) in written {
        ctx.set_stat(db.actor, stat, value)?;
    }
    Ok(())
}
