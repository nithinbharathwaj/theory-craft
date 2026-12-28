// Behaviour reference: CalcDefence.lua calcs.buildDefenceEstimations § chance to not be hit
// (lines 2201-2228); CalcPerform.lua calcs.perform § exposure (lines 3705-3738) @ 868135ae

use tc_core::model::ModKind;

use super::db::{Db, Enemy};
use crate::{
    CalcError, DiagnosticKind, InvocationId, OutFamily, OutStat, Stage, StageCtx, StageId,
};

const ID: StageId = StageId::new("defence.damage_taken");

const EXPOSURES: [&str; 3] = ["FireExposure", "ColdExposure", "LightningExposure"];

/// The damage taken stage of one calculation.
#[derive(Clone, Copy, Debug, Default)]
pub struct DamageTaken;

impl DamageTaken {
    /// The stage.
    #[must_use]
    pub const fn new() -> Self {
        Self
    }
}

impl Stage for DamageTaken {
    fn id(&self) -> StageId {
        ID
    }

    fn writes(&self) -> &'static [OutFamily] {
        &[OutFamily::DamageTaken]
    }

    fn run(&self, ctx: &mut StageCtx<'_>, invocation: &InvocationId) -> Result<(), CalcError> {
        let db = Db::of(ctx, invocation)?;
        let enemy = Enemy::of(ctx, db)?;
        report_exposure(ctx, enemy)?;
        not_hit_chances(ctx, db)?;
        Ok(())
    }
}

fn report_exposure(ctx: &mut StageCtx<'_>, enemy: Enemy) -> Result<(), CalcError> {
    for name in EXPOSURES {
        if enemy.has_mod(ctx, ModKind::Base, name)? {
            let mechanic = "perform.exposure";
            return ctx.diagnose(DiagnosticKind::Unsupported { mechanic });
        }
    }
    Ok(())
}

fn not_hit_chances(ctx: &mut StageCtx<'_>, db: Db) -> Result<f64, CalcError> {
    let value = |stat| db.written(ctx, stat);
    let [melee, projectile, spell, spell_projectile] = [
        OutStat::MeleeEvadeChance,
        OutStat::ProjectileEvadeChance,
        OutStat::SpellEvadeChance,
        OutStat::SpellProjectileEvadeChance,
    ]
    .map(value);
    let (melee, projectile, spell, spell_projectile) =
        (melee?, projectile?, spell?, spell_projectile?);
    let attack_dodge = value(OutStat::EffectiveAttackDodgeChance)?;
    let spell_dodge = value(OutStat::EffectiveSpellDodgeChance)?;
    let avoid_all = value(OutStat::AvoidAllDamageFromHitsChance)?;
    let specific = ctx
        .state()
        .stats(db.actor)?
        .flag(OutStat::SpecificTypeAvoidance);
    let avoid_projectiles = if specific == Some(true) {
        0.0
    } else {
        value(OutStat::AvoidProjectilesChance)?
    };
    let not_hit = |chances: &[f64]| {
        let hit = chances
            .iter()
            .fold(1.0, |hit, chance| hit * (1.0 - chance / 100.0));
        100.0 - hit * 100.0
    };
    let chances = [
        not_hit(&[melee, attack_dodge, avoid_all]),
        not_hit(&[projectile, attack_dodge, avoid_all, avoid_projectiles]),
        not_hit(&[spell, spell_dodge, avoid_all]),
        not_hit(&[spell_projectile, spell_dodge, avoid_all, avoid_projectiles]),
    ];
    let [
        melee_not_hit,
        projectile_not_hit,
        spell_not_hit,
        spell_projectile_not_hit,
    ] = chances;
    let average =
        (melee_not_hit + projectile_not_hit + spell_not_hit + spell_projectile_not_hit) / 4.0;
    let average_evade = (melee + projectile + spell_not_hit + spell_projectile_not_hit) / 4.0;
    let written = [
        (OutStat::MeleeNotHitChance, melee_not_hit),
        (OutStat::ProjectileNotHitChance, projectile_not_hit),
        (OutStat::SpellNotHitChance, spell_not_hit),
        (
            OutStat::SpellProjectileNotHitChance,
            spell_projectile_not_hit,
        ),
        (OutStat::UntypedNotHitChance, not_hit(&[avoid_all])),
        (OutStat::AverageNotHitChance, average),
        (OutStat::AverageEvadeChance, average_evade),
        (OutStat::ConfiguredNotHitChance, average),
        (OutStat::ConfiguredEvadeChance, average_evade),
    ];
    for (stat, value) in written {
        ctx.set_stat(db.actor, stat, value)?;
    }
    Ok(average_evade)
}
