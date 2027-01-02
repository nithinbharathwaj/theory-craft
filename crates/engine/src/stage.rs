//! The `Stage` trait and the context a stage runs in (ADR-0001 §5).

mod skill;

pub use skill::OffenceAt;

use tc_core::budget::{BudgetLimits, Counter, RequestBudget};
use tc_core::calc::full_dps::FullDpsPass;
use tc_core::model::{Modifier, OutputName, VarId};
use tc_core::{ModSource, ParseResult};
use tc_data::AltQuality;
use tc_moddb::{ItemList, Rounding, World};

use crate::StageId;
use crate::loadout::Loadout;
use crate::setup::{Setup, Setups};
use crate::stages::offence::mods::Scanned;
use tc_core::stats::{Hand, HandStat, Label, OutFamily, OutStat, SkillDpsEntry, ValueKind};

use crate::{
    ActiveSkill, ActorRef, ArmourPiece, ArmourSlot, CalcError, Diagnostic, DiagnosticKind,
    EffectState, InvocationId, SkillId, SkillRef, State,
};

/// Runs `run` with a meter holding only what is left of `budget`'s `ModEvals`, then charges
/// what it spent to `budget`.
fn metered<T>(
    budget: &mut RequestBudget,
    run: impl FnOnce(&mut RequestBudget) -> T,
) -> Result<T, CalcError> {
    let evals = budget.remaining(Counter::ModEvals);
    let mut meter = RequestBudget::new(BudgetLimits::zero().with(Counter::ModEvals, evals));
    meter.enter_stage(budget.stage());
    let result = run(&mut meter);
    let used = usize::try_from(meter.used(Counter::ModEvals)).unwrap_or(usize::MAX);
    budget.charge_iter(Counter::ModEvals, used)?;
    Ok(result)
}

/// One step of the calculation, run by the schedule for each of its invocations.
///
/// A stage reads and writes state only through its [`StageCtx`], and never calls another stage.
pub trait Stage: Send + Sync {
    /// The stage's id.
    fn id(&self) -> StageId;

    /// The output families the stage writes. A write to any other family fails with
    /// [`CalcError::UndeclaredWrite`].
    fn writes(&self) -> &'static [OutFamily];

    /// The layer of each actor's ModDb the stage's mods, conditions and multipliers go to.
    fn layer(&self) -> DbLayer {
        DbLayer::Own
    }

    /// Runs one invocation of the stage.
    ///
    /// # Errors
    ///
    /// Whatever stops the calculation: an exhausted budget, a failed store operation, an
    /// undeclared write.
    fn run(&self, ctx: &mut StageCtx<'_>, invocation: &InvocationId) -> Result<(), CalcError>;
}

/// Which layer of an actor's ModDb a stage writes (docs/design/notes/0030-full-dps-passes.md
/// §4).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DbLayer {
    /// The ModDb itself.
    #[default]
    Own,
    /// The cache an env layered on the main env's keeps under the ModDb across rebuilds, PoB's
    /// `cachedPlayerDB` and `cachedEnemyDB`; the ModDb itself where the actor has none.
    Cache,
}

/// What one stage invocation may read and change.
///
/// Every change goes through a method that reserves its memory first, and every ModDb query is
/// charged per mod it scans, so a stage meters only its own loops, with
/// [`charge_iter`](Self::charge_iter).
#[derive(Debug)]
pub struct StageCtx<'a> {
    state: &'a mut State,
    budget: &'a mut RequestBudget,
    stage: StageId,
    writes: &'static [OutFamily],
    layer: DbLayer,
    invocation: &'a InvocationId,
    scanned: Scanned,
}

impl<'a> StageCtx<'a> {
    /// The context for running `invocation` of `stage`.
    pub fn new(
        state: &'a mut State,
        budget: &'a mut RequestBudget,
        stage: &dyn Stage,
        invocation: &'a InvocationId,
    ) -> Self {
        Self {
            state,
            budget,
            stage: stage.id(),
            writes: stage.writes(),
            layer: stage.layer(),
            invocation,
            scanned: Scanned::default(),
        }
    }

    /// What this invocation's offence queries have scanned for unmodelled reads.
    pub(crate) fn scanned_mut(&mut self) -> &mut Scanned {
        &mut self.scanned
    }

    /// The state, to read. It does not hand out the world: queries go through
    /// [`query`](Self::query).
    #[must_use]
    pub fn state(&self) -> &State {
        self.state
    }

