//! Action and movement speed, `defence.speed`: the actor's `ActionSpeedMod`, `MovementSpeedMod`
//! and `EffectiveMovementSpeedMod`, which offence reads.

// Behaviour reference: CalcPerform.lua calcs.actionSpeedMod (lines 1231-1253); CalcDefence.lua
// calcs.defence § Action Speed (line 801), § Miscellaneous: move speed (lines 1892-1897)
// @ 868135ae

use tc_core::calc::pob_math::helpers::round_to;
use tc_core::calc::pob_math::lua;
use tc_core::model::{ModKind, ModName};
use tc_data::GameData;
use tc_moddb::QueryCfg;

use super::db::Db;
use super::unmodelled;
use crate::stages::setup::tables::Tables;
use crate::{
    CalcError, DiagnosticKind, InvocationId, OutFamily, OutStat, Stage, StageCtx, StageId,
};

/// The stage's id, which `checkpoint_map.toml` names.
const ID: StageId = StageId::new("defence.speed");

/// Every mod name the stage reads, which [`unmodelled::report_reads`] checks.
const READS: [&str; 8] = [
    "MinimumActionSpeed",
    "MaximumActionSpeedReduction",
    "UnaffectedBySlows",
    "ActionSpeed",
    "TemporalChainsActionSpeed",
    "MovementSpeed",
    "MovementSpeedEqualHighestLinkedPlayers",
    "MovementSpeedCannotBeBelowBase",
];

/// The action and movement speed stage of one calculation.
#[derive(Clone, Copy, Debug)]
pub struct SpeedMods<'d> {
    tables: Tables<'d>,
}

impl<'d> SpeedMods<'d> {
    /// The stage, reading the temporal chains cap from `data`.
    #[must_use]
    pub fn new(data: &'d GameData) -> Self {
        Self {
            tables: Tables::new(data),
        }
    }

    /// `calcs.actionSpeedMod(actor)`.
    fn action_speed(&self, ctx: &mut StageCtx<'_>, db: Db) -> Result<f64, CalcError> {
        let minimum = db.max(ctx, "MinimumActionSpeed")?.unwrap_or(0.0);
        let max_reduction = db.max(ctx, "MaximumActionSpeedReduction")?;
        let (action, chains) = if db.flag(ctx, "UnaffectedBySlows")? {
            (
                sum_positive(ctx, db, "ActionSpeed")?,
                sum_positive(ctx, db, "TemporalChainsActionSpeed")?,
            )
        } else {
            (
                db.sum(ctx, ModKind::Inc, "ActionSpeed")?,
                db.sum(ctx, ModKind::Inc, "TemporalChainsActionSpeed")?,
            )
        };
        let cap = self.tables.constant("misc", "TemporalChainsEffectCap")?;
        let speed = 1.0 + (lua::max(-cap, chains) + action) / 100.0;
        let speed = lua::max(minimum / 100.0, speed);
        Ok(max_reduction.map_or(speed, |reduction| {
            lua::min((100.0 - reduction) / 100.0, speed)
        }))
    }
}

/// `modDB:SumPositiveValues("INC", nil, name)`.
fn sum_positive(ctx: &mut StageCtx<'_>, db: Db, name: &str) -> Result<f64, CalcError> {
    let name = ModName::from_pob(name);
    let cfg = QueryCfg::default();
    let store = ctx.state().mod_db(db.actor)?;
    ctx.query(|world, budget| world.sum_positive(store, ModKind::Inc, &cfg, &name, budget))
}

/// `MovementSpeedMod`: the override, else `(1 + BASE) × calcLib.mod`, rounded to 3 places, at
/// least 1 with `MovementSpeedCannotBeBelowBase`.
fn movement_speed(ctx: &mut StageCtx<'_>, db: Db) -> Result<f64, CalcError> {
    if let Some(speed) = db.override_number(ctx, "MovementSpeed")? {
        return Ok(speed);
    }
    if db.flag(ctx, "MovementSpeedEqualHighestLinkedPlayers")? {
        ctx.diagnose(DiagnosticKind::Unsupported { mechanic: "party" })?;
    }
    let base = db.sum(ctx, ModKind::Base, "MovementSpeed")?;
    let factor = db.scaler(ctx, "MovementSpeed")?.factor();
    let speed = round_to((1.0 + base) * factor, 3.0);
    if db.flag(ctx, "MovementSpeedCannotBeBelowBase")? {
        return Ok(lua::max(speed, 1.0));
    }
    Ok(speed)
}

impl Stage for SpeedMods<'_> {
    fn id(&self) -> StageId {
        ID
    }

    fn writes(&self) -> &'static [OutFamily] {
        &[OutFamily::SpeedMods]
    }

    fn run(&self, ctx: &mut StageCtx<'_>, invocation: &InvocationId) -> Result<(), CalcError> {
        let db = Db::of(ctx, invocation)?;
        unmodelled::report_reads(ctx, db, &READS)?;
        let action = self.action_speed(ctx, db)?;
        ctx.set_stat(db.actor, OutStat::ActionSpeedMod, action)?;
        let movement = movement_speed(ctx, db)?;
        ctx.set_stat(db.actor, OutStat::MovementSpeedMod, movement)?;
        let effective = round_to(movement * action, 3.0);
        ctx.set_stat(db.actor, OutStat::EffectiveMovementSpeedMod, effective)
    }
}
