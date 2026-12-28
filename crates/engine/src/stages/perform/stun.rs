// Behaviour reference: CalcDefence.lua calcs.buildDefenceEstimations § stun (lines 2711-2827)
// @ 868135ae

use std::slice;

use tc_core::calc::pob_math::lua;
use tc_core::model::{ModKind, ModName};
use tc_data::GameData;

use super::db::Db;
use super::unmodelled;
use crate::stages::setup::tables::Tables;
use crate::{CalcError, InvocationId, OutFamily, OutStat, Stage, StageCtx, StageId};

const ID: StageId = StageId::new("defence.stun");

const READS: [&str; 16] = [
    "StunThresholdBasedOnEnergyShieldInsteadOfLife",
    "StunThresholdEnergyShieldPercent",
    "StunThresholdBasedOnManaInsteadOfLife",
    "StunThresholdManaPercent",
    "ChaosInoculation",
    "AddESToStunThreshold",
    "ESToStunThresholdPercent",
    "StunThreshold",
    "StunImmune",
    "AvoidStun",
    "EnergyShieldProtectsMana",
    "StunDuration",
    "StunRecovery",
    "BlockRecovery",
    "AvoidInterruptStun",
    "Life",
];

/// The stun stage of one calculation.
#[derive(Debug)]
pub struct Stun<'d> {
    tables: Tables<'d>,
    recovery: [ModName; 2],
}

impl<'d> Stun<'d> {
    /// The stage, reading the game data's tables.
    #[must_use]
    pub fn new(data: &'d GameData) -> Self {
        Self {
            tables: Tables::new(data),
            recovery: [
                ModName::from_pob("StunRecovery"),
                ModName::from_pob("BlockRecovery"),
            ],
        }
    }
}

impl Stage for Stun<'_> {
    fn id(&self) -> StageId {
        ID
    }

    fn writes(&self) -> &'static [OutFamily] {
        &[OutFamily::Stun]
    }

    fn run(&self, ctx: &mut StageCtx<'_>, invocation: &InvocationId) -> Result<(), CalcError> {
        let db = Db::of(ctx, invocation)?;
        unmodelled::report_reads(ctx, db, &READS)?;
        let base = threshold_base(ctx, db)? + added_from_pools(ctx, db)?;
        let scaler = db.scaler(ctx, "StunThreshold")?;
        let flat = db.sum(ctx, ModKind::Base, "StunThreshold")?;
        let threshold = scaler.apply_left_to_right(base + flat);
        ctx.set_stat(db.actor, OutStat::StunThreshold, threshold)?;
        let not_avoided = not_avoided(ctx, db)?;
        ctx.set_stat(db.actor, OutStat::StunAvoidChance, 100.0 - not_avoided)?;
        self.durations(ctx, db, 100.0 - not_avoided)?;
        let interrupt = lua::min(db.sum(ctx, ModKind::Base, "AvoidInterruptStun")?, 100.0);
        ctx.set_stat(db.actor, OutStat::InterruptStunAvoidChance, interrupt)?;
        let chance = self.self_stun_chance(ctx, db, threshold)?;
        ctx.set_stat(
            db.actor,
            OutStat::SelfStunChance,
            chance * not_avoided / 100.0,
        )
    }
}

impl Stun<'_> {
    fn durations(&self, ctx: &mut StageCtx<'_>, db: Db, avoid: f64) -> Result<(), CalcError> {
        let (stun, block) = if avoid >= 100.0 {
            (0.0, 0.0)
        } else {
            let duration = 1.0 + db.sum(ctx, ModKind::Inc, "StunDuration")? / 100.0;
            let base = self.tables.constant("misc", "StunBaseDuration")? * duration;
            let tick = self.tables.constant("misc", "ServerTickRate")?;
            let [stun_recovery, _] = &self.recovery;
            let stun = db.sum_names(ctx, ModKind::Inc, slice::from_ref(stun_recovery))?;
            let both = db.sum_names(ctx, ModKind::Inc, &self.recovery)?;
            let ticks = |recovery: f64| lua::ceil(base / (1.0 + recovery / 100.0) * tick) / tick;
            (ticks(stun), ticks(both))
        };
        ctx.set_stat(db.actor, OutStat::StunDuration, stun)?;
        ctx.set_stat(db.actor, OutStat::BlockDuration, block)
    }

    fn self_stun_chance(
        &self,
        ctx: &mut StageCtx<'_>,
        db: Db,
        threshold: f64,
    ) -> Result<f64, CalcError> {
        let total = db.written(ctx, OutStat::TotalTakenHit)?;
        let physical = db.written(ctx, OutStat::PhysicalTakenHit)?;
        let damage =
            (total + physical * 0.25) * self.tables.constant("misc", "PhysicalStunMult")?;
        let multiplier = self.tables.constant("misc", "StunBaseMult")?;
        let chance = lua::min(multiplier * damage / threshold, 100.0);
        let minimum = self.tables.constant("misc", "MinStunChanceNeeded")?;
        Ok(if stuns(chance, minimum) { chance } else { 0.0 })
    }
}

fn threshold_base(ctx: &mut StageCtx<'_>, db: Db) -> Result<f64, CalcError> {
    if db.flag(ctx, "StunThresholdBasedOnEnergyShieldInsteadOfLife")? {
        let percent = db.sum(ctx, ModKind::Base, "StunThresholdEnergyShieldPercent")?;
        Ok(db.written(ctx, OutStat::EnergyShield)? * percent / 100.0)
    } else if db.flag(ctx, "StunThresholdBasedOnManaInsteadOfLife")? {
        let percent = db.sum(ctx, ModKind::Base, "StunThresholdManaPercent")?;
        Ok(db.written(ctx, OutStat::Mana)? * percent / 100.0)
    } else if db.flag(ctx, "ChaosInoculation")? {
        db.sum(ctx, ModKind::Base, "Life")
    } else {
        db.written(ctx, OutStat::Life)
    }
}

fn added_from_pools(ctx: &mut StageCtx<'_>, db: Db) -> Result<f64, CalcError> {
    if db.flag(ctx, "AddESToStunThreshold")? {
        let percent = db.sum(ctx, ModKind::Base, "ESToStunThresholdPercent")?;
        Ok(db.written(ctx, OutStat::EnergyShield)? * percent / 100.0)
    } else {
        Ok(0.0)
    }
}

fn stuns(chance: f64, minimum: f64) -> bool {
    chance > minimum
}

fn not_avoided(ctx: &mut StageCtx<'_>, db: Db) -> Result<f64, CalcError> {
    let mut chance = if db.flag(ctx, "StunImmune")? {
        0.0
    } else {
        100.0 - lua::min(db.sum(ctx, ModKind::Base, "AvoidStun")?, 100.0)
    };
    let energy_shield = db.written(ctx, OutStat::EnergyShield)?;
    if energy_shield > db.written(ctx, OutStat::TotalTakenHit)?
        && !db.flag(ctx, "EnergyShieldProtectsMana")?
    {
        chance *= 0.5;
    }
    Ok(chance)
}