    /// The setup of the state's key in `setups`.
    ///
    /// # Errors
    ///
    /// [`CalcError::NoSetup`] when `setups` holds no setup for the key.
    pub fn setup<'d>(&self, setups: &'d Setups<'d>) -> Result<&'d Setup<'d>, CalcError> {
        setups.get(self.state.setup_key())
    }

    /// Charges `n` iterations, before a loop of `n` steps over input-dependent data.
    ///
    /// # Errors
    ///
    /// [`CalcError::BudgetExceeded`].
    pub fn charge_iter(&mut self, n: usize) -> Result<(), CalcError> {
        Ok(self.budget.charge_iter(Counter::Iterations, n)?)
    }

    /// Reserves `bytes` of memory, before building a value of that size.
    ///
    /// # Errors
    ///
    /// [`CalcError::BudgetExceeded`].
    pub fn reserve_bytes(&mut self, bytes: usize) -> Result<(), CalcError> {
        Ok(self.budget.reserve_bytes(bytes)?)
    }

    /// Runs ModDb queries on any store of the state, such as an actor's
    /// [`mod_db`](State::mod_db) or a skill's [`mod_list`](crate::SkillState::mod_list). Each
    /// query takes the budget it is handed and charges every mod it scans.
    ///
    /// That budget is a meter scoped to the call: it holds only what is left of the request's
    /// `ModEvals`, names this stage, and has nothing of any other counter, so a query can spend
    /// mod evaluations and nothing else. What it spent is then charged to the request.
    ///
    /// # Errors
    ///
    /// [`CalcError::BudgetExceeded`]; [`CalcError::ModDb`] with any other query error.
    pub fn query<T>(
        &mut self,
        query: impl FnOnce(&World, &mut RequestBudget) -> Result<T, tc_moddb::Error>,
    ) -> Result<T, CalcError> {
        let world = self.state.world();
        let result = metered(self.budget, |meter| query(world, meter))?;
        self.in_stage(result)
    }

    /// Appends `modifier` to `actor`'s main ModDb, reserving its own heap
    /// ([`Modifier::heap_bytes`]) and its slot first.
    ///
    /// # Errors
    ///
    /// [`CalcError::BudgetExceeded`]; [`CalcError::UnknownActor`].
    pub fn add_mod(&mut self, actor: ActorRef, modifier: Modifier) -> Result<(), CalcError> {
        let store = self.state.write_db(actor, self.layer)?;
        self.budget.reserve_bytes(modifier.heap_bytes())?;
        let added = self.state.world_mut().add_mod(store, modifier, self.budget);
        self.in_stage(added)
    }

    /// Appends `modifier` scaled by `scale` to `actor`'s main ModDb, as PoB's `ScaleAddMod`
    /// does, reserving its heap first.
    ///
    /// # Errors
    ///
    /// [`CalcError::BudgetExceeded`]; [`CalcError::UnknownActor`]; [`CalcError::ModDb`] when a
    /// scaled value table holds no number at its scaled key.
    pub fn scale_add_mod(
        &mut self,
        actor: ActorRef,
        modifier: Modifier,
        scale: f64,
    ) -> Result<(), CalcError> {
        let store = self.state.write_db(actor, self.layer)?;
        self.budget.reserve_bytes(modifier.heap_bytes())?;
        let added = self
            .state
            .world_mut()
            .scale_add_mod(store, modifier, scale, Rounding::Truncate, self.budget)
            .map(|_| ());
        self.in_stage(added)
    }

    /// Adds a skill used by `actor`, with an empty mod list under the actor's ModDb.
    pub(crate) fn add_skill(
        &mut self,
        actor: ActorRef,
        id: SkillId,
    ) -> Result<SkillRef, CalcError> {
        self.state.add_skill(actor, id, self.budget)
    }

    /// Appends `modifier` to the mod list of `skill`, reserving its heap and slot first.
    ///
    /// # Errors
    ///
    /// [`CalcError::BudgetExceeded`]; [`CalcError::UnknownSkill`].
    pub fn add_skill_mod(&mut self, skill: &SkillRef, modifier: Modifier) -> Result<(), CalcError> {
        let store = self.state.skill(skill)?.mod_list();
        self.budget.reserve_bytes(modifier.heap_bytes())?;
        let added = self.state.world_mut().add_mod(store, modifier, self.budget);
        self.in_stage(added)
    }

    /// Removes from the mod list of `skill` each mod whose `keep` entry is `false`, and returns
    /// them in order.
    pub(crate) fn remove_skill_mods(
        &mut self,
        skill: &SkillRef,
        keep: &[bool],
    ) -> Result<Vec<Modifier>, CalcError> {
        let store = self.state.skill(skill)?.mod_list();
        let removed = self.state.world_mut().remove_mods(store, keep);
        self.in_stage(removed)
    }

    /// Sets condition `var` of `actor`.
    ///
    /// # Errors
    ///
    /// [`CalcError::BudgetExceeded`]; [`CalcError::UnknownActor`].
    pub fn set_condition(
        &mut self,
        actor: ActorRef,
        var: VarId,
        value: bool,
    ) -> Result<(), CalcError> {
        let store = self.state.write_db(actor, self.layer)?;
        let set = self
            .state
            .world_mut()
            .set_condition(store, var, value, self.budget);
        self.in_stage(set)
    }

    /// Sets multiplier `var` of `actor`.
    ///
    /// # Errors
    ///
    /// [`CalcError::BudgetExceeded`]; [`CalcError::UnknownActor`].
    pub fn set_multiplier(
        &mut self,
        actor: ActorRef,
        var: VarId,
        value: f64,
    ) -> Result<(), CalcError> {
        let store = self.state.write_db(actor, self.layer)?;
        let set = self
            .state
            .world_mut()
            .set_multiplier(store, var, value, self.budget);
        self.in_stage(set)
    }

    /// Sets `actor`'s flag `stat`.
    ///
    /// # Errors
    ///
    /// [`CalcError::UndeclaredWrite`] when the stage does not declare `stat`'s family;
    /// [`CalcError::WrongKind`] when `stat` is a number;
    /// [`CalcError::BudgetExceeded`]; [`CalcError::UnknownActor`].
    pub fn set_flag(
        &mut self,
        actor: ActorRef,
        stat: OutStat,
        value: bool,
    ) -> Result<(), CalcError> {
        self.check_write(stat.pob_name(), stat.family(), stat.kind(), ValueKind::Bool)?;
        let stats = self.state.stats_mut(actor)?;
        Ok(stats.set_flag(stat, value, self.budget)?)
    }

    /// Sets `actor`'s label `stat`.
    ///
    /// # Errors
    ///
    /// [`CalcError::UndeclaredWrite`] when the stage does not declare `stat`'s family;
    /// [`CalcError::WrongKind`] when `stat` is not a label;
    /// [`CalcError::BudgetExceeded`]; [`CalcError::UnknownActor`].
    pub fn set_label(
        &mut self,
        actor: ActorRef,
        stat: OutStat,
        value: Label,
    ) -> Result<(), CalcError> {
        self.check_write(
            stat.pob_name(),
            stat.family(),
            stat.kind(),
            ValueKind::Label,
        )?;
        let stats = self.state.stats_mut(actor)?;
        Ok(stats.set_label(stat, value, self.budget)?)
    }

    /// Adds `actor`'s table of `hand`, which PoB's output holds even with no stat in it. An
    /// existing table is kept.
    ///
    /// # Errors
    ///
    /// [`CalcError::UndeclaredWrite`] when the stage does not declare
    /// [`OutFamily::HandOffence`], the family of the hand tables;
    /// [`CalcError::BudgetExceeded`]; [`CalcError::UnknownActor`].
    pub fn add_hand(&mut self, actor: ActorRef, hand: Hand) -> Result<(), CalcError> {
        self.check_family(OutFamily::HandOffence)?;
        Ok(self.state.stats_mut(actor)?.add_hand(hand, self.budget)?)
    }

    /// Sets `stat` in `actor`'s table of `hand`, adding the table if needed, and in the skill
    /// stats of the hand's cfg once the pass list has attached it.
    ///
    /// # Errors
    ///
    /// [`CalcError::UndeclaredWrite`] when the stage does not declare `stat`'s family;
    /// [`CalcError::WrongKind`] when `stat` is a flag;
    /// [`CalcError::BudgetExceeded`]; [`CalcError::UnknownActor`].
    pub fn set_hand_stat(
        &mut self,
        actor: ActorRef,
        hand: Hand,
        stat: HandStat,
        value: f64,
    ) -> Result<(), CalcError> {
        self.check_write(
            stat.pob_name(),
            stat.family(),
            stat.kind(),
            ValueKind::Number,
        )?;
        let stats = self.state.stats_mut(actor)?;
        if stats.hand(hand, stat).is_none() {
            let bytes = std::mem::size_of::<(tc_core::model::OutputName, f64)>();
            self.budget.reserve_bytes(bytes)?;
        }
        stats.set_hand(hand, stat, value, self.budget)?;
        self.state.mirror_hand_stat(actor, hand, stat, value)
    }

    /// Adds `actor`'s `SkillDPS` list, which PoB's output holds even with no entry in it. An
    /// existing list is kept.
    ///
    /// # Errors
    ///
    /// [`CalcError::UndeclaredWrite`] when the stage does not declare the list's family;
    /// [`CalcError::UnknownActor`].
    pub fn add_skill_dps(&mut self, actor: ActorRef) -> Result<(), CalcError> {
        self.check_family(SkillDpsEntry::FAMILY)?;
        self.state.stats_mut(actor)?.add_skill_dps();
        Ok(())
    }

    /// Appends `entry` to `actor`'s `SkillDPS` list, adding the list if needed, and reserves
    /// the entry's own heap ([`SkillDpsEntry::heap_bytes`]) and its slot first.
    ///
    /// # Errors
    ///
    /// [`CalcError::UndeclaredWrite`] when the stage does not declare the list's family;
    /// [`CalcError::BudgetExceeded`]; [`CalcError::UnknownActor`].
    pub fn push_skill_dps(
        &mut self,
        actor: ActorRef,
        entry: SkillDpsEntry,
    ) -> Result<(), CalcError> {
        self.check_family(SkillDpsEntry::FAMILY)?;
        let stats = self.state.stats_mut(actor)?;
        Ok(stats.push_skill_dps(entry, self.budget)?)
    }

    /// Sets `actor`'s result `stat`, and the output `GetStat` tags read.
    ///
    /// # Errors
    ///
    /// [`CalcError::UndeclaredWrite`] when the stage does not declare `stat`'s family;
    /// [`CalcError::WrongKind`] when `stat` is a flag;
    /// [`CalcError::BudgetExceeded`]; [`CalcError::UnknownActor`].
    pub fn set_stat(
        &mut self,
        actor: ActorRef,
        stat: OutStat,
        value: f64,
    ) -> Result<(), CalcError> {
        self.check_write(
            stat.pob_name(),
            stat.family(),
            stat.kind(),
            ValueKind::Number,
        )?;
        self.state.set_stat(actor, stat, value, self.budget)
    }

    /// Records the setup of the player's next active effect.
    ///
    /// # Errors
    ///
    /// [`CalcError::BudgetExceeded`].
    pub fn push_effect(&mut self, effect: EffectState) -> Result<(), CalcError> {
        self.state.push_effect(effect, self.budget)
    }

    /// Equips `piece` in `actor`'s `slot`, replacing any piece there.
    ///
    /// # Errors
    ///
    /// [`CalcError::UnknownActor`] when `actor` is not in the state.
    pub fn equip_armour(
        &mut self,
        actor: ActorRef,
        slot: ArmourSlot,
        piece: ArmourPiece,
    ) -> Result<(), CalcError> {
        self.state.equip_armour(actor, slot, piece)
    }

    pub(crate) fn set_items(&mut self, actor: ActorRef, items: ItemList) -> Result<(), CalcError> {
        self.state.set_items(actor, items)
    }

    pub(crate) fn add_keystone(&mut self, name: &str) -> Result<(), CalcError> {
        self.budget.reserve_bytes(name.len())?;
        self.state.add_keystone(name.into(), self.budget)
    }

    pub(crate) fn wipe_mod_db(&mut self, actor: ActorRef) -> Result<(), CalcError> {
        self.state.wipe_mod_db(actor)
    }

    pub(crate) fn reset_results(&mut self, actor: ActorRef) -> Result<(), CalcError> {
        self.state.reset_results(actor)
    }

    pub(crate) fn renew_skill_lists(&mut self, actor: ActorRef) -> Result<(), CalcError> {
        self.state.renew_skill_lists(actor, self.budget)
    }

    pub(crate) fn clear_keystones(&mut self) {
        self.state.clear_keystones();
    }

    pub(crate) fn set_alt_quality(&mut self, alt_quality: AltQuality) {
        self.state.set_alt_quality(alt_quality);
    }

    /// Gives the player PoB's default main skill.
    ///
    /// # Errors
    ///
    /// [`CalcError::BudgetExceeded`].
    pub fn set_default_skill(&mut self, skill: ActiveSkill) -> Result<(), CalcError> {
        self.state.set_default_skill(skill, self.budget)
    }

    pub(crate) fn set_loadout(
        &mut self,
        actor: ActorRef,
        loadout: Loadout,
    ) -> Result<(), CalcError> {
        self.state.set_loadout(actor, loadout, self.budget)
    }

    pub(crate) fn set_applied_enemy_modifiers(
        &mut self,
        actor: ActorRef,
        applied: Vec<Modifier>,
    ) -> Result<(), CalcError> {
        self.state
            .set_applied_enemy_modifiers(actor, applied, self.budget)
    }

    pub(crate) fn set_output(
        &mut self,
        actor: ActorRef,
        name: OutputName,
        value: f64,
    ) -> Result<(), CalcError> {
        let id = self.state.actor_id(actor)?;
        let set = self
            .state
            .world_mut()
            .set_stat(id, name, value, self.budget);
        self.in_stage(set)
    }

    pub(crate) fn set_main_skill(
        &mut self,
        actor: ActorRef,
        skill: SkillRef,
    ) -> Result<(), CalcError> {
        self.state.set_main_skill(actor, skill)
    }

    /// Reports a problem for this invocation; the calculation goes on.
    ///
    /// # Errors
    ///
    /// [`CalcError::BudgetExceeded`].
    pub fn diagnose(&mut self, kind: DiagnosticKind) -> Result<(), CalcError> {
        self.budget.reserve_bytes(kind.heap_bytes())?;
        let diagnostic = Diagnostic {
            invocation: self.invocation.clone(),
            kind,
        };
        self.state.report(diagnostic, self.budget)
    }

    /// Parses `line` with `source`, which charges the request's budget for its work.
    ///
    /// # Errors
    ///
    /// [`CalcError::BudgetExceeded`]; [`CalcError::ModSource`] with any other failure of the
    /// source.
    pub fn parse(
        &mut self,
        source: &dyn ModSource,
        line: &str,
    ) -> Result<Option<ParseResult>, CalcError> {
        source
            .parse(line, self.budget)
            .map_err(|source| self.source_error(source))
    }

    pub(crate) fn with_full_dps<T>(
        &mut self,
        read: impl FnOnce(&[FullDpsPass], &mut RequestBudget) -> Result<T, CalcError>,
    ) -> Result<T, CalcError> {
        read(self.state.full_dps(), self.budget)
    }

    /// The stage this context runs.
    pub(crate) fn stage(&self) -> StageId {
        self.stage
    }

    /// The request's budget, for a library call that meters its own work and memory.
    pub(crate) fn budget(&mut self) -> &mut RequestBudget {
        self.budget
    }

    /// The error that ends the request when a mod source fails in this stage.
    pub(crate) fn source_error(&self, source: tc_core::Error) -> CalcError {
        match source {
            tc_core::Error::BudgetExceeded(exceeded) => CalcError::BudgetExceeded(exceeded),
            source => CalcError::ModSource {
                stage: self.stage,
                source,
            },
        }
    }

    fn in_stage<T>(&self, result: Result<T, tc_moddb::Error>) -> Result<T, CalcError> {
        result.map_err(|source| match source {
            tc_moddb::Error::BudgetExceeded(exceeded) => CalcError::BudgetExceeded(exceeded),
            source => CalcError::ModDb {
                stage: Some(self.stage),
                source,
            },
        })
    }

    /// Checks a write of the stat `stat`, of `family` and Lua type `kind`, as a value of type
    /// `written`.
    fn check_write(
        &self,
        stat: &'static str,
        family: OutFamily,
        kind: ValueKind,
        written: ValueKind,
    ) -> Result<(), CalcError> {
        self.check_family(family)?;
        if kind != written {
            return Err(CalcError::WrongKind {
                stage: self.stage,
                stat,
                expected: kind,
            });
        }
        Ok(())
    }

    fn check_family(&self, family: OutFamily) -> Result<(), CalcError> {
        if self.writes.contains(&family) {
            Ok(())
        } else {
            Err(CalcError::UndeclaredWrite {
                stage: self.stage,
                family,
            })
        }
    }
}
