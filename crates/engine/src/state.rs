//! The mutable state of one calculation: a mod store per actor, with its conditions and
//! multipliers, skills, results and diagnostics.

// Behaviour reference: CalcSetup.lua calcs.initEnv § actors (lines 898-912); CalcActiveSkill.lua
// minion links (lines 968-972) and skill mod lists (line 510) @ 0ed218c5

use tc_core::budget::{BudgetedVec, RequestBudget};
use tc_core::model::{ActorLink, OutputName};
use tc_core::stats::OutStat;
use tc_moddb::{ActorId, Precision, StoreClass, StoreId, World};

use crate::{ActorRef, CalcError, Diagnostic, SkillId, SkillRef, StatStore};

/// One actor: its handle in the world, its main ModDb and its results.
#[derive(Debug)]
struct Actor {
    actor: ActorRef,
    id: ActorId,
    mod_db: StoreId,
    stats: StatStore,
}

/// One active skill.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SkillState {
    id: SkillId,
    actor: ActorRef,
    mod_list: StoreId,
}

impl SkillState {
    /// The skill's id.
    #[must_use]
    pub fn id(&self) -> &SkillId {
        &self.id
    }

    /// The actor that uses the skill.
    #[must_use]
    pub fn actor(&self) -> ActorRef {
        self.actor
    }

    /// The skill's mod list, whose parent is the actor's ModDb.
    #[must_use]
    pub fn mod_list(&self) -> StoreId {
        self.mod_list
    }
}

/// The state every stage of one calculation reads and writes.
///
/// Each actor has one main ModDb in one [`World`], which also holds the actor's conditions,
/// multipliers and links, so tags and stages resolve actors through the same links.
#[derive(Debug)]
pub struct State {
    world: World,
    actors: BudgetedVec<Actor>,
    skills: BudgetedVec<SkillState>,
    diagnostics: BudgetedVec<Diagnostic>,
}

impl State {
    /// A state with no actors, whose stores round with `precision`.
    #[must_use]
    pub fn new(precision: Precision) -> Self {
        Self {
            world: World::new(precision),
            actors: BudgetedVec::new(),
            skills: BudgetedVec::new(),
            diagnostics: BudgetedVec::new(),
        }
    }

    /// Adds `actor` with an empty ModDb, no links and no results.
    ///
    /// # Errors
    ///
    /// [`CalcError::DuplicateActor`] when `actor` is already in the state;
    /// [`CalcError::BudgetExceeded`].
    pub fn add_actor(
        &mut self,
        actor: ActorRef,
        budget: &mut RequestBudget,
    ) -> Result<(), CalcError> {
        if self.entry(actor).is_ok() {
            return Err(CalcError::DuplicateActor { actor });
        }
        request(self.world.reserve(1, 1, budget))?;
        self.actors.reserve(1, budget)?;
        let id = request(self.world.add_actor(budget))?;
        let mod_db = request(self.world.add_store(id, StoreClass::ModDb, budget))?;
        request(self.world.set_mod_db(id, mod_db))?;
        let stats = StatStore::default();
        let entry = Actor {
            actor,
            id,
            mod_db,
            stats,
        };
        Ok(self.actors.push(entry, budget)?)
    }

    /// Points `from`'s `link` at `to`, replacing any earlier target. Tags and
    /// [`resolve`](Self::resolve) follow it.
    ///
    /// # Errors
    ///
    /// [`CalcError::UnknownActor`] when either actor is not in the state;
    /// [`CalcError::BudgetExceeded`].
    pub fn link(
        &mut self,
        from: ActorRef,
        link: ActorLink,
        to: ActorRef,
        budget: &mut RequestBudget,
    ) -> Result<(), CalcError> {
        let target = self.entry(to)?.id;
        let source = self.entry(from)?.id;
        request(self.world.link(source, link, target, budget))
    }

    /// The actor `link` reaches from `from`, as a tag's `getActor` reaches it.
    #[must_use]
    pub fn resolve(&self, from: ActorRef, link: ActorLink) -> Option<ActorRef> {
        let reached = self.world.resolve(self.entry(from).ok()?.id, link)?;
        let entry = self.actors.iter().find(|entry| entry.id == reached)?;
        Some(entry.actor)
    }

