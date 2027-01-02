//! The mutable state of one calculation: a mod store per actor, with its conditions and
//! multipliers, skills, results and diagnostics.

// Behaviour reference: CalcSetup.lua calcs.initEnv § actors (lines 898-912); CalcActiveSkill.lua
// minion links (lines 968-972) and skill mod lists (line 510) @ 0ed218c5

use std::collections::BTreeMap;

use tc_core::budget::{BudgetedVec, RequestBudget};
use tc_core::calc::full_dps::FullDpsPass;
use tc_core::canon::{CanonKey, CanonValue};
use tc_core::model::{ActorLink, Modifier, OutputName, VarId};
use tc_core::stats::OutStat;
use tc_data::AltQuality;
use tc_moddb::{ActorId, ItemList, ModLookup, Precision, QueryCfg, StoreClass, StoreId, World};

use crate::env_setup::{CalcMode, EnvSetup, SetupKey};
use crate::ids::{by_hand, by_hand_mut};
use crate::loadout::Loadout;
use crate::offence_call::OffenceCall;
use crate::skill_calc::SkillCalc;
use crate::weapon::WeaponSource;
use crate::{
    ActiveSkill, ActorRef, Armour, ArmourPiece, ArmourSlot, CalcError, DbLayer, Diagnostic, Hand,
    SkillId, SkillRef, StatStore,
};

/// One actor: its handle in the world, its main ModDb and its results.
#[derive(Debug)]
struct Actor {
    actor: ActorRef,
    id: ActorId,
    mod_db: StoreId,
    cache: Option<StoreId>,
    stats: StatStore,
    armour: Armour,
    weapons: [Option<WeaponSource>; 2],
    weapon_ranges: [Option<f64>; 2],
    loadout: Loadout,
    applied_enemy_modifiers: Vec<Modifier>,
    offence: Option<Box<OffenceCall>>,
    main_skill: Option<SkillRef>,
}

/// One active skill.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SkillState {
    id: SkillId,
    actor: ActorRef,
    base_list: StoreId,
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

    /// The skill's mod list: its base list, or the fresh child of it the current perform made.
    #[must_use]
    pub fn mod_list(&self) -> StoreId {
        self.mod_list
    }

    /// The skill's base mod list, PoB's `baseSkillModList`, whose parent is the actor's ModDb.
    #[must_use]
    pub fn base_list(&self) -> StoreId {
        self.base_list
    }
}

/// An active effect's setup (design note 0012 §3): what M3-06 builds an active skill from.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct EffectState {
    /// The index of the effect in the skill setup's
    /// [`effects`](crate::setup::SkillSetup::effects).
    pub effect: usize,
    /// The effect's level, gem properties applied.
    pub level: f64,
    /// The effect's quality, gem properties applied; NaN where Lua holds nil.
    pub quality: f64,
    /// The index of the effect's stat set, from 1.
    pub stat_set: f64,
    /// The applied supports of the effect's group, in PoB's list order: its best supports
    /// (`addBestSupport`), which may name one support twice; none for a group that takes no
    /// supports. Which of them the effect takes is the active skill's to decide.
    pub supports: Box<[SupportState]>,
    /// The active skill PoB builds from the effect.
    pub skill: ActiveSkill,
}

/// An applied support of an active effect's group.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct SupportState {
    /// The index of the support in the skill setup's
    /// [`supports`](crate::setup::SkillSetup::supports).
    pub support: usize,
    /// The support's level, gem properties applied and validated against its skill's levels.
    pub level: f64,
    /// The support's quality, gem properties applied; NaN where Lua holds nil.
    pub quality: f64,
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
    skill_calcs: BudgetedVec<Option<Box<SkillCalc>>>,
    effects: BudgetedVec<EffectState>,
    default_skill: Option<ActiveSkill>,
    alt_quality: AltQuality,
    keystones: BudgetedVec<Box<str>>,
    diagnostics: BudgetedVec<Diagnostic>,
    full_dps: Vec<FullDpsPass>,
    env: EnvSetup,
    captured: bool,
}

impl State {
    /// A state of the main env with no actors, whose stores round with `precision`.
    #[must_use]
    pub fn new(precision: Precision) -> Self {
        Self::with_env(precision, EnvSetup::MAIN)
    }

