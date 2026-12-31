//! The rebuild of the Full DPS env after a round: every actor's own ModDb wiped, then the setup
//! stages that write it again, with each skill's data re-derived in the slot of the skill setup
//! (docs/design/notes/0030-full-dps-passes.md §2, §4).

// Behaviour reference: src/Modules/CalcSetup.lua wipeEnv (lines 463-488), calcs.initEnv
// (lines 2764-2793) @ 60e8e7c4b

use tc_core::model::{ModName, ModValue, TableKey, VarId};

use super::Setups;
use super::skills::{set_mote_multipliers, set_support_gems};
use crate::{
    ActorRef, CalcError, CfgSel, DiagnosticKind, InvocationId, OutFamily, SkillRef, Stage,
    StageCtx, StageId,
};

/// The condition a wipe keeps on the player, as the skill setup that sets it does not run again.
const HOLLOW_PALM: &str = "HollowPalm";

/// The `skillData` keys a re-derivation takes from the table it replaces, set or not.
const KEPT_KEYS: [&str; 10] = [
    "manaReservationPercent",
    "cooldown",
    "storedUses",
    "CritChance",
    "attackTime",
    "attackSpeedMultiplier",
    "additionalAttackTime",
    "soulPreventionDuration",
    "totemLevel",
    "damageEffectiveness",
];

/// The mechanic of a `SkillData` mod whose value is not a `{ key, value }` table with a string
/// key and a number, boolean or string value.
const SKILL_DATA_ENTRY: &str = "skills.skill_data_entry";

/// `setup.wipe`: empties the player's, the enemy's and any minion's own ModDb of its mods,
/// conditions and multipliers, keeping the player's `HollowPalm` condition.
#[derive(Debug)]
pub(super) struct Wipe;

impl Stage for Wipe {
    fn id(&self) -> StageId {
        StageId::new("setup.wipe")
    }

    fn writes(&self) -> &'static [OutFamily] {
        &[]
    }

    fn run(&self, ctx: &mut StageCtx<'_>, _: &InvocationId) -> Result<(), CalcError> {
        let hollow_palm = VarId::from_pob(HOLLOW_PALM);
        let player = ActorRef::Player;
        for actor in [player, ActorRef::Enemy] {
            if ctx.state().cache_db(actor)?.is_none() {
                return Err(CalcError::NoCache { actor });
            }
        }
        let own = ctx.state().mod_db(player)?;
        let held = ctx.state().world().own_condition(own, &hollow_palm);
        let kept = held.map_err(|source| CalcError::ModDb {
            stage: None,
            source,
        })? == Some(true);
        for actor in [ActorRef::Player, ActorRef::Enemy, ActorRef::Minion] {
            if ctx.state().mod_db(actor).is_ok() {
                ctx.wipe_mod_db(actor)?;
            }
        }
        if kept {
            ctx.set_condition(player, hollow_palm, true)?;
        }
        Ok(())
    }
}

/// `setup.skill_data`: re-derives the data of each skill of the actor from the `SkillData` mods
/// of the actor's ModDb, then of the skill's current mod list, with the kept keys taken from
/// the data it replaces; then sets the virtuous mote multipliers and the support gem counts
/// again.
#[derive(Debug)]
pub(super) struct SkillDataStage<'d> {
    /// The resolved setups, whose mote counts of the state's key the stage reads.
    pub(super) setups: &'d Setups<'d>,
}

impl Stage for SkillDataStage<'_> {
    fn id(&self) -> StageId {
        StageId::new("setup.skill_data")
    }

    fn writes(&self) -> &'static [OutFamily] {
        &[]
    }

    fn run(&self, ctx: &mut StageCtx<'_>, invocation: &InvocationId) -> Result<(), CalcError> {
        let actor = invocation.actor;
        let count = ctx.state().skills().len();
        ctx.charge_iter(count)?;
        let mut unreadable = false;
        for index in 0..count {
            let Some(skill) = ctx.state().skill_ref(index) else {
                continue;
            };
            let calculated = ctx.state().skill_calc(&skill).is_ok();
            if ctx.state().skill(&skill)?.actor() == actor && calculated {
                unreadable |= rederive(ctx, actor, &skill)?;
            }
        }
        if unreadable {
            let mechanic = SKILL_DATA_ENTRY;
            ctx.diagnose(DiagnosticKind::Unsupported { mechanic })?;
        }
        let skills = ctx.setup(self.setups)?.skills();
        set_mote_multipliers(ctx, actor, skills.motes())?;
        set_support_gems(ctx, actor, skills)
    }
}

