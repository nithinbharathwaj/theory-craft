//! Injected checkpoints (docs/design/crosscheck.md §7.4, design note 0011): a [`State`] built
//! from the state PoB held at a capture point, so that one block runs from PoB's entry state, and
//! the same form read back from a state.
//!
//! A [`Checkpoint`] holds what the engine state models: each actor's ModDb with its conditions
//! and multipliers, the output numbers `GetStat` reads and its weapons, and the instance's skill
//! with its ModList layers and its flags, data and cfgs.

// Behaviour reference: CalcSetup.lua calcs.initEnv § actor links (lines 904-907);
// CalcActiveSkill.lua minion links (lines 983-984) @ 868135ae

use std::cmp::Ordering;

use tc_core::budget::RequestBudget;
use tc_core::canon::{self, CanonValue};
use tc_core::model::{ActorLink, KeywordFlags, ModFlags, Modifier, OutputName, VarId};
use tc_core::stats::ValueKind;
use tc_moddb::{Precision, QueryCfg, SkillCfg, StoreClass, StoreId};

use crate::{
    ActorRef, CalcError, Hand, InvocationId, SkillCalc, SkillData, SkillFlags, SkillId, SkillRef,
    Stage, StageCtx, State, SupportGem, WeaponSource,
};

/// The state at one capture instance, in the form the engine state holds.
#[derive(Clone, Debug, PartialEq)]
pub struct Checkpoint {
    /// The env's actors.
    pub actors: Vec<ActorCheckpoint>,
    /// The instance's skill, if it has one.
    pub skill: Option<SkillCheckpoint>,
}

/// One actor at a checkpoint.
#[derive(Clone, Debug, PartialEq)]
pub struct ActorCheckpoint {
    /// The actor.
    pub actor: ActorRef,
    /// The actor's ModDb (PoB's `actor.modDB`), then each parent ModDb.
    pub layers: Vec<Layer>,
    /// The actor's output numbers, which `GetStat` reads.
    pub stats: Vec<(OutputName, f64)>,
    /// The actor's weapons, `weaponData1` and `weaponData2`.
    pub weapons: [Option<WeaponSource>; 2],
    /// The actor's weapon ranges, `weaponRange1` and `weaponRange2`.
    pub weapon_ranges: [Option<f64>; 2],
}

/// The instance's skill at a checkpoint.
#[derive(Clone, Debug, PartialEq)]
pub struct SkillCheckpoint {
    /// The skill's granted effect id.
    pub id: SkillId,
    /// The actor that uses the skill.
    pub actor: ActorRef,
    /// The skill's ModList (PoB's `skillModList`), then each parent ModList, up to the actor's
    /// ModDb, which is not listed.
    pub layers: Vec<Layer>,
    /// The skill's flags, data and cfgs, if captured.
    pub calc: Option<SkillCalcCheckpoint>,
}

/// A skill's flags, data and cfgs at a checkpoint.
#[derive(Clone, Debug, PartialEq)]
pub struct SkillCalcCheckpoint {
    /// `skillFlags`.
    pub flags: SkillFlags,
    /// `skillData`.
    pub data: SkillData,
    /// `skillCfg`.
    pub cfg: CfgCheckpoint,
    /// `weapon1Cfg` and `weapon2Cfg`, each with only its own conditions.
    pub hands: [Option<CfgCheckpoint>; 2],
    /// `supportList`.
    pub supports: Box<[SupportGem]>,
}

/// A query cfg at a checkpoint.
#[derive(Clone, Debug, PartialEq)]
pub struct CfgCheckpoint {
    /// `cfg.flags`.
    pub flags: ModFlags,
    /// `cfg.keywordFlags`.
    pub keyword_flags: Option<KeywordFlags>,
    /// The skill the cfg names.
    pub skill: SkillCfg,
    /// `cfg.skillCond`.
    pub conditions: Vec<(VarId, bool)>,
}

