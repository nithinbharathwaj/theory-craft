//! The `perform` part of the schedule: the attribute, charge, misc buff, pool, armour-item,
//! resistance, block, base-defence, hit avoidance, mitigation and speed stages for the player,
//! then the `AfterDefence` checkpoint (design notes 0002 §9 and 0021).

// Behaviour reference: CalcPerform.lua calcs.perform § doActorAttribsConditions (line 1863),
// calcs.defence (line 3451); CalcSetup.lua calcs.initEnv § the default main skill
// (lines 2483-2494) @ 0ed218c5; CalcPerform.lua calcs.perform § skipEHP (line 3808) @ 60e8e7c4

mod armour_items;
mod attributes;
mod base_defences;
mod block;
mod charges;
mod charms;
mod damage_taken;
mod db;
mod defender;
mod ehp_pools;
mod enemy_modifiers;
mod hit_avoidance;
mod hits_to_die;
mod keystones;
mod maximum_hit;
mod misc;
mod mitigation;
mod pools;
mod resistances;
mod shift;
mod speed;
mod start;
mod stun;
mod taken_from_hit;
pub(in crate::stages) mod unmodelled;
mod warcry;

use std::fmt;

use tc_core::budget::RequestBudget;

use tc_core::model::{Modifier, Source};

use crate::explain::TermNames;
use crate::{ActorRef, CalcError, CheckpointId, Schedule, Scope, SkillRef, Stage};

pub use self::armour_items::ArmourItems;
pub use self::attributes::Attributes;
pub use self::base_defences::BaseDefences;
pub use self::block::Block;
pub use self::charges::Charges;
pub use self::damage_taken::DamageTaken;
pub use self::ehp_pools::EhpPools;
pub use self::hit_avoidance::HitAvoidance;
pub use self::hits_to_die::HitsToDie;
pub use self::keystones::{KeystoneMerge, Keystones};
pub use self::maximum_hit::MaximumHit;
pub use self::misc::MiscBuffs;
pub use self::mitigation::Mitigation;
pub use self::pools::Pools;
pub use self::resistances::Resistances;
pub use self::speed::SpeedMods;
pub use self::stun::Stun;

use self::start::PerformStart;
pub use self::taken_from_hit::TakenFromHit;

/// The mod names a perform stage reads for output stat `stat`, by the term of the stat's formula
/// they feed, each list headed by the name whose overrides apply; `None` for a stat no stage
/// explains yet.
pub(crate) fn explained(stat: &str) -> Option<Vec<TermNames>> {
    attributes::explained(stat)
        .or_else(|| pools::explained(stat))
        .or_else(|| resistances::explained(stat))
}

/// Whether a stage added `modifier` after the stage that reads it for an output ran, so the
/// output does not count it: the pool mods of base-defence conversion, which PoB's later pool
/// passes would read (reported as `defence.pool_conversion`).
pub(crate) fn added_after_reading(modifier: &Modifier) -> bool {
    modifier.source.as_ref().map(Source::as_str)
        == Some(base_defences::conversion::POOL_MODS_SOURCE)
}

/// The checkpoint after the defence stages, per actor: PoB's `calcs.defence` exit.
pub const AFTER_DEFENCE: CheckpointId = CheckpointId::new("AfterDefence");

/// The checkpoint after the defence estimations, per actor: PoB's `calcs.buildDefenceEstimations`
/// exit.
pub const AFTER_DEFENCE_ESTIMATIONS: CheckpointId = CheckpointId::new("AfterDefenceEstimations");

/// The granted effect id of the skill PoB makes main when the build has none: the unarmed
/// attack. Perform-level instances carry the main skill's id.
pub const DEFAULT_MAIN_SKILL: &str = "MeleeUnarmedPlayer";