    /// A state of an env set up as `env`, with no actors, whose stores round with `precision`.
    #[must_use]
    pub fn with_env(precision: Precision, env: EnvSetup) -> Self {
        Self {
            world: World::new(precision),
            actors: BudgetedVec::new(),
            skills: BudgetedVec::new(),
            skill_calcs: BudgetedVec::new(),
            effects: BudgetedVec::new(),
            default_skill: None,
            alt_quality: AltQuality::Without,
            keystones: BudgetedVec::new(),
            diagnostics: BudgetedVec::new(),
            full_dps: Vec::new(),
            env,
            captured: false,
        }
    }

    /// The env's mode.
    #[must_use]
    pub fn mode(&self) -> CalcMode {
        self.env.mode
    }

    /// The env's setup.
    #[must_use]
    pub fn setup_key(&self) -> SetupKey {
        self.env.setup
    }

    /// Marks the state as captured from PoB, with every result `calcs.perform` set.
    pub(crate) fn mark_captured(&mut self) {
        self.captured = true;
    }

    /// Whether the state was captured from PoB, so no step it holds the results of is
    /// unmodelled.
    pub(crate) fn is_captured(&self) -> bool {
        self.captured
    }

    /// Adds `actor` with an empty ModDb, no links and no results. The player also gets an empty
    /// item list, as PoB gives it one before any item is equipped; other actors have none.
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
        self.add_layered_actor(actor, 0, budget).map(drop)
    }

    /// Adds `actor` whose empty ModDb has `parents` empty parent ModDbs, the nearest first.
    /// Returns the ModDb and its parents, in that order.
    pub(crate) fn add_layered_actor(
        &mut self,
        actor: ActorRef,
        parents: usize,
        budget: &mut RequestBudget,
    ) -> Result<Vec<StoreId>, CalcError> {
        if self.entry(actor).is_ok() {
            return Err(CalcError::DuplicateActor { actor });
        }
        let stores = parents.saturating_add(1);
        request(self.world.reserve(1, stores, budget))?;
        self.actors.reserve(1, budget)?;
        let id = request(self.world.add_actor(budget))?;
        let mut mod_db = request(self.world.add_store(id, StoreClass::ModDb, budget))?;
        let mut chain = vec![mod_db];
        for _ in 0..parents {
            mod_db = request(
                self.world
                    .add_child_store(mod_db, StoreClass::ModDb, budget),
            )?;
            chain.push(mod_db);
        }
        chain.reverse();
        request(self.world.set_mod_db(id, mod_db))?;
        // Behaviour reference: Modules/CalcSetup.lua initEnv (env.player.itemList) @ 868135ae
        if actor == ActorRef::Player {
            request(self.world.set_items(id, ItemList::default()))?;
        }
        let stats = StatStore::default();
        let entry = Actor {
            actor,
            id,
            mod_db,
            cache: chain.get(1).copied(),
            stats,
            armour: Armour::default(),
            weapons: [None, None],
            weapon_ranges: [None, None],
            loadout: Loadout::default(),
            applied_enemy_modifiers: Vec::new(),
            offence: None,
            main_skill: None,
        };
        self.actors.push(entry, budget)?;
        Ok(chain)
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
        self.push_skill(actor, id, mod_list, budget)
    }

    /// Adds a skill used by `actor` whose mod list is the existing store `mod_list`.
    pub(crate) fn push_skill(
        &mut self,
        actor: ActorRef,
        id: SkillId,
        mod_list: StoreId,
        budget: &mut RequestBudget,
    ) -> Result<SkillRef, CalcError> {
        let skill = SkillRef {
            index: self.skills.len(),
            id: id.clone(),
        };
        let state = SkillState {
            id,
            actor,
            base_list: mod_list,
            mod_list,
        };
        self.skill_calcs.reserve(1, budget)?;
        self.skills.push(state, budget)?;
        self.skill_calcs.push(None, budget)?;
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

    /// The skill at `index` of [`skills`](Self::skills), if there is one.
    pub(crate) fn skill_ref(&self, index: usize) -> Option<SkillRef> {
        let state = self.skills.as_slice().get(index)?;
        Some(SkillRef {
            index,
            id: state.id.clone(),
        })
    }

    /// The calculation state of `skill`.
    ///
    /// # Errors
    ///
    /// [`CalcError::UnknownSkill`] when `skill` comes from another state;
    /// [`CalcError::NoSkillCalc`] when setup has not set it.
    pub fn skill_calc(&self, skill: &SkillRef) -> Result<&SkillCalc, CalcError> {
        self.skill(skill)?;
        self.skill_calcs
            .as_slice()
            .get(skill.index)
            .and_then(Option::as_deref)
            .ok_or(CalcError::NoSkillCalc)
    }

    /// `actor`'s weapon in `hand`, if it has one.
    ///
    /// # Errors
    ///
    /// [`CalcError::UnknownActor`].
    pub fn weapon(&self, actor: ActorRef, hand: Hand) -> Result<Option<&WeaponSource>, CalcError> {
        Ok(by_hand(&self.entry(actor)?.weapons, hand).as_ref())
    }

    /// `actor`'s weapon range in `hand`, `actor.weaponRange1` or `weaponRange2`, once set.
    ///
    /// # Errors
    ///
    /// [`CalcError::UnknownActor`].
    pub fn weapon_range(&self, actor: ActorRef, hand: Hand) -> Result<Option<f64>, CalcError> {
        Ok(*by_hand(&self.entry(actor)?.weapon_ranges, hand))
    }

    /// `actor`'s current offence call, once a stage has written to it.
    ///
    /// # Errors
    ///
    /// [`CalcError::UnknownActor`].
    pub fn offence_call(&self, actor: ActorRef) -> Result<Option<&OffenceCall>, CalcError> {
        Ok(self.entry(actor)?.offence.as_deref())
    }

    /// `actor`'s main skill, PoB's `actor.mainSkill`, once setup has chosen it.
    ///
    /// # Errors
    ///
    /// [`CalcError::UnknownActor`].
    pub fn main_skill(&self, actor: ActorRef) -> Result<Option<&SkillRef>, CalcError> {
        Ok(self.entry(actor)?.main_skill.as_ref())
    }

    /// Every skill of the state, in the order they were added.
    #[must_use]
    pub fn skills(&self) -> &[SkillState] {
        self.skills.as_slice()
    }

    /// The mods of the mod list of `skill`, in insertion order.
    ///
    /// # Errors
    ///
    /// [`CalcError::UnknownSkill`] when `skill` comes from another state.
    pub fn skill_mods(&self, skill: &SkillRef) -> Result<&[Modifier], CalcError> {
        request(self.world.list_mods(self.skill(skill)?.mod_list))
    }

    /// The player's active effects as skill setup records them, in PoB's `activeSkillList`
    /// order.
    #[must_use]
    pub fn effects(&self) -> &[EffectState] {
        self.effects.as_slice()
    }

    /// PoB's default main skill, `MeleeUnarmedPlayer`, which the player gets when the skill
    /// setup has no main skill.
    #[must_use]
    pub fn default_skill(&self) -> Option<&ActiveSkill> {
        self.default_skill.as_ref()
    }

    /// Whether skill instances take their alternative quality stats, PoB's
    /// `env.useAltGemQualityStats`: whether an allocated passive's mods flag `GemlingQuality`.
    #[must_use]
    pub fn alt_quality(&self) -> AltQuality {
        self.alt_quality
    }

    /// The keystones whose mods the player's ModDb has merged, PoB's `env.keystonesAdded`, in
    /// merge order.
    #[must_use]
    pub fn keystones(&self) -> &[Box<str>] {
        self.keystones.as_slice()
    }

    /// The main ModDb of `actor`.
    ///
    /// # Errors
    ///
    /// [`CalcError::UnknownActor`] when `actor` is not in the state.
    pub fn mod_db(&self, actor: ActorRef) -> Result<StoreId, CalcError> {
        Ok(self.entry(actor)?.mod_db)
    }

    /// The store `actor`'s writes of `layer` go to: its cache, the nearest parent of its ModDb,
    /// for [`DbLayer::Cache`] when it has one, else its ModDb.
    ///
    /// # Errors
    ///
    /// [`CalcError::UnknownActor`] when `actor` is not in the state.
    pub fn write_db(&self, actor: ActorRef, layer: DbLayer) -> Result<StoreId, CalcError> {
        let entry = self.entry(actor)?;
        Ok(match layer {
            DbLayer::Own => entry.mod_db,
            DbLayer::Cache => entry.cache.unwrap_or(entry.mod_db),
        })
    }

    /// `actor`'s cache, the nearest parent of its ModDb, if it has one.
    ///
    /// # Errors
    ///
    /// [`CalcError::UnknownActor`] when `actor` is not in the state.
    pub fn cache_db(&self, actor: ActorRef) -> Result<Option<StoreId>, CalcError> {
        Ok(self.entry(actor)?.cache)
    }

    /// The results of `actor`.
    ///
    /// # Errors
    ///
    /// [`CalcError::UnknownActor`] when `actor` is not in the state.
    pub fn stats(&self, actor: ActorRef) -> Result<&StatStore, CalcError> {
        Ok(&self.entry(actor)?.stats)
    }

    /// The armour pieces `actor` has equipped.
    ///
    /// # Errors
    ///
    /// [`CalcError::UnknownActor`] when `actor` is not in the state.
    pub fn armour(&self, actor: ActorRef) -> Result<&Armour, CalcError> {
        Ok(&self.entry(actor)?.armour)
    }

    pub(crate) fn equip_armour(
        &mut self,
        actor: ActorRef,
        slot: ArmourSlot,
        piece: ArmourPiece,
    ) -> Result<(), CalcError> {
        let entry = self.actors.iter_mut().find(|entry| entry.actor == actor);
        entry
            .ok_or(CalcError::UnknownActor { actor })?
            .armour
            .equip(slot, piece);
        Ok(())
    }

    /// `actor`'s ModDb as a `mods.json` actor entry (crosscheck.md §5.2): one layer, each
    /// name's mods in insertion order. Outside every request, so it charges no budget.
    ///
    /// # Errors
    ///
    /// [`CalcError::UnknownActor`].
    pub fn mods_snapshot(&self, actor: ActorRef) -> Result<CanonValue, CalcError> {
        let store = self.mod_db(actor)?;
        let mods: BTreeMap<CanonKey, CanonValue> = request(self.world.buckets(store))?
            .map(|(name, bucket)| {
                let list = bucket.map(CanonValue::from).collect();
                (CanonKey::Str(name.to_pob()), CanonValue::Array(list))
            })
            .collect();
        let mods = if mods.is_empty() {
            CanonValue::Empty
        } else {
            CanonValue::Object(mods)
        };
        let layer = BTreeMap::from([(CanonKey::Str("mods".into()), mods)]);
        let layers = vec![CanonValue::Object(layer)];
        Ok(CanonValue::Object(BTreeMap::from([(
            CanonKey::Str("layers".into()),
            CanonValue::Array(layers),
        )])))
    }

    /// Whether condition `var` of `actor` is set, as `actor.modDB.conditions` holds it. Outside
    /// every request, so it charges no budget.
    ///
    /// # Errors
    ///
    /// [`CalcError::UnknownActor`].
    pub fn condition(&self, actor: ActorRef, var: &VarId) -> Result<bool, CalcError> {
        let store = self.mod_db(actor)?;
        let cfg = QueryCfg::default();
        let lookup = ModLookup::VarsOnly;
        let held = self
            .world
            .condition(store, var, &cfg, lookup, &mut RequestBudget::default());
        Ok(request(held)?.unwrap_or(false))
    }

    /// The value of multiplier `var` of `actor`, as `actor.modDB.multipliers` holds it, 0 when
    /// unset. Outside every request, so it charges no budget.
    ///
    /// # Errors
    ///
    /// [`CalcError::UnknownActor`]; [`CalcError::ModDb`] when a stored value is not a number.
    pub fn multiplier(&self, actor: ActorRef, var: &VarId) -> Result<f64, CalcError> {
        let store = self.mod_db(actor)?;
        let cfg = QueryCfg::default();
        let lookup = ModLookup::VarsOnly;
        let held = self
            .world
            .multiplier(store, var, &cfg, lookup, &mut RequestBudget::default());
        request(held)
    }

    /// The diagnostics reported so far, in the order they were reported.
    #[must_use]
    pub fn diagnostics(&self) -> &[Diagnostic] {
        self.diagnostics.as_slice()
    }

    /// The harvest of each Full DPS round, in round order, as `build_output.full_dps` merges it.
    /// The root installs them in the main env's state only; elsewhere, and before that, empty.
    #[must_use]
    pub fn full_dps(&self) -> &[FullDpsPass] {
        &self.full_dps
    }

    pub(crate) fn set_full_dps(&mut self, passes: Vec<FullDpsPass>) {
        self.full_dps = passes;
    }

    /// The world's handle of `actor`.
    pub(crate) fn actor_id(&self, actor: ActorRef) -> Result<ActorId, CalcError> {
        Ok(self.entry(actor)?.id)
    }

    /// Every actor of the state, in the order they were added.
    #[cfg(feature = "testkit")]
    pub(crate) fn actors(&self) -> impl Iterator<Item = ActorRef> {
        self.actors.iter().map(|entry| entry.actor)
    }

    pub(crate) fn set_items(&mut self, actor: ActorRef, items: ItemList) -> Result<(), CalcError> {
        let id = self.actor_id(actor)?;
        request(self.world.set_items(id, items))
    }

    pub(crate) fn world_mut(&mut self) -> &mut World {
        &mut self.world
    }

    pub(crate) fn world(&self) -> &World {
        &self.world
    }

    pub(crate) fn skill_calc_mut(&mut self, skill: &SkillRef) -> Result<&mut SkillCalc, CalcError> {
        self.skill(skill)?;
        self.skill_calcs
            .iter_mut()
            .nth(skill.index)
            .and_then(Option::as_deref_mut)
            .ok_or(CalcError::NoSkillCalc)
    }

    pub(crate) fn set_skill_calc(
        &mut self,
        skill: &SkillRef,
        calc: SkillCalc,
        budget: &mut RequestBudget,
    ) -> Result<(), CalcError> {
        self.skill(skill)?;
        let bytes = std::mem::size_of::<SkillCalc>().saturating_add(calc.heap_bytes());
        budget.reserve_bytes(bytes)?;
        let slot = self.skill_calcs.iter_mut().nth(skill.index);
        *slot.ok_or(CalcError::UnknownSkill)? = Some(Box::new(calc));
        Ok(())
    }

    pub(crate) fn set_weapon(
        &mut self,
        actor: ActorRef,
        hand: Hand,
        weapon: Option<WeaponSource>,
        budget: &mut RequestBudget,
    ) -> Result<(), CalcError> {
        let entry = self.entry_mut(actor)?;
        budget.reserve_bytes(weapon.as_ref().map_or(0, WeaponSource::heap_bytes))?;
        *by_hand_mut(&mut entry.weapons, hand) = weapon;
        Ok(())
    }

    pub(crate) fn loadout(&self, actor: ActorRef) -> Result<&Loadout, CalcError> {
        Ok(&self.entry(actor)?.loadout)
    }

    pub(crate) fn set_loadout(
        &mut self,
        actor: ActorRef,
        loadout: Loadout,
        budget: &mut RequestBudget,
    ) -> Result<(), CalcError> {
        let entry = self.entry_mut(actor)?;
        budget.reserve_bytes(loadout.heap_bytes())?;
        entry.loadout = loadout;
        Ok(())
    }

    pub(crate) fn applied_enemy_modifiers(
        &self,
        actor: ActorRef,
    ) -> Result<&[Modifier], CalcError> {
        Ok(&self.entry(actor)?.applied_enemy_modifiers)
    }

    pub(crate) fn set_applied_enemy_modifiers(
        &mut self,
        actor: ActorRef,
        applied: Vec<Modifier>,
        budget: &mut RequestBudget,
    ) -> Result<(), CalcError> {
        let entry = self.entry_mut(actor)?;
        let bytes = applied.iter().map(Modifier::heap_bytes).sum::<usize>();
        budget.reserve_bytes(bytes.saturating_add(std::mem::size_of_val(applied.as_slice())))?;
        entry.applied_enemy_modifiers = applied;
        Ok(())
    }

    pub(crate) fn set_weapon_range(
        &mut self,
        actor: ActorRef,
        hand: Hand,
        range: f64,
    ) -> Result<(), CalcError> {
        *by_hand_mut(&mut self.entry_mut(actor)?.weapon_ranges, hand) = Some(range);
        Ok(())
    }

    /// Mirrors a write of `stat` to `actor`'s table of `hand` into the hand cfg of the skill
    /// whose pass list attached it (PoB's `weaponNCfg.skillStats` is that table).
    pub(crate) fn mirror_hand_stat(
        &mut self,
        actor: ActorRef,
        hand: Hand,
        stat: tc_core::stats::HandStat,
        value: f64,
    ) -> Result<(), CalcError> {
        let call = self.entry(actor)?.offence.as_deref();
        let Some(skill) = call.and_then(OffenceCall::skill).cloned() else {
            return Ok(());
        };
        let name = OutputName::from_pob(stat.pob_name());
        self.skill_calc_mut(&skill)?.mirror(hand, name, value);
        Ok(())
    }

    /// `actor`'s offence call, made empty on first use.
    pub(crate) fn offence_call_mut(
        &mut self,
        actor: ActorRef,
        budget: &mut RequestBudget,
    ) -> Result<&mut OffenceCall, CalcError> {
        let entry = self.entry_mut(actor)?;
        if entry.offence.is_none() {
            budget.reserve_bytes(std::mem::size_of::<OffenceCall>())?;
        }
        Ok(entry
            .offence
            .get_or_insert_with(|| Box::new(OffenceCall::new())))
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

    pub(crate) fn push_effect(
        &mut self,
        effect: EffectState,
        budget: &mut RequestBudget,
    ) -> Result<(), CalcError> {
        let bytes = effect.supports.len() * std::mem::size_of::<SupportState>();
        budget.reserve_bytes(bytes.saturating_add(effect.skill.heap_bytes()))?;
        Ok(self.effects.push(effect, budget)?)
    }

    pub(crate) fn set_default_skill(
        &mut self,
        skill: ActiveSkill,
        budget: &mut RequestBudget,
    ) -> Result<(), CalcError> {
        budget.reserve_bytes(skill.heap_bytes())?;
        self.default_skill = Some(skill);
        Ok(())
    }

    pub(crate) fn set_alt_quality(&mut self, alt_quality: AltQuality) {
        self.alt_quality = alt_quality;
    }

    /// Empties `actor`'s ModDb itself of its mods, conditions and multipliers; its cache stays.
    pub(crate) fn wipe_mod_db(&mut self, actor: ActorRef) -> Result<(), CalcError> {
        let store = self.entry(actor)?.mod_db;
        request(self.world.wipe_store(store))
    }

    /// Drops `actor`'s results and its offence call, as each perform starts them anew.
    pub(crate) fn reset_results(&mut self, actor: ActorRef) -> Result<(), CalcError> {
        let entry = self.entry_mut(actor)?;
        entry.stats = StatStore::default();
        entry.offence = None;
        let id = entry.id;
        request(self.world.clear_stats(id))
    }

    /// Gives each skill of `actor` a fresh, empty mod list under its base list.
    pub(crate) fn renew_skill_lists(
        &mut self,
        actor: ActorRef,
        budget: &mut RequestBudget,
    ) -> Result<(), CalcError> {
        let count = self
            .skills
            .iter()
            .filter(|skill| skill.actor == actor)
            .count();
        request(self.world.reserve(0, count, budget))?;
        for skill in self.skills.iter_mut().filter(|skill| skill.actor == actor) {
            let list = self
                .world
                .add_child_store(skill.base_list, StoreClass::ModList, budget);
            skill.mod_list = request(list)?;
        }
        Ok(())
    }

    pub(crate) fn clear_keystones(&mut self) {
        self.keystones = BudgetedVec::new();
    }

    pub(crate) fn set_main_skill(
        &mut self,
        actor: ActorRef,
        skill: SkillRef,
    ) -> Result<(), CalcError> {
        self.skill(&skill)?;
        self.entry_mut(actor)?.main_skill = Some(skill);
        Ok(())
    }

    pub(crate) fn add_keystone(
        &mut self,
        name: Box<str>,
        budget: &mut RequestBudget,
    ) -> Result<(), CalcError> {
        Ok(self.keystones.push(name, budget)?)
    }

    pub(crate) fn report(
        &mut self,
        diagnostic: Diagnostic,
        budget: &mut RequestBudget,
    ) -> Result<(), CalcError> {
        Ok(self.diagnostics.push(diagnostic, budget)?)
    }

    fn entry_mut(&mut self, actor: ActorRef) -> Result<&mut Actor, CalcError> {
        self.actors
            .iter_mut()
            .find(|entry| entry.actor == actor)
            .ok_or(CalcError::UnknownActor { actor })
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
pub(crate) fn request<T>(result: Result<T, tc_moddb::Error>) -> Result<T, CalcError> {
    result.map_err(|source| match source {
        tc_moddb::Error::BudgetExceeded(exceeded) => CalcError::BudgetExceeded(exceeded),
        source => CalcError::ModDb {
            stage: None,
            source,
        },
    })
}

#[cfg(test)]
mod tests {
    use tc_core::canon;
    use tc_core::model::{ModKind, ModName};

    use super::*;

    fn life(value: u8) -> Modifier {
        let json = format!(
            r#"{{"flags":0,"keywordFlags":0,"name":"Life","type":"BASE","value":{value}}}"#
        );
        Modifier::try_from(&canon::decode(json.as_bytes()).unwrap()).unwrap()
    }

    #[test]
    fn mods_snapshot_has_one_layer_with_each_names_mods_in_order() {
        let mut budget = RequestBudget::default();
        let mut state = State::new(Precision::new(2).unwrap());
        state.add_actor(ActorRef::Player, &mut budget).unwrap();
        let empty = state.mods_snapshot(ActorRef::Player).unwrap();
        assert_eq!(
            canon::encode(&empty),
            r#"{"layers":[{"mods":{"$t":"empty"}}]}"#
        );
        let store = state.mod_db(ActorRef::Player).unwrap();
        for value in [2, 1] {
            state
                .world
                .add_mod(store, life(value), &mut budget)
                .unwrap();
        }
        let snapshot = canon::encode(&state.mods_snapshot(ActorRef::Player).unwrap());
        let mods = [2, 1].map(|value| canon::encode(&CanonValue::from(&life(value))));
        let want = format!(
            r#"{{"layers":[{{"mods":{{"Life":[{}]}}}}]}}"#,
            mods.join(",")
        );
        assert_eq!(snapshot, want);
        let missing = state.mods_snapshot(ActorRef::Enemy);
        assert!(matches!(missing, Err(CalcError::UnknownActor { .. })));
    }

    /// A negated `allSlots` `ItemCondition` keeps its mod on the player, whose item list PoB
    /// creates empty, and fails on the enemy, which PoB gives none.
    #[test]
    fn player_has_an_empty_item_list_and_the_enemy_none() {
        let mut budget = RequestBudget::default();
        let mut state = State::new(Precision::new(1).unwrap());
        for actor in [ActorRef::Player, ActorRef::Enemy] {
            state.add_actor(actor, &mut budget).unwrap();
        }
        let json = r##"{"#1":{"type":"ItemCondition","itemSlot":"Ring 1","allSlots":true,"searchCond":"life","excludeSelf":true,"neg":true},"flags":0,"keywordFlags":0,"name":"Life","type":"BASE","value":3}"##;
        let tagged = Modifier::try_from(&canon::decode(json.as_bytes()).unwrap()).unwrap();
        let life = [ModName::from_pob("Life")];
        let sum = |state: &mut State, actor, budget: &mut RequestBudget| {
            let store = state.mod_db(actor).unwrap();
            state.world.add_mod(store, tagged.clone(), budget).unwrap();
            let cfg = QueryCfg::default();
            state.world.sum(store, ModKind::Base, &cfg, &life, budget)
        };
        assert_eq!(sum(&mut state, ActorRef::Player, &mut budget), Ok(3.0));
        let enemy = sum(&mut state, ActorRef::Enemy, &mut budget);
        assert!(matches!(enemy, Err(tc_moddb::Error::NoItemList)));
    }
}