impl From<&CfgCheckpoint> for QueryCfg {
    fn from(checkpoint: &CfgCheckpoint) -> Self {
        let mut cfg = Self::table();
        cfg.flags = checkpoint.flags;
        cfg.keyword_flags = checkpoint.keyword_flags;
        cfg.skill = checkpoint.skill.clone();
        for (var, value) in &checkpoint.conditions {
            cfg.set_skill_condition(*var, *value);
        }
        cfg
    }
}

impl CfgCheckpoint {
    /// The checkpoint of `cfg` holding `conditions`.
    fn read(cfg: &QueryCfg, conditions: impl Iterator<Item = (VarId, bool)>) -> Self {
        Self {
            flags: cfg.flags,
            keyword_flags: cfg.keyword_flags,
            skill: cfg.skill.clone(),
            conditions: conditions.collect(),
        }
    }

    fn sort(&mut self) {
        self.conditions
            .sort_by(|a, b| by_name(a.0.pob_name(), b.0.pob_name()));
    }
}

impl From<&SkillCalcCheckpoint> for SkillCalc {
    fn from(checkpoint: &SkillCalcCheckpoint) -> Self {
        let hands = checkpoint
            .hands
            .each_ref()
            .map(|hand| hand.as_ref().map(QueryCfg::from));
        let mut calc = Self::new(
            checkpoint.flags.clone(),
            checkpoint.data.clone(),
            QueryCfg::from(&checkpoint.cfg),
            hands,
        );
        calc.supports = checkpoint.supports.clone();
        calc
    }
}

impl From<&SkillCalc> for SkillCalcCheckpoint {
    fn from(calc: &SkillCalc) -> Self {
        let cfg = calc.cfg();
        let held = cfg.skill_conditions().map(|(var, value)| (*var, value));
        let hands = Hand::ALL.map(|hand| {
            let cfg = calc.hand_cfg(hand)?;
            Some(CfgCheckpoint::read(cfg, calc.own_conditions(hand)))
        });
        Self {
            flags: calc.flags.clone(),
            data: calc.data.clone(),
            cfg: CfgCheckpoint::read(cfg, held),
            hands,
            supports: calc.supports.clone(),
        }
    }
}

/// One mod store's own contents.
#[derive(Clone, Debug, PartialEq)]
pub struct Layer {
    /// The store's mods, in the order the source gives them; [`Checkpoint::canonical`] sorts
    /// them.
    pub mods: Vec<Modifier>,
    /// The conditions stored in it.
    pub conditions: Vec<(VarId, bool)>,
    /// The multipliers stored in it.
    pub multipliers: Vec<(VarId, f64)>,
}

/// Why a checkpoint cannot be injected.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum CheckpointError {
    /// Building or reading the state failed.
    #[error(transparent)]
    Calc(#[from] CalcError),
    /// The skill's actor is not one of the checkpoint's actors.
    #[error("the skill's actor {} is not in the checkpoint", actor.name())]
    SkillActor {
        /// The missing actor.
        actor: ActorRef,
    },
    /// An actor has no ModDb layer.
    #[error("actor {} has no mod store", actor.name())]
    NoModDb {
        /// The actor.
        actor: ActorRef,
    },
    /// The skill has no ModList layer.
    #[error("the skill has no mod list")]
    NoSkillLayer,
    /// The state has more than one skill, so it is not an injected state.
    #[error("the state has {0} skills")]
    Skills(usize),
}

/// A state built from a [`Checkpoint`], with the budget its stages charge.
#[derive(Debug)]
pub struct Injected {
    state: State,
    budget: RequestBudget,
    skill: Option<SkillRef>,
}

