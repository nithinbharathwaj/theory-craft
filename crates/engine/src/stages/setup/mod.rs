//! Setup: the character, config, custom mods and passive tree, in PoB's `initEnv` order (design
//! note 0003).

mod base;
mod character;
mod config;
mod custom_mods;
mod gear;
mod item_list;
pub(in crate::stages) mod new_mod;
mod prune;
mod rebuild;
mod resolve;
mod setups;
mod skills;
pub(crate) mod tables;
pub(in crate::stages) mod tree;
mod variants;
mod walk;

pub use resolve::{AllocatedNode, Notables, Setup, resolve, resolve_with};
pub use setups::{SetupKey, Setups};
pub use skills::{GemInstance, Group, SetupOverride, SkillSetup};

use tc_build::Build;
use tc_core::model::ActorLink;
use tc_core::{ModSource, RequestBudget};
use tc_data::GameData;
use tc_moddb::Precision;

use self::base::{BaseMods, ClassAttributes, Enemy, Level};
use self::character::Character;
use self::config::Config;
use self::custom_mods::CustomMods;
use self::gear::{Gear, Phase};
use self::rebuild::{SkillDataStage, Wipe};
use self::skills::SkillsStage;
use self::tables::Tables;
use self::tree::Tree;
use crate::{
    ActorRef, CalcError, CheckpointId, DbLayer, EnvSetup, PassEnv, PassKind, Schedule, Scope,
    Stage, State,
};

/// The checkpoint after setup, per actor: the ModDb `calcs.perform` starts from.
pub const SETUP_MOD_DB: CheckpointId = CheckpointId::new("SetupModDb");

/// The checkpoint after a rebuild of the Full DPS env, per actor: PoB's `initEnv` exit.
pub const REBUILT_MOD_DB: CheckpointId = CheckpointId::new("RebuiltModDb");

/// A state with the player and the enemy, linked as `initEnv` links them
/// (`CalcSetup.lua:899-912`): each is the other's `enemy`, and both reach the player as `player`.
/// Its stores round as `data`'s precision table says (`data.highPrecisionMods`, design note 0005
/// §2), and its env is set up as `env`. In the Full DPS env, [`EnvSetup::FULL_DPS`], the
/// player's and the enemy's ModDb each have a cache under them, which the setup stages of
/// [`DbLayer::Cache`] fill as PoB fills the main env's cache (`CalcSetup.lua:987-1077`) and a
/// rebuild keeps.
///
/// # Errors
///
/// [`CalcError::ModDb`] when the data's precision table is malformed;
/// [`CalcError::BudgetExceeded`].
pub fn new_state(
    data: &GameData,
    env: EnvSetup,
    budget: &mut RequestBudget,
) -> Result<State, CalcError> {
    let precision =
        Precision::from_table(data.high_precision_mods()).map_err(|source| CalcError::ModDb {
            stage: None,
            source,
        })?;
    let mut state = State::with_env(precision, env);
    let parents = usize::from(env == EnvSetup::FULL_DPS);
    for actor in [ActorRef::Player, ActorRef::Enemy] {
        state.add_layered_actor(actor, parents, budget)?;
    }
    for (from, link, to) in [
        (ActorRef::Player, ActorLink::Enemy, ActorRef::Enemy),
        (ActorRef::Enemy, ActorLink::Enemy, ActorRef::Player),
        (ActorRef::Enemy, ActorLink::Player, ActorRef::Player),
        (ActorRef::Player, ActorLink::Player, ActorRef::Player),
    ] {
        state.link(from, link, to, budget)?;
    }
    Ok(state)
}

/// The setup stages of one build, which its schedule borrows.
#[derive(Debug)]
pub struct SetupStages<'d> {
    class_attributes: ClassAttributes<'d>,
    base_mods: BaseMods<'d>,
    level: Level<'d>,
    character: Character<'d>,
    enemy: Enemy<'d>,
    config: Config<'d>,
    custom_mods: CustomMods<'d>,
    items: Gear<'d>,
    tree: Tree<'d>,
    item_bonuses: Gear<'d>,
    skills: SkillsStage<'d>,
    wipe: Wipe,
    skill_data: SkillDataStage<'d>,
}