/// The stages of the M1 `perform` steps, in the order they run.
///
/// The order, the scopes and the checkpoint are fixed here, and `checkpoint_map.toml` maps the
/// checkpoint; each stage fills its slot.
#[derive(Clone, Copy)]
pub struct PerformStages<'s> {
    /// The first keystone merge (`perform.keystones`).
    pub keystones: &'s dyn Stage,
    /// Attributes and the conditions derived from them (`perform.attributes`).
    pub attributes: &'s dyn Stage,
    /// The keystone merge after buffs (`perform.keystones_after_buffs`).
    pub keystones_after_buffs: &'s dyn Stage,
    /// Charges (`perform.charges`).
    pub charges: &'s dyn Stage,
    /// Misc buffs and debuffs (`perform.misc_buffs`).
    pub misc_buffs: &'s dyn Stage,
    /// How much of each defence the armour items have (`defence.armour_items`).
    pub armour_items: &'s dyn Stage,
    /// Life, mana and spirit (`defence.pools`).
    pub pools: &'s dyn Stage,
    /// Resistances (`defence.resists`).
    pub resistances: &'s dyn Stage,
    /// Block chances (`defence.block`).
    pub block: &'s dyn Stage,
    /// Armour, evasion, energy shield and ward (`defence.base_defences`).
    pub base_defences: &'s dyn Stage,
    /// Evade and deflect chances, spell suppression and dodge (`defence.hit_avoidance`).
    pub hit_avoidance: &'s dyn Stage,
    /// Damage reduction, recovery on block and damage avoidance (`defence.mitigation`).
    pub mitigation: &'s dyn Stage,
    /// Action and movement speed (`defence.speed`).
    pub speed: &'s dyn Stage,
    /// The defence estimations, after [`AFTER_DEFENCE`].
    pub estimations: EstimationStages<'s>,
}

/// How one perform call runs: PoB's `calcs.perform` arguments.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PerformOptions {
    /// Skips the defence estimations (`skipEHP`), as every pass but the main one does.
    pub skip_ehp: bool,
}

/// The stages of the defence estimations step, in the order they run.
#[derive(Clone, Copy)]
pub struct EstimationStages<'s> {
    /// The enemy's damage, damage taken as another type and the damage taken multipliers
    /// (`defence.damage_taken`).
    pub damage_taken: &'s dyn Stage,
    /// The damage taken from hits per type (`defence.taken_from_hit`).
    pub taken_from_hit: &'s dyn Stage,
    /// The stun threshold, avoidance, durations and chance (`defence.stun`).
    pub stun: &'s dyn Stage,
    /// The pools behind each damage type (`defence.ehp_pools`).
    pub ehp_pools: &'s dyn Stage,
    /// The hits to die, the effective hit pool and the survival time (`defence.hits_to_die`).
    pub hits_to_die: &'s dyn Stage,
    /// The maximum hit of each type and the EHP against damage over time
    /// (`defence.maximum_hit`).
    pub maximum_hit: &'s dyn Stage,
}

impl<'s> EstimationStages<'s> {
    pub(crate) fn in_order(&self) -> [&'s dyn Stage; 6] {
        [
            self.damage_taken,
            self.taken_from_hit,
            self.stun,
            self.ehp_pools,
            self.hits_to_die,
            self.maximum_hit,
        ]
    }
}

impl<'s> PerformStages<'s> {
    /// Appends the steps to the open pass of `schedule`: `perform.start` and each stage for the
    /// player, inside a perform call whose main skill is `main`, then [`AFTER_DEFENCE`] for the
    /// player, then, unless `options` skip them, the estimations and
    /// [`AFTER_DEFENCE_ESTIMATIONS`].
    ///
    /// # Errors
    ///
    /// [`ScheduleProblem::RunOutsidePass`](crate::ScheduleProblem::RunOutsidePass) when no pass
    /// is open; [`CalcError::BudgetExceeded`].
    pub fn push(
        &self,
        schedule: &mut Schedule<'s>,
        main: &SkillRef,
        options: PerformOptions,
        budget: &mut RequestBudget,
    ) -> Result<(), CalcError> {
        let scope = Scope::in_perform(ActorRef::Player, main.clone());
        schedule.invoke(&PerformStart, scope.clone(), budget)?;
        for stage in self.in_order() {
            schedule.invoke(stage, scope.clone(), budget)?;
        }
        schedule.checkpoint(AFTER_DEFENCE, scope.clone(), budget)?;
        if options.skip_ehp {
            return Ok(());
        }
        for stage in self.estimations.in_order() {
            schedule.invoke(stage, scope.clone(), budget)?;
        }
        schedule.checkpoint(AFTER_DEFENCE_ESTIMATIONS, scope, budget)
    }

    pub(crate) fn in_order(&self) -> [&'s dyn Stage; 13] {
        [
            self.keystones,
            self.attributes,
            self.keystones_after_buffs,
            self.charges,
            self.misc_buffs,
            self.armour_items,
            self.pools,
            self.resistances,
            self.block,
            self.base_defences,
            self.hit_avoidance,
            self.mitigation,
            self.speed,
        ]
    }
}

impl fmt::Debug for PerformStages<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let ids = self.in_order().map(|stage| stage.id());
        let estimations = self.estimations.in_order().map(|stage| stage.id());
        f.debug_tuple("PerformStages")
            .field(&ids)
            .field(&estimations)
            .finish()
    }
}