/// Builds the state of `checkpoint`, whose stores round with `precision`: each actor with its
/// ModDb layers, conditions, multipliers and output numbers, linked as PoB links the env's actors, and
/// the skill with its ModList layers under its actor's ModDb.
///
/// # Errors
///
/// [`CheckpointError::NoModDb`] for an actor without layers; [`CheckpointError::SkillActor`]
/// and [`CheckpointError::NoSkillLayer`] for a skill the checkpoint cannot hold; [`CheckpointError::Calc`] when the state refuses an actor, a mod or a
/// value, or the default budget runs out.
pub fn ctx_from_checkpoint(
    checkpoint: &Checkpoint,
    precision: Precision,
) -> Result<Injected, CheckpointError> {
    let mut budget = RequestBudget::default();
    let mut state = State::new(precision);
    for actor in &checkpoint.actors {
        let parents = actor.layers.len().checked_sub(1);
        let parents = parents.ok_or(CheckpointError::NoModDb { actor: actor.actor })?;
        let stores = state.add_layered_actor(actor.actor, parents, &mut budget)?;
        for (store, layer) in stores.into_iter().zip(&actor.layers) {
            fill(&mut state, store, layer, &mut budget)?;
        }
        let id = state.actor_id(actor.actor)?;
        for (name, value) in &actor.stats {
            match name.out_stat() {
                Some(stat) if stat.kind() == ValueKind::Number => {
                    state.set_stat(actor.actor, stat, *value, &mut budget)?;
                }
                _ => {
                    let set = state.world_mut().set_stat(id, *name, *value, &mut budget);
                    set.map_err(read_error)?;
                }
            }
        }
        for (hand, weapon) in Hand::ALL.into_iter().zip(&actor.weapons) {
            if let Some(weapon) = weapon {
                state.set_weapon(actor.actor, hand, Some(weapon.clone()), &mut budget)?;
            }
        }
        for (hand, range) in Hand::ALL.into_iter().zip(actor.weapon_ranges) {
            if let Some(range) = range {
                state.set_weapon_range(actor.actor, hand, range)?;
            }
        }
    }
    let present = |actor| checkpoint.actors.iter().any(|entry| entry.actor == actor);
    for (from, link, to) in LINKS {
        if present(from) && present(to) {
            state.link(from, link, to, &mut budget)?;
        }
    }
    let skill = checkpoint
        .skill
        .as_ref()
        .map(|skill| add_skill(&mut state, skill, &present, &mut budget))
        .transpose()?;
    Ok(Injected {
        state,
        budget,
        skill,
    })
}

/// The links between the env's actors, as `initEnv` and `buildActiveSkill` set them.
const LINKS: [(ActorRef, ActorLink, ActorRef); 6] = [
    (ActorRef::Player, ActorLink::Enemy, ActorRef::Enemy),
    (ActorRef::Enemy, ActorLink::Enemy, ActorRef::Player),
    (ActorRef::Enemy, ActorLink::Player, ActorRef::Player),
    (ActorRef::Player, ActorLink::Player, ActorRef::Player),
    (ActorRef::Minion, ActorLink::Parent, ActorRef::Player),
    (ActorRef::Minion, ActorLink::Enemy, ActorRef::Enemy),
];

/// Adds `skill` with its ModList layers, the outermost first under the actor's ModDb.
fn add_skill(
    state: &mut State,
    skill: &SkillCheckpoint,
    present: &impl Fn(ActorRef) -> bool,
    budget: &mut RequestBudget,
) -> Result<SkillRef, CheckpointError> {
    if !present(skill.actor) {
        return Err(CheckpointError::SkillActor { actor: skill.actor });
    }
    let mut store = state.mod_db(skill.actor)?;
    for layer in skill.layers.iter().rev() {
        let child = state
            .world_mut()
            .add_child_store(store, StoreClass::ModList, budget);
        store = child.map_err(|source| CalcError::ModDb {
            stage: None,
            source,
        })?;
        fill(state, store, layer, budget)?;
    }
    if skill.layers.is_empty() {
        return Err(CheckpointError::NoSkillLayer);
    }
    let added = state.push_skill(skill.actor, skill.id.clone(), store, budget)?;
    if let Some(calc) = &skill.calc {
        state.set_skill_calc(&added, SkillCalc::from(calc), budget)?;
    }
    Ok(added)
}