impl<'d> SetupStages<'d> {
    /// The stages for `build`, on `data`, parsing mod lines with `source`. Each env reads the
    /// setup of its state's key in `setups`.
    #[must_use]
    pub fn new(
        build: &'d Build,
        data: &'d GameData,
        setups: &'d Setups<'d>,
        source: &'d dyn ModSource,
    ) -> Self {
        let tables = Tables::new(data);
        Self {
            class_attributes: ClassAttributes { setups },
            base_mods: BaseMods { tables },
            level: Level {
                level: build.level.get(),
                tables,
            },
            character: Character {
                build,
                data,
                tables,
            },
            enemy: Enemy { setups, tables },
            config: Config {
                setups,
                snapshot: data.config_defaults(),
                tables,
            },
            custom_mods: CustomMods {
                blocks: &build.config.custom_mods,
                source,
            },
            items: Gear::new(
                build.items.as_ref(),
                data,
                setups,
                source,
                Phase::Items,
                build.level.get(),
            ),
            tree: Tree { setups, source },
            item_bonuses: Gear::new(
                build.items.as_ref(),
                data,
                setups,
                source,
                Phase::Bonuses,
                build.level.get(),
            ),
            skills: SkillsStage {
                setups,
                data,
                gear: Gear::new(
                    build.items.as_ref(),
                    data,
                    setups,
                    source,
                    Phase::Items,
                    build.level.get(),
                ),
                config: &build.config,
            },
            wipe: Wipe,
            skill_data: SkillDataStage { setups },
        }
    }

    /// Appends the steps to the open pass of `schedule`: stages 1 to 9 of design note 0003 §2
    /// and stage 10 of design note 0009 §5, then the `SetupModDb` checkpoint for the player and
    /// the enemy. A request's one schedule takes setup and then perform in its main pass.
    ///
    /// # Errors
    ///
    /// [`ScheduleProblem::RunOutsidePass`](crate::ScheduleProblem::RunOutsidePass) when no pass
    /// is open; [`CalcError::BudgetExceeded`].
    pub fn push<'s>(
        &'s self,
        schedule: &mut Schedule<'s>,
        budget: &mut RequestBudget,
    ) -> Result<(), CalcError> {
        for (stage, actor) in self.steps() {
            schedule.invoke(stage, Scope::actor(actor), budget)?;
        }
        for actor in [ActorRef::Player, ActorRef::Enemy] {
            schedule.checkpoint(SETUP_MOD_DB, Scope::actor(actor), budget)?;
        }
        Ok(())
    }

    /// Appends the rebuild of the Full DPS env after a round to the open pass of `schedule`:
    /// `setup.wipe`, then each step of [`push`](Self::push) whose stage writes the actor's own
    /// ModDb, with `setup.skill_data` in the slot of `setup.skills`, then the
    /// [`REBUILT_MOD_DB`] checkpoint for the player and the enemy.
    ///
    /// # Errors
    ///
    /// As [`push`](Self::push).
    pub fn push_rebuild<'s>(
        &'s self,
        schedule: &mut Schedule<'s>,
        budget: &mut RequestBudget,
    ) -> Result<(), CalcError> {
        schedule.invoke(&self.wipe, Scope::actor(ActorRef::Player), budget)?;
        for (stage, actor) in self.steps() {
            if stage.layer() != DbLayer::Own {
                continue;
            }
            let stage: &dyn Stage = if stage.id() == self.skills.id() {
                &self.skill_data
            } else {
                stage
            };
            schedule.invoke(stage, Scope::actor(actor), budget)?;
        }
        for actor in [ActorRef::Player, ActorRef::Enemy] {
            schedule.checkpoint(REBUILT_MOD_DB, Scope::actor(actor), budget)?;
        }
        Ok(())
    }

    /// The setup steps in `initEnv` order: each stage and the actor it runs for.
    fn steps(&self) -> [(&dyn Stage, ActorRef); 13] {
        let (player, enemy) = (ActorRef::Player, ActorRef::Enemy);
        [
            (&self.class_attributes, player),
            (&self.base_mods, player),
            (&self.level, player),
            (&self.character, player),
            (&self.base_mods, enemy),
            (&self.enemy, enemy),
            (&self.config, player),
            (&self.config, enemy),
            (&self.custom_mods, player),
            (&self.items, player),
            (&self.tree, player),
            (&self.item_bonuses, player),
            (&self.skills, player),
        ]
    }

    pub(crate) fn in_order(&self) -> [&dyn Stage; 13] {
        [
            &self.class_attributes,
            &self.base_mods,
            &self.level,
            &self.character,
            &self.enemy,
            &self.config,
            &self.custom_mods,
            &self.items,
            &self.tree,
            &self.item_bonuses,
            &self.skills,
            &self.wipe,
            &self.skill_data,
        ]
    }

    /// A schedule of one `main` pass on the main env that runs only setup, [`push`](Self::push)
    /// inside it.
    ///
    /// # Errors
    ///
    /// [`CalcError::BudgetExceeded`].
    pub fn schedule(&self, budget: &mut RequestBudget) -> Result<Schedule<'_>, CalcError> {
        let mut schedule = Schedule::new();
        schedule.begin_pass(PassKind::Main, PassEnv::Main, budget)?;
        self.push(&mut schedule, budget)?;
        schedule.end_pass(budget)?;
        Ok(schedule)
    }
}
