//! Setup: the character, config, custom mods and passive tree, in PoB's `initEnv` order (design
//! note 0003).

mod base;
mod character;
mod config;
mod custom_mods;
mod gear;
pub(in crate::stages) mod new_mod;
mod prune;
mod resolve;
mod skills;
pub(in crate::stages) mod tables;
pub(in crate::stages) mod tree;
mod variants;
mod walk;

pub use config::{ConfigState, Coverage};
pub use resolve::{AllocatedNode, Notables, Setup, resolve};
pub use skills::{GemInstance, Group, SkillSetup};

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
use self::skills::SkillsStage;
use self::tables::Tables;
use self::tree::Tree;
use crate::{
    ActorRef, CalcError, CheckpointId, Envs, PassEnv, PassKind, Schedule, Scope, Stage, State,
};

/// The checkpoint after setup, per actor: the ModDb `calcs.perform` starts from.
pub const SETUP_MOD_DB: CheckpointId = CheckpointId::new("SetupModDb");

/// A state with the player and the enemy, linked as `initEnv` links them
/// (`CalcSetup.lua:899-912`): each is the other's `enemy`, and both reach the player as `player`.
/// Its stores round as `data`'s precision table says (`data.highPrecisionMods`, design note 0005
/// §2).
///
/// # Errors
///
/// [`CalcError::ModDb`] when the data's precision table is malformed;
/// [`CalcError::BudgetExceeded`].
pub fn new_state(data: &GameData, budget: &mut RequestBudget) -> Result<State, CalcError> {
    let precision =
        Precision::from_table(data.high_precision_mods()).map_err(|source| CalcError::ModDb {
            stage: None,
            source,
        })?;
    let mut state = State::new(precision);
    for actor in [ActorRef::Player, ActorRef::Enemy] {
        state.add_actor(actor, budget)?;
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

/// The config tab of `build` on `data` as PoB's config screen reads it after setup, with mod
/// lines parsed by `source`.
///
/// # Errors
///
/// As [`resolve`], and the first error of a setup stage.
pub fn config_state(
    build: &Build,
    data: &GameData,
    source: &dyn ModSource,
    budget: &mut RequestBudget,
) -> Result<ConfigState, CalcError> {
    let setup = resolve(build, data, budget)?;
    let stages = SetupStages::new(build, data, &setup, source);
    let schedule = stages.schedule(budget)?;
    let mut envs = Envs::new(new_state(data, budget)?);
    schedule.run(&mut envs, budget)?;
    let state = envs.get(PassEnv::Main);
    let skills = state.effects().iter().map(|effect| &effect.skill);
    let skill_types = skills
        .chain(state.default_skill())
        .flat_map(|skill| skill.types.iter().copied());
    setup.config().state(
        data.config_options(),
        &build.config,
        data.config_defaults(),
        source,
        budget,
        skill_types,
    )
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
}

impl<'d> SetupStages<'d> {
    /// The stages for `build`, resolved as `setup`, on `data`, parsing mod lines with `source`.
    #[must_use]
    pub fn new(
        build: &'d Build,
        data: &'d GameData,
        setup: &'d Setup<'d>,
        source: &'d dyn ModSource,
    ) -> Self {
        let tables = Tables::new(data);
        Self {
            class_attributes: ClassAttributes {
                class: setup.class(),
            },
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
            enemy: Enemy {
                level: setup.config().enemy_level(),
                tables,
            },
            config: Config {
                tab: setup.config(),
                snapshot: data.config_defaults(),
                source,
                tables,
            },
            custom_mods: CustomMods {
                blocks: &build.config.custom_mods,
                source,
            },
            items: Gear::new(build.items.as_ref(), data, setup, source, Phase::Items),
            tree: Tree { setup, source },
            item_bonuses: Gear::new(build.items.as_ref(), data, setup, source, Phase::Bonuses),
            skills: SkillsStage { setup, data },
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
        let (player, enemy) = (ActorRef::Player, ActorRef::Enemy);
        let steps: [(&dyn Stage, ActorRef); 13] = [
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
        ];
        for (stage, actor) in steps {
            schedule.invoke(stage, Scope::actor(actor), budget)?;
        }
        for actor in [player, enemy] {
            schedule.checkpoint(SETUP_MOD_DB, Scope::actor(actor), budget)?;
        }
        Ok(())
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