/// Adds `layer`'s mods, conditions and multipliers to `store`.
fn fill(
    state: &mut State,
    store: StoreId,
    layer: &Layer,
    budget: &mut RequestBudget,
) -> Result<(), CalcError> {
    let world = state.world_mut();
    let filled = layer
        .mods
        .iter()
        .try_for_each(|modifier| world.add_mod(store, modifier.clone(), budget))
        .and_then(|()| {
            layer
                .conditions
                .iter()
                .try_for_each(|(var, value)| world.set_condition(store, *var, *value, budget))
        })
        .and_then(|()| {
            layer
                .multipliers
                .iter()
                .try_for_each(|(var, value)| world.set_multiplier(store, *var, *value, budget))
        });
    filled.map_err(|source| CalcError::ModDb {
        stage: None,
        source,
    })
}

impl Injected {
    /// The injected state.
    #[must_use]
    pub fn state(&self) -> &State {
        &self.state
    }

    /// The injected skill, if the checkpoint has one.
    #[must_use]
    pub fn skill(&self) -> Option<&SkillRef> {
        self.skill.as_ref()
    }

    /// The context for running `invocation` of `stage` on the injected state.
    pub fn ctx<'a>(&'a mut self, stage: &dyn Stage, invocation: &'a InvocationId) -> StageCtx<'a> {
        StageCtx::new(&mut self.state, &mut self.budget, stage, invocation)
    }

    /// The state read back as a checkpoint, in [`Checkpoint::canonical`] order. A state built
    /// from a checkpoint and not changed since reads back as that checkpoint's canonical form.
    ///
    /// # Errors
    ///
    /// [`CheckpointError::Skills`] when the state holds more than one skill;
    /// [`CheckpointError::Calc`] when a store cannot be read.
    pub fn checkpoint(&self) -> Result<Checkpoint, CheckpointError> {
        let state = &self.state;
        let world = state.world();
        let mut actors = Vec::new();
        for actor in state.actors() {
            let mut layers = Vec::new();
            let mut store = Some(state.mod_db(actor)?);
            while let Some(at) = store {
                let mods = world
                    .buckets(at)
                    .map_err(read_error)?
                    .flat_map(|(_, bucket)| bucket.cloned())
                    .collect();
                layers.push(vars(state, at, mods)?);
                store = world.parent_of(at).map_err(read_error)?;
            }
            let stats = world
                .stats(state.actor_id(actor)?)
                .map_err(read_error)?
                .map(|(name, value)| (*name, value))
                .collect();
            let weapons = Hand::ALL.map(|hand| state.weapon(actor, hand).ok().flatten().cloned());
            let weapon_ranges =
                Hand::ALL.map(|hand| state.weapon_range(actor, hand).ok().flatten());
            actors.push(ActorCheckpoint {
                actor,
                layers,
                stats,
                weapons,
                weapon_ranges,
            });
        }
        let skill = match state.skills() {
            [] => None,
            [skill] => {
                let mut layers = Vec::new();
                let mod_db = state.mod_db(skill.actor())?;
                let mut store = skill.mod_list();
                while store != mod_db {
                    let mods = world.list_mods(store).map_err(read_error)?.to_vec();
                    layers.push(vars(state, store, mods)?);
                    let parent = world.parent_of(store).map_err(read_error)?;
                    store = parent.ok_or(CheckpointError::NoSkillLayer)?;
                }
                let index = SkillRef {
                    index: 0,
                    id: skill.id().clone(),
                };
                let calc = match state.skill_calc(&index) {
                    Ok(calc) => Some(SkillCalcCheckpoint::from(calc)),
                    Err(CalcError::NoSkillCalc) => None,
                    Err(err) => return Err(err.into()),
                };
                Some(SkillCheckpoint {
                    id: skill.id().clone(),
                    actor: skill.actor(),
                    layers,
                    calc,
                })
            }
            skills => return Err(CheckpointError::Skills(skills.len())),
        };
        Ok(Checkpoint { actors, skill }.canonical())
    }
}