    /// Adds a skill used by `actor`, with an empty mod list under the actor's ModDb.
    ///
    /// # Errors
    ///
    /// [`CalcError::UnknownActor`] when `actor` is not in the state;
    /// [`CalcError::BudgetExceeded`].
    pub fn add_skill(
        &mut self,
        actor: ActorRef,
        id: SkillId,
        budget: &mut RequestBudget,
    ) -> Result<SkillRef, CalcError> {
        let parent = self.entry(actor)?.mod_db;
        request(self.world.reserve(0, 1, budget))?;
        self.skills.reserve(1, budget)?;
        let mod_list = request(
            self.world
                .add_child_store(parent, StoreClass::ModList, budget),
        )?;
        let skill = SkillRef {
            index: self.skills.len(),
            id: id.clone(),
        };
        let state = SkillState {
            id,
            actor,
            mod_list,
        };
        self.skills.push(state, budget)?;
        Ok(skill)
    }

    /// The skill `skill` names.
    ///
    /// # Errors
    ///
    /// [`CalcError::UnknownSkill`] when `skill` comes from another state.
    pub fn skill(&self, skill: &SkillRef) -> Result<&SkillState, CalcError> {
        self.skills
            .as_slice()
            .get(skill.index)
            .filter(|state| state.id == skill.id)
            .ok_or(CalcError::UnknownSkill)
    }

    /// The main ModDb of `actor`.
    ///
    /// # Errors
    ///
    /// [`CalcError::UnknownActor`] when `actor` is not in the state.
    pub fn mod_db(&self, actor: ActorRef) -> Result<StoreId, CalcError> {
        Ok(self.entry(actor)?.mod_db)
    }

    /// The results of `actor`.
    ///
    /// # Errors
    ///
    /// [`CalcError::UnknownActor`] when `actor` is not in the state.
    pub fn stats(&self, actor: ActorRef) -> Result<&StatStore, CalcError> {
        Ok(&self.entry(actor)?.stats)
    }

    /// The diagnostics reported so far, in the order they were reported.
    #[must_use]
    pub fn diagnostics(&self) -> &[Diagnostic] {
        self.diagnostics.as_slice()
    }

    pub(crate) fn world_mut(&mut self) -> &mut World {
        &mut self.world
    }

    pub(crate) fn world(&self) -> &World {
        &self.world
    }

    pub(crate) fn stats_mut(&mut self, actor: ActorRef) -> Result<&mut StatStore, CalcError> {
        let entry = self.actors.iter_mut().find(|entry| entry.actor == actor);
        Ok(&mut entry.ok_or(CalcError::UnknownActor { actor })?.stats)
    }

    /// Sets `actor`'s `stat` in its [`StatStore`] and mirrors it into the world's outputs, keyed
    /// by the stat's [`OutputName`], for `GetStat` tags. A failed write ends the request, so a stat
    /// written to one of the two and not the other is never read.
    pub(crate) fn set_stat(
        &mut self,
        actor: ActorRef,
        stat: OutStat,
        value: f64,
        budget: &mut RequestBudget,
    ) -> Result<(), CalcError> {
        let entry = self
            .actors
            .iter_mut()
            .find(|entry| entry.actor == actor)
            .ok_or(CalcError::UnknownActor { actor })?;
        let output = OutputName::from(stat);
        if entry.stats.get(stat).is_none() {
            budget.reserve_bytes(output.heap_bytes())?;
        }
        entry.stats.set(stat, value, budget)?;
        request(self.world.set_stat(entry.id, output, value, budget))
    }

    pub(crate) fn report(
        &mut self,
        diagnostic: Diagnostic,
        budget: &mut RequestBudget,
    ) -> Result<(), CalcError> {
        Ok(self.diagnostics.push(diagnostic, budget)?)
    }

    fn entry(&self, actor: ActorRef) -> Result<&Actor, CalcError> {
        self.actors
            .iter()
            .find(|entry| entry.actor == actor)
            .ok_or(CalcError::UnknownActor { actor })
    }
}

/// A store error from a state operation outside every stage; running out of budget stays
/// [`CalcError::BudgetExceeded`].
fn request<T>(result: Result<T, tc_moddb::Error>) -> Result<T, CalcError> {
    result.map_err(|source| match source {
        tc_moddb::Error::BudgetExceeded(exceeded) => CalcError::BudgetExceeded(exceeded),
        source => CalcError::ModDb {
            stage: None,
            source,
        },
    })
}