/// Replaces `skill`'s data with its `SkillData` mods, read with its cfg on `actor`'s ModDb and
/// then on its mod list, each setting its key in turn, and the kept keys of the data it had.
/// Returns whether a mod's value was not an entry skill data can hold, which it skipped.
fn rederive(ctx: &mut StageCtx<'_>, actor: ActorRef, skill: &SkillRef) -> Result<bool, CalcError> {
    let names = [ModName::from_pob("SkillData")];
    let cfg = CfgSel::Skill(skill);
    let mod_db = ctx.state().mod_db(actor)?;
    let mut values = ctx.list_owned(mod_db, cfg, &names)?;
    let list = ctx.state().skill(skill)?.mod_list();
    values.extend(ctx.list_owned(list, cfg, &names)?);
    let old = ctx.take_skill_data(skill)?;
    ctx.charge_iter(values.len())?;
    let mut unreadable = false;
    for value in values {
        let Some((key, value)) = entry(&value) else {
            unreadable = true;
            continue;
        };
        match value {
            Some(value) => ctx.set_skill_data(skill, key, value.clone())?,
            None => ctx.remove_skill_data(skill, key)?,
        }
    }
    for key in KEPT_KEYS {
        match old.get(key) {
            Some(value) => ctx.set_skill_data(skill, key, value.clone())?,
            None => ctx.remove_skill_data(skill, key)?,
        }
    }
    Ok(unreadable)
}