/// The layer of `store` holding `mods` and the store's own conditions and multipliers.
fn vars(state: &State, store: StoreId, mods: Vec<Modifier>) -> Result<Layer, CalcError> {
    let world = state.world();
    let conditions = world.conditions(store).map_err(read_error)?;
    let multipliers = world.multipliers(store).map_err(read_error)?;
    Ok(Layer {
        mods,
        conditions: conditions.map(|(var, value)| (*var, value)).collect(),
        multipliers: multipliers.map(|(var, value)| (*var, value)).collect(),
    })
}

fn read_error(source: tc_moddb::Error) -> CalcError {
    CalcError::ModDb {
        stage: None,
        source,
    }
}

impl Checkpoint {
    /// The checkpoint in a canonical order, which two equal states share: actors as
    /// [`ActorRef`] orders them, a ModDb's mods by the bytes of their PoB name and then of their
    /// canon encoding, a ModList's mods by the bytes of their canon encoding (the order of
    /// docs/design/crosscheck.md §7.6), and conditions, multipliers and stats by PoB name.
    #[must_use]
    pub fn canonical(mut self) -> Self {
        self.actors.sort_by_key(|actor| actor.actor);
        for actor in &mut self.actors {
            for layer in &mut actor.layers {
                layer
                    .mods
                    .sort_by_cached_key(|modifier| (modifier.name.to_pob(), canon_bytes(modifier)));
                layer.sort_vars();
            }
            actor
                .stats
                .sort_by(|a, b| by_name(a.0.pob_name(), b.0.pob_name()));
        }
        if let Some(skill) = &mut self.skill {
            for layer in &mut skill.layers {
                layer.mods.sort_by_cached_key(canon_bytes);
                layer.sort_vars();
            }
            if let Some(calc) = &mut skill.calc {
                calc.cfg.sort();
                calc.hands
                    .iter_mut()
                    .flatten()
                    .for_each(CfgCheckpoint::sort);
            }
        }
        self
    }
}

impl Layer {
    fn sort_vars(&mut self) {
        self.conditions
            .sort_by(|a, b| by_name(a.0.pob_name(), b.0.pob_name()));
        self.multipliers
            .sort_by(|a, b| by_name(a.0.pob_name(), b.0.pob_name()));
    }
}

/// The canon encoding of `modifier`, whose bytes order the mods of a canonical layer.
fn canon_bytes(modifier: &Modifier) -> String {
    canon::encode(&CanonValue::from(modifier))
}

