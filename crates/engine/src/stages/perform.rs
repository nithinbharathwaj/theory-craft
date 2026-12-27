//! The `perform` part of the M1 schedule: the attribute, pool, armour-item, resistance, block
//! and base-defence stages for the player, then the `AfterDefence` checkpoint (docs/design/notes/0002-engine-core.md
//! §9).

// Behaviour reference: CalcPerform.lua calcs.perform § doActorAttribsConditions (line 1863),
// calcs.defence (line 3451); CalcSetup.lua calcs.initEnv § the default main skill
// (lines 2483-2494) @ 0ed218c5

mod armour_items;
mod attributes;
mod base_defences;
mod block;
mod charms;
mod db;
mod pools;
mod resistances;
mod unmodelled;

use std::fmt;

use tc_core::budget::RequestBudget;

use crate::{ActorRef, CalcError, CheckpointId, Schedule, Scope, SkillRef, Stage};

pub use self::armour_items::ArmourItems;
pub use self::attributes::Attributes;
pub use self::base_defences::BaseDefences;
pub use self::block::Block;
pub use self::pools::Pools;
pub use self::resistances::Resistances;

/// The checkpoint after the defence stages, per actor: PoB's `calcs.defence` exit.
pub const AFTER_DEFENCE: CheckpointId = CheckpointId::new("AfterDefence");

/// The granted effect id of the skill PoB makes main when the build has none: the unarmed
/// attack. Perform-level instances carry the main skill's id.
pub const DEFAULT_MAIN_SKILL: &str = "MeleeUnarmedPlayer";

/// The stages of the M1 `perform` steps, in the order they run.
///
/// The order, the scopes and the checkpoint are fixed here, and `checkpoint_map.toml` maps the
/// checkpoint; each stage fills its slot.
#[derive(Clone, Copy)]
pub struct PerformStages<'s> {
    /// Attributes and the conditions derived from them (`perform.attributes`).
    pub attributes: &'s dyn Stage,
    /// Life, mana and spirit (`defence.pools`).
    pub pools: &'s dyn Stage,
    /// How much of each defence the armour items have (`defence.armour_items`).
    pub armour_items: &'s dyn Stage,
    /// Resistances (`defence.resists`).
    pub resistances: &'s dyn Stage,
    /// Block chances (`defence.block`).
    pub block: &'s dyn Stage,
    /// Armour, evasion, energy shield and ward (`defence.base_defences`).
    pub base_defences: &'s dyn Stage,
}

impl<'s> PerformStages<'s> {
    /// Appends the steps to the open pass of `schedule`: each stage for the player, inside a
    /// perform call whose main skill is `main`, then [`AFTER_DEFENCE`] for the player.
    ///
    /// # Errors
    ///
    /// [`ScheduleProblem::RunOutsidePass`](crate::ScheduleProblem::RunOutsidePass) when no pass
    /// is open; [`CalcError::BudgetExceeded`].
    pub fn push(
        &self,
        schedule: &mut Schedule<'s>,
        main: &SkillRef,
        budget: &mut RequestBudget,
    ) -> Result<(), CalcError> {
        let scope = Scope::in_perform(ActorRef::Player, main.clone());
        for stage in self.in_order() {
            schedule.invoke(stage, scope.clone(), budget)?;
        }
        schedule.checkpoint(AFTER_DEFENCE, scope, budget)
    }

    fn in_order(&self) -> [&'s dyn Stage; 6] {
        [
            self.attributes,
            self.pools,
            self.armour_items,
            self.resistances,
            self.block,
            self.base_defences,
        ]
    }
}

impl fmt::Debug for PerformStages<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let ids = self.in_order().map(|stage| stage.id());
        f.debug_tuple("PerformStages").field(&ids).finish()
    }
}