/// The key and the value, `None` for `nil`, of a `SkillData` mod's value, if it is a table with
/// a string key and a value skill data can hold.
fn entry(value: &ModValue) -> Option<(&str, Option<&ModValue>)> {
    let ModValue::Table(table) = value else {
        return None;
    };
    let Some(ModValue::Str(key)) = table.get(&TableKey::Str("key".into())) else {
        return None;
    };
    match table.get(&TableKey::Str("value".into())) {
        None => Some((key, None)),
        Some(value @ (ModValue::Number(_) | ModValue::Bool(_) | ModValue::Str(_))) => {
            Some((key, Some(value)))
        }
        Some(_) => None,
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;

    use tc_build::{Build, Limits};
    use tc_core::RequestBudget;
    use tc_core::canon::{self, CanonValue};
    use tc_core::model::{ModKind, Modifier};
    use tc_moddb::{QueryCfg, StoreId};

    use super::super::{SetupStages, Setups, new_state, resolve};
    use super::*;
    use crate::test_data::DATA;
    use crate::{EnvSetup, Envs, PassEnv, PassKind, Schedule, Scope, SkillCalc, SkillData, State};

    type Contents = (
        Vec<(String, Vec<String>)>,
        Vec<(&'static str, bool)>,
        Vec<(&'static str, f64)>,
    );

    /// What `store` itself holds: its mods by name, each name's in order, its conditions and its
    /// multipliers, each sorted by name.
    fn contents(state: &State, store: StoreId) -> Contents {
        let world = state.world();
        let mut mods: Vec<(String, Vec<String>)> = (world.buckets(store).unwrap())
            .map(|(name, bucket)| {
                let bucket = bucket.map(|m| canon::encode(&CanonValue::from(m)));
                (name.to_pob(), bucket.collect())
            })
            .collect();
        mods.sort();
        let mut conditions: Vec<_> = (world.conditions(store).unwrap())
            .map(|(var, set)| (var.pob_name(), set))
            .collect();
        conditions.sort_by_key(|&(name, _)| name);
        let mut multipliers: Vec<_> = (world.multipliers(store).unwrap())
            .map(|(var, value)| (var.pob_name(), value))
            .collect();
        multipliers.sort_by_key(|&(name, _)| name);
        (mods, conditions, multipliers)
    }

    /// Each actor's own ModDb and cache, and each skill's base list.
    fn stores(state: &State) -> Vec<Contents> {
        let mut stores = Vec::new();
        for actor in [ActorRef::Player, ActorRef::Enemy] {
            let own = state.mod_db(actor).unwrap();
            let cache = state.write_db(actor, crate::DbLayer::Cache).unwrap();
            assert_ne!(own, cache);
            stores.extend([contents(state, own), contents(state, cache)]);
        }
        let lists = state.skills().iter().flat_map(|skill| {
            let mods = state.world().list_mods(skill.base_list()).unwrap();
            mods.iter().map(|m| canon::encode(&CanonValue::from(m)))
        });
        stores.push((vec![("lists".into(), lists.collect())], vec![], vec![]));
        stores
    }

    fn life(value: f64) -> Modifier {
        let json = format!(
            r#"{{"flags":0,"keywordFlags":0,"name":"Life","type":"BASE","value":{value}}}"#
        );
        Modifier::try_from(&canon::decode(json.as_bytes()).unwrap()).unwrap()
    }

    fn skill_data(json: &str) -> Modifier {
        let json = format!(
            r#"{{"flags":0,"keywordFlags":0,"name":"SkillData","type":"LIST","value":{json}}}"#
        );
        Modifier::try_from(&canon::decode(json.as_bytes()).unwrap()).unwrap()
    }

    /// What a round leaves in the env: a mod, a condition and a multiplier in each actor's own
    /// ModDb, and a skill's data with an offence write and a kept key.
    struct Round;

    impl Stage for Round {
        fn id(&self) -> StageId {
            StageId::new("round")
        }

        fn writes(&self) -> &'static [OutFamily] {
            &[]
        }

        fn run(&self, ctx: &mut StageCtx<'_>, _: &InvocationId) -> Result<(), CalcError> {
            let var = VarId::from_pob("RoundVar");
            for actor in [ActorRef::Player, ActorRef::Enemy] {
                ctx.add_mod(actor, life(7.0))?;
                ctx.set_condition(actor, var, true)?;
                ctx.set_multiplier(actor, var, 3.0)?;
            }
            let skill = ctx.state().skill_ref(0).unwrap();
            let calc = SkillCalc::new(
                crate::SkillFlags::default(),
                SkillData::default(),
                QueryCfg::default(),
                [None, None],
            );
            ctx.set_skill_calc(&skill, calc)?;
            ctx.set_skill_data(&skill, "radius", ModValue::Number(5.0))?;
            ctx.set_skill_data(&skill, "attackTime", ModValue::Number(2.0))
        }
    }

    fn sorceress() -> Build {
        sorceress_with("")
    }

    /// The two-skill sorceress fixture's build, with `custom` as its custom mod text.
    fn sorceress_with(custom: &str) -> Build {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/crosscheck/golden/L4");
        let path = dir.join("pass-fulldps-two-skills-sorceress-l50/build.xml");
        let block = r#"<CustomModifierBlock enabled="true" title="Default">"#;
        let xml = fs::read_to_string(path).unwrap();
        let xml = xml.replacen(block, &format!("{block}{custom}"), 1);
        Build::from_xml(
            xml.as_bytes(),
            &Limits::default(),
            &mut RequestBudget::default(),
        )
        .unwrap()
    }

    /// The envs after setup of `build` in the Full DPS env, then the steps `then` appends.
    fn full_dps(
        build: &Build,
        then: impl for<'s> FnOnce(&'s SetupStages<'s>, &mut Schedule<'s>, &mut RequestBudget),
    ) -> Envs {
        let budget = &mut RequestBudget::default();
        let resolved = resolve(build, &DATA, DATA.oracle(), budget).unwrap();
        let setups = Setups::new(resolved, budget).unwrap();
        let setup = SetupStages::new(build, &DATA, &setups, DATA.oracle());
        let mut schedule = Schedule::new();
        (schedule.begin_pass(PassKind::FullDps, PassEnv::FullDps, budget)).unwrap();
        setup.push(&mut schedule, budget).unwrap();
        then(&setup, &mut schedule, budget);
        schedule.end_pass(budget).unwrap();
        let main = State::new(tc_moddb::Precision::new(2).unwrap());
        let mut envs = Envs::new(main);
        envs.set_full_dps(new_state(&DATA, EnvSetup::FULL_DPS, budget).unwrap());
        schedule.run(&mut envs, budget).unwrap();
        envs
    }

    #[test]
    fn rebuild_after_a_round_leaves_every_store_as_a_fresh_full_dps_env_has_it() {
        let build = sorceress();
        let fresh = full_dps(&build, |_, _, _| {});
        let fresh = fresh.get(PassEnv::FullDps).unwrap();
        let rebuilt = full_dps(&build, |setup, schedule, budget| {
            let scope = Scope::actor(ActorRef::Player);
            schedule.invoke(&Round, scope, budget).unwrap();
            setup.push_rebuild(schedule, budget).unwrap();
        });
        let rebuilt = rebuilt.get(PassEnv::FullDps).unwrap();

        assert_eq!(stores(rebuilt), stores(fresh));
        let player = fresh
            .write_db(ActorRef::Player, crate::DbLayer::Cache)
            .unwrap();
        let cfg = QueryCfg::default();
        let str = [ModName::from_pob("Str")];
        let budget = &mut RequestBudget::default();
        let own = fresh.mod_db(ActorRef::Player).unwrap();
        let world = fresh.world();
        assert!(
            world
                .has_mod(player, ModKind::Base, &cfg, &str, budget)
                .unwrap()
        );
        let in_own = (world.buckets(own).unwrap()).any(|(name, _)| name.to_pob() == "Str");
        assert!(!in_own);
        let skill = rebuilt.skill_ref(0).unwrap();
        let data = &rebuilt.skill_calc(&skill).unwrap().data;
        assert_eq!(data.get("radius"), None);
        assert_eq!(data.number("attackTime"), Some(2.0));
    }

    /// A round's skill data and `SkillData` mods: the actor's in its cache, which a wipe keeps.
    struct DataRound;

    impl Stage for DataRound {
        fn id(&self) -> StageId {
            StageId::new("data_round")
        }

        fn writes(&self) -> &'static [OutFamily] {
            &[]
        }

        fn layer(&self) -> crate::DbLayer {
            crate::DbLayer::Cache
        }

        fn run(&self, ctx: &mut StageCtx<'_>, _: &InvocationId) -> Result<(), CalcError> {
            let player = ActorRef::Player;
            for json in [
                r#"{"key":"duration","value":2}"#,
                r#"{"key":"area","value":1}"#,
            ] {
                ctx.add_mod(player, skill_data(json))?;
            }
            let skill = ctx.state().skill_ref(0).unwrap();
            for json in [
                r#"{"key":"area","value":4}"#,
                r#"{"key":"gone","value":1}"#,
                r#"{"key":"gone"}"#,
                r#"{"key":"cooldown","value":3}"#,
                r#"{"key":"attackTime","value":9}"#,
                r#"{"value":1}"#,
                r#"{"key":"table","value":{"a":1}}"#,
            ] {
                ctx.add_skill_mod(&skill, skill_data(json))?;
            }
            let mut data = SkillData::default();
            data.set("radius", ModValue::Number(5.0)).unwrap();
            data.set("attackTime", ModValue::Number(2.0)).unwrap();
            let flags = crate::SkillFlags::default();
            let calc = SkillCalc::new(flags, data, QueryCfg::default(), [None, None]);
            ctx.set_skill_calc(&skill, calc)
        }
    }

    /// The `HollowPalm` condition and another in the player's own ModDb.
    struct Palm;

    impl Stage for Palm {
        fn id(&self) -> StageId {
            StageId::new("palm")
        }

        fn writes(&self) -> &'static [OutFamily] {
            &[]
        }

        fn run(&self, ctx: &mut StageCtx<'_>, _: &InvocationId) -> Result<(), CalcError> {
            for name in [HOLLOW_PALM, "RoundVar"] {
                ctx.set_condition(ActorRef::Player, VarId::from_pob(name), true)?;
            }
            Ok(())
        }
    }

    #[test]
    fn rebuild_rederives_skill_data_from_its_mods_and_old_kept_keys_and_keeps_hollow_palm() {
        let build = sorceress();
        let envs = full_dps(&build, |setup, schedule, budget| {
            let scope = Scope::actor(ActorRef::Player);
            schedule.invoke(&DataRound, scope.clone(), budget).unwrap();
            schedule.invoke(&Palm, scope, budget).unwrap();
            setup.push_rebuild(schedule, budget).unwrap();
        });
        let state = envs.get(PassEnv::FullDps).unwrap();
        let skill = state.skill_ref(0).unwrap();
        let data = &state.skill_calc(&skill).unwrap().data;
        let keys: Vec<_> = data
            .iter()
            .map(|(key, value)| (key, value.clone()))
            .collect();
        let number = ModValue::Number;
        assert_eq!(
            keys,
            [
                ("LightningMax", number(20.0)),
                ("LightningMin", number(1.0)),
                ("area", number(1.0)),
                ("attackTime", number(2.0)),
                ("duration", number(2.0)),
            ]
        );
        let unsupported: Vec<_> = (state.diagnostics().iter())
            .filter(|d| {
                d.kind
                    == DiagnosticKind::Unsupported {
                        mechanic: SKILL_DATA_ENTRY,
                    }
            })
            .map(|d| d.invocation.to_string())
            .collect();
        assert_eq!(unsupported, ["setup.skill_data|player|-|-|fulldps|1"]);
        let own = state.mod_db(ActorRef::Player).unwrap();
        let hollow_palm = VarId::from_pob(HOLLOW_PALM);
        let conditions = &contents(state, own).1;
        assert!(conditions.contains(&(hollow_palm.pob_name(), true)));
        assert!(!conditions.iter().any(|&(name, _)| name == "RoundVar"));
    }

    #[test]
    fn each_cache_stage_writes_only_the_cache_and_an_own_stage_only_the_mod_db() {
        let build = sorceress_with("+20 to maximum Life\n");
        let budget = &mut RequestBudget::default();
        let resolved = resolve(&build, &DATA, DATA.oracle(), budget).unwrap();
        let setups = Setups::new(resolved, budget).unwrap();
        let setup = SetupStages::new(&build, &DATA, &setups, DATA.oracle());
        let (player, enemy) = (ActorRef::Player, ActorRef::Enemy);
        let (cached, own) = (crate::DbLayer::Cache, crate::DbLayer::Own);
        let cases: [(&dyn Stage, ActorRef, crate::DbLayer); 10] = [
            (&setup.class_attributes, player, cached),
            (&setup.base_mods, player, cached),
            (&setup.level, player, cached),
            (&setup.character, player, cached),
            (&setup.base_mods, enemy, cached),
            (&setup.enemy, enemy, cached),
            (&setup.config, player, cached),
            (&setup.config, enemy, cached),
            (&setup.custom_mods, player, cached),
            (&setup.tree, player, own),
        ];
        let empty: Contents = (vec![], vec![], vec![]);
        for (stage, actor, layer) in cases {
            let mut schedule = Schedule::new();
            (schedule.begin_pass(PassKind::FullDps, PassEnv::FullDps, budget)).unwrap();
            schedule.invoke(stage, Scope::actor(actor), budget).unwrap();
            schedule.end_pass(budget).unwrap();
            let mut envs = Envs::new(State::new(tc_moddb::Precision::new(2).unwrap()));
            envs.set_full_dps(new_state(&DATA, EnvSetup::FULL_DPS, budget).unwrap());
            schedule.run(&mut envs, budget).unwrap();
            let state = envs.get(PassEnv::FullDps).unwrap();
            let mod_db = contents(state, state.mod_db(actor).unwrap());
            let cache = contents(state, state.cache_db(actor).unwrap().unwrap());
            let (written, untouched) = if layer == cached {
                (cache, mod_db)
            } else {
                (mod_db, cache)
            };
            let id = (stage.id(), actor);
            assert_ne!(written, empty, "{id:?} wrote nothing to its layer");
            assert_eq!(untouched, empty, "{id:?} wrote the other layer");
        }
        let mut no_cache = Envs::new(new_state(&DATA, EnvSetup::MAIN, budget).unwrap());
        let mut schedule = Schedule::new();
        (schedule.begin_pass(PassKind::Main, PassEnv::Main, budget)).unwrap();
        setup.push_rebuild(&mut schedule, budget).unwrap();
        schedule.end_pass(budget).unwrap();
        let wiped = schedule.run(&mut no_cache, budget);
        assert!(matches!(
            wiped,
            Err(CalcError::NoCache {
                actor: ActorRef::Player
            })
        ));
    }
}