fn by_name(a: &str, b: &str) -> Ordering {
    a.as_bytes().cmp(b.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::OutStat;

    fn modifier(name: &str, value: u8) -> Modifier {
        let json = format!(
            r#"{{"flags":0,"keywordFlags":0,"name":"{name}","type":"BASE","value":{value}}}"#
        );
        Modifier::try_from(&canon::decode(json.as_bytes()).unwrap()).unwrap()
    }

    fn layer(mods: &[(&str, u8)], condition: &str, multiplier: &str) -> Layer {
        Layer {
            mods: mods
                .iter()
                .map(|(name, value)| modifier(name, *value))
                .collect(),
            conditions: vec![(VarId::from_pob(condition), true)],
            multipliers: vec![(VarId::from_pob(multiplier), 2.0)],
        }
    }

    fn checkpoint() -> Checkpoint {
        let actor = |actor, layers, stats| ActorCheckpoint {
            actor,
            layers,
            stats,
            weapons: [None, None],
            weapon_ranges: [None, None],
        };
        let player = layer(&[("Mana", 3), ("Life", 2), ("Life", 1)], "Moving", "Rage");
        let setup = layer(&[("Life", 9)], "Setup", "Setup");
        let life = (OutputName::from_pob("Life"), 82.0);
        let armour = (OutputName::from_pob("Armour"), 5.0);
        let mut player = actor(ActorRef::Player, vec![player, setup], vec![life, armour]);
        let mace = WeaponSource {
            attack_rate: Some(1.45),
            ..WeaponSource::default()
        };
        player.weapons = [Some(mace), None];
        player.weapon_ranges = [Some(13.0), None];
        Checkpoint {
            actors: vec![
                actor(
                    ActorRef::Enemy,
                    vec![layer(&[], "Shocked", "Wither")],
                    vec![armour],
                ),
                player,
            ],
            skill: Some(SkillCheckpoint {
                id: SkillId::new("BoneshatterPlayer").unwrap(),
                actor: ActorRef::Player,
                layers: vec![
                    layer(&[], "Skill", "Stages"),
                    layer(&[("Damage", 2), ("Life", 1)], "Parent", "Hits"),
                ],
                calc: Some(calc()),
            }),
        }
    }

    fn cfg(conditions: &[(&str, bool)]) -> CfgCheckpoint {
        let mut skill = SkillCfg::default();
        skill.name = Some("Boneshatter".into());
        CfgCheckpoint {
            flags: ModFlags::from_bits_retain(5),
            keyword_flags: Some(KeywordFlags::from_bits_retain(3)),
            skill,
            conditions: conditions
                .iter()
                .map(|(var, value)| (VarId::from_pob(var), *value))
                .collect(),
        }
    }

    fn calc() -> SkillCalcCheckpoint {
        let mut data = SkillData::default();
        data.set("CritChance", tc_core::model::ModValue::Str("100".into()))
            .unwrap();
        SkillCalcCheckpoint {
            flags: SkillFlags::from_iter(["attack", "weapon1Attack"]),
            data,
            cfg: cfg(&[("Skill", true), ("Other", false)]),
            hands: [
                Some(cfg(&[("MainHandAttack", true), ("Skill", false)])),
                None,
            ],
            supports: Box::new([SupportGem {
                skill: "SupportShockPlayer".into(),
                colour: Some(tc_data::Colour::Blue),
                level: 2.0,
                quality: Some(0.0),
            }]),
        }
    }

    fn precision() -> Precision {
        Precision::new(2).unwrap()
    }

    #[test]
    fn an_injected_checkpoint_reads_back_as_its_canonical_form() {
        let injected = ctx_from_checkpoint(&checkpoint(), precision()).unwrap();
        let canonical = checkpoint().canonical();
        assert_eq!(injected.checkpoint().unwrap(), canonical);
        let actors: Vec<ActorRef> = canonical.actors.iter().map(|a| a.actor).collect();
        assert_eq!(actors, [ActorRef::Player, ActorRef::Enemy]);
        let names: Vec<String> = canonical
            .actors
            .first()
            .unwrap()
            .layers
            .first()
            .unwrap()
            .mods
            .iter()
            .map(|m| m.name.to_pob())
            .collect();
        assert_eq!(names, ["Life", "Life", "Mana"]);
        let state = injected.state();
        assert_eq!(
            state.resolve(ActorRef::Player, ActorLink::Enemy),
            Some(ActorRef::Enemy)
        );
        let skill = state.skill(injected.skill().unwrap()).unwrap();
        assert_eq!(skill.id().as_str(), "BoneshatterPlayer");
        assert!(
            state
                .condition(ActorRef::Player, &VarId::from_pob("Moving"))
                .unwrap()
        );
        let stats = state.stats(ActorRef::Player).unwrap();
        assert_eq!(stats.get(OutStat::Life), Some(82.0));
        let mace = state.weapon(ActorRef::Player, Hand::MainHand).unwrap();
        assert_eq!(mace.unwrap().attack_rate, Some(1.45));
        let calc = state.skill_calc(injected.skill().unwrap()).unwrap();
        let main = calc.hand_cfg(Hand::MainHand).unwrap();
        let mut held: Vec<_> = main
            .skill_conditions()
            .map(|(var, value)| (var.pob_name(), value))
            .collect();
        held.sort_unstable();
        assert_eq!(
            held,
            [("MainHandAttack", true), ("Other", false), ("Skill", false)]
        );
    }

    fn decoded(json: &str) -> Modifier {
        Modifier::try_from(&canon::decode(json.as_bytes()).unwrap()).unwrap()
    }

    const TAGGED: &str = r##"{"#1":{"type":"Condition","var":"Moving"},"flags":0,"keywordFlags":0,"name":"Mana","type":"BASE","value":1}"##;
    const ARMOUR: &str = r#"{"flags":0,"keywordFlags":0,"name":"Armour","type":"BASE","value":3}"#;
    const LIFE_10: &str = r#"{"flags":0,"keywordFlags":0,"name":"Life","type":"BASE","value":10}"#;
    const LIFE_9: &str = r#"{"flags":0,"keywordFlags":0,"name":"Life","type":"BASE","value":9}"#;

    fn mods_checkpoint(mods: &[&str]) -> Checkpoint {
        let layer = || Layer {
            mods: mods.iter().map(|json| decoded(json)).collect(),
            conditions: Vec::new(),
            multipliers: Vec::new(),
        };
        Checkpoint {
            actors: vec![ActorCheckpoint {
                actor: ActorRef::Player,
                layers: vec![layer()],
                stats: Vec::new(),
                weapons: [None, None],
                weapon_ranges: [None, None],
            }],
            skill: Some(SkillCheckpoint {
                id: SkillId::new("BoneshatterPlayer").unwrap(),
                actor: ActorRef::Player,
                layers: vec![layer()],
                calc: None,
            }),
        }
        .canonical()
    }

    fn encoded(mods: &[Modifier]) -> Vec<String> {
        mods.iter()
            .map(|modifier| canon::encode(&CanonValue::from(modifier)))
            .collect()
    }

    #[test]
    fn canonical_sorts_mod_list_layers_by_canon_bytes_and_mod_db_layers_by_name_then_canon_bytes() {
        let canonical = mods_checkpoint(&[LIFE_9, ARMOUR, LIFE_10, TAGGED]);
        let skill = &canonical.skill.as_ref().unwrap().layers[0];
        assert_eq!(encoded(&skill.mods), [TAGGED, ARMOUR, LIFE_10, LIFE_9]);
        let mod_db = &canonical.actors[0].layers[0];
        assert_eq!(encoded(&mod_db.mods), [ARMOUR, LIFE_10, LIFE_9, TAGGED]);
    }

    #[test]
    fn canonical_is_the_same_for_every_mod_order() {
        let want = mods_checkpoint(&[TAGGED, ARMOUR, LIFE_10, LIFE_9]);
        for order in [
            [LIFE_9, LIFE_10, ARMOUR, TAGGED],
            [ARMOUR, TAGGED, LIFE_9, LIFE_10],
            [LIFE_10, LIFE_9, TAGGED, ARMOUR],
        ] {
            assert_eq!(mods_checkpoint(&order), want);
        }
    }

    #[test]
    fn a_skill_needs_its_actor_and_a_mod_list() {
        let mut orphan = checkpoint();
        orphan.actors.retain(|actor| actor.actor == ActorRef::Enemy);
        let err = ctx_from_checkpoint(&orphan, precision()).unwrap_err();
        assert!(
            matches!(
                err,
                CheckpointError::SkillActor {
                    actor: ActorRef::Player
                }
            ),
            "{err}"
        );
        let mut layerless = checkpoint();
        layerless
            .actors
            .iter_mut()
            .for_each(|actor| actor.layers.clear());
        let err = ctx_from_checkpoint(&layerless, precision()).unwrap_err();
        assert!(matches!(err, CheckpointError::NoModDb { .. }), "{err}");
        let mut bare = checkpoint();
        bare.skill.as_mut().unwrap().layers.clear();
        let err = ctx_from_checkpoint(&bare, precision()).unwrap_err();
        assert!(matches!(err, CheckpointError::NoSkillLayer), "{err}");
        let none = Checkpoint {
            skill: None,
            ..checkpoint()
        };
        let injected = ctx_from_checkpoint(&none, precision()).unwrap();
        assert!(injected.skill().is_none());
        assert_eq!(injected.checkpoint().unwrap(), none.canonical());
    }
}
