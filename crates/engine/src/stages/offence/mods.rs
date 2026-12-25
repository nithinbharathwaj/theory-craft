//! The ModDb queries the offence stages make on a skill's mod list or an actor's ModDb, with a
//! selected cfg.

// Behaviour reference: Modules/CalcTools.lua calcLib.mod, calcLib.mods, calcLib.val @ 868135ae

use std::mem::size_of;
use std::slice;

use tc_core::calc::scaler::Scaler;
use tc_core::model::{ModKind, ModName, ModValue, Numeral, OutputName, VarId};
use tc_core::stats::OutStat;
use tc_moddb::calc::calc_val;
use tc_moddb::{ModLookup, StoreId};

use crate::stages::perform::unmodelled::{MECHANIC, chain_reads};
use crate::{ActorRef, CalcError, CfgSel, DiagnosticKind, SkillRef, StageCtx};

/// The stores and names one invocation has queried, each scanned once for mods that read what an
/// unmodelled perform step sets, and whether such a read has been reported.
#[derive(Debug, Default)]
pub(crate) struct Scanned {
    names: Vec<(StoreId, ModName)>,
    reported: bool,
}

/// One store an offence stage queries: a skill's mod list or an actor's ModDb.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Mods {
    store: StoreId,
}

impl Mods {
    /// Reports [`MECHANIC`] once per invocation, when a name of `names` this invocation has not
    /// queried on this store before has a mod, along the store chain, that reads a variable an
    /// unmodelled perform step sets (design note 0004 §6). A state captured from PoB holds those.
    fn check(self, ctx: &mut StageCtx<'_>, names: &[ModName]) -> Result<(), CalcError> {
        if ctx.state().is_captured() {
            return Ok(());
        }
        for name in names {
            let scanned = ctx.scanned_mut();
            let seen = |(store, held): &(StoreId, ModName)| *store == self.store && held == name;
            if scanned.reported {
                return Ok(());
            }
            if scanned.names.iter().any(seen) {
                continue;
            }
            ctx.reserve_bytes(size_of::<(StoreId, ModName)>())?;
            ctx.scanned_mut().names.push((self.store, name.clone()));
            if ctx.query(|world, budget| chain_reads(world, self.store, name, budget))? {
                ctx.scanned_mut().reported = true;
                ctx.diagnose(DiagnosticKind::Unsupported { mechanic: MECHANIC })?;
            }
        }
        Ok(())
    }

    /// `skill`'s mod list, `skillModList`.
    pub(crate) fn skill(ctx: &StageCtx<'_>, skill: &SkillRef) -> Result<Self, CalcError> {
        let store = ctx.state().skill(skill)?.mod_list();
        Ok(Self { store })
    }

    /// `actor`'s main ModDb.
    pub(crate) fn actor(ctx: &StageCtx<'_>, actor: ActorRef) -> Result<Self, CalcError> {
        let store = ctx.state().mod_db(actor)?;
        Ok(Self { store })
    }

    /// `store:Sum(kind, cfg, names…)`.
    pub(crate) fn sum(
        self,
        ctx: &mut StageCtx<'_>,
        kind: ModKind,
        cfg: CfgSel<'_>,
        names: &[ModName],
    ) -> Result<f64, CalcError> {
        self.check(ctx, names)?;
        ctx.query_store(self.store, cfg, |world, store, cfg, budget| {
            world.sum(store, kind, cfg, names, budget)
        })
    }

    /// `store:More(cfg, names…)`.
    pub(crate) fn more(
        self,
        ctx: &mut StageCtx<'_>,
        cfg: CfgSel<'_>,
        names: &[ModName],
    ) -> Result<f64, CalcError> {
        self.check(ctx, names)?;
        ctx.query_store(self.store, cfg, |world, store, cfg, budget| {
            world.more(store, cfg, names, budget)
        })
    }

    /// `calcLib.mods(store, cfg, names…)`: the INC sum, then the More product.
    pub(crate) fn scaler(
        self,
        ctx: &mut StageCtx<'_>,
        cfg: CfgSel<'_>,
        names: &[ModName],
    ) -> Result<Scaler, CalcError> {
        self.check(ctx, names)?;
        ctx.query_store(self.store, cfg, |world, store, cfg, budget| {
            let increased = world.sum(store, ModKind::Inc, cfg, names, budget)?;
            Ok(Scaler::new(
                increased,
                world.more(store, cfg, names, budget)?,
            ))
        })
    }

    /// `calcLib.mod(store, cfg, names…)`.
    pub(crate) fn modifier(
        self,
        ctx: &mut StageCtx<'_>,
        cfg: CfgSel<'_>,
        names: &[ModName],
    ) -> Result<f64, CalcError> {
        self.scaler(ctx, cfg, names).map(Scaler::factor)
    }

    /// `calcLib.val(store, name, cfg)`.
    pub(crate) fn val(
        self,
        ctx: &mut StageCtx<'_>,
        cfg: CfgSel<'_>,
        name: &ModName,
    ) -> Result<f64, CalcError> {
        self.check(ctx, slice::from_ref(name))?;
        ctx.query_store(self.store, cfg, |world, store, cfg, budget| {
            calc_val(world, store, name, cfg, budget)
        })
    }

    /// `store:Flag(cfg, names…)`.
    pub(crate) fn flag(
        self,
        ctx: &mut StageCtx<'_>,
        cfg: CfgSel<'_>,
        names: &[ModName],
    ) -> Result<bool, CalcError> {
        self.check(ctx, names)?;
        ctx.query_store(self.store, cfg, |world, store, cfg, budget| {
            world.flag(store, cfg, names, budget)
        })
    }

    /// `store:Max(cfg, names…)`: the largest value, if any.
    pub(crate) fn max(
        self,
        ctx: &mut StageCtx<'_>,
        cfg: CfgSel<'_>,
        names: &[ModName],
    ) -> Result<Option<f64>, CalcError> {
        self.check(ctx, names)?;
        ctx.query_store(self.store, cfg, |world, store, cfg, budget| {
            world.max(store, cfg, names, budget)
        })
    }

    /// `store:GetCondition(var, cfg)`, reading `Condition:<var>` flags too; `None` for nil.
    pub(crate) fn condition(
        self,
        ctx: &mut StageCtx<'_>,
        cfg: CfgSel<'_>,
        var: &VarId,
    ) -> Result<Option<bool>, CalcError> {
        self.check(ctx, &[ModName::Condition(*var)])?;
        ctx.query_store(self.store, cfg, |world, store, cfg, budget| {
            world.condition(store, var, cfg, ModLookup::VarsAndMods, budget)
        })
    }

    /// `store:Override(cfg, names…)`, of whatever Lua type it holds.
    pub(crate) fn override_value(
        self,
        ctx: &mut StageCtx<'_>,
        cfg: CfgSel<'_>,
        names: &[ModName],
    ) -> Result<Option<ModValue>, CalcError> {
        self.check(ctx, names)?;
        ctx.query_store(self.store, cfg, |world, store, cfg, budget| {
            let value = world.override_value(store, cfg, names, budget)?;
            Ok(value.map(std::borrow::Cow::into_owned))
        })
    }

    /// `store:List(cfg, names…)`, in PoB's order.
    pub(crate) fn list(
        self,
        ctx: &mut StageCtx<'_>,
        cfg: CfgSel<'_>,
        names: &[ModName],
    ) -> Result<Vec<ModValue>, CalcError> {
        self.check(ctx, names)?;
        ctx.query_store(self.store, cfg, |world, store, cfg, budget| {
            let values = world.list(store, cfg, names, budget)?;
            Ok(values
                .into_iter()
                .map(std::borrow::Cow::into_owned)
                .collect())
        })
    }
}

/// `actor.output[name]` when it is a number: a typed stat, or a stat the state holds by name.
pub(crate) fn actor_number(
    ctx: &StageCtx<'_>,
    actor: ActorRef,
    name: &str,
) -> Result<Option<f64>, CalcError> {
    if let Some(stat) = OutStat::from_pob(name) {
        return Ok(ctx.state().stats(actor)?.get(stat));
    }
    let state = ctx.state();
    let id = state.actor_id(actor)?;
    let name = OutputName::from_pob(name);
    let mut stats = state.world().stats(id).map_err(|source| CalcError::ModDb {
        stage: None,
        source,
    })?;
    Ok(stats
        .find(|(held, _)| **held == name)
        .map(|(_, value)| value))
}

/// A value PoB does arithmetic on: a number, or a numeral string as Lua converts it.
pub(crate) fn lua_number(value: &ModValue) -> Option<f64> {
    match value {
        ModValue::Number(number) => Some(*number),
        ModValue::Str(text) => Numeral::new(text).map(|numeral| numeral.value()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use std::num::NonZeroU32;

    use tc_core::budget::RequestBudget;
    use tc_core::canon;
    use tc_core::model::{Modifier, VarId};
    use tc_moddb::{Precision, QueryCfg};

    use super::*;
    use crate::{
        DiagnosticKind, InvocationId, OutFamily, PassKind, SkillCalc, SkillData, SkillFlags,
        SkillId, Stage, StageId, State,
    };

    struct Probe;

    impl Stage for Probe {
        fn id(&self) -> StageId {
            StageId::new("offence.probe")
        }

        fn writes(&self) -> &'static [OutFamily] {
            &[]
        }

        fn run(&self, _: &mut StageCtx<'_>, _: &InvocationId) -> Result<(), CalcError> {
            Ok(())
        }
    }

    fn modifier(name: &str, kind: &str, value: &str, tags: &str) -> Modifier {
        let json = format!(
            r#"{{{tags}"flags":0,"keywordFlags":0,"name":"{name}","type":"{kind}","value":{value}}}"#
        );
        Modifier::try_from(&canon::decode(json.as_bytes()).unwrap()).unwrap()
    }

    /// A player with one skill whose cfg holds `Cond` and whose mod list holds `mods`.
    fn state(mods: &[Modifier]) -> (State, SkillRef) {
        let mut budget = RequestBudget::default();
        let mut state = State::new(Precision::new(2).unwrap());
        state.add_actor(ActorRef::Player, &mut budget).unwrap();
        let id = SkillId::new("Probe").unwrap();
        let skill = state.add_skill(ActorRef::Player, id, &mut budget).unwrap();
        let mut cfg = QueryCfg::table();
        cfg.set_skill_condition(VarId::from_pob("Cond"), true);
        let calc = SkillCalc::new(
            SkillFlags::default(),
            SkillData::default(),
            cfg,
            [None, None],
        );
        state.set_skill_calc(&skill, calc, &mut budget).unwrap();
        let store = state.skill(&skill).unwrap().mod_list();
        for modifier in mods {
            let world = state.world_mut();
            world.add_mod(store, modifier.clone(), &mut budget).unwrap();
        }
        (state, skill)
    }

    fn with_ctx<T>(mods: &[Modifier], run: impl FnOnce(&mut StageCtx<'_>, &SkillRef) -> T) -> T {
        let (mut state, skill) = state(mods);
        in_ctx(&mut state, &skill, run)
    }

    /// Runs `run` in a new invocation on `state`.
    fn in_ctx<T>(
        state: &mut State,
        skill: &SkillRef,
        run: impl FnOnce(&mut StageCtx<'_>, &SkillRef) -> T,
    ) -> T {
        let mut budget = RequestBudget::default();
        let invocation = InvocationId {
            stage: Probe.id(),
            actor: ActorRef::Player,
            skill: Some(skill.clone()),
            hand: None,
            pass: PassKind::Main,
            occurrence: NonZeroU32::MIN,
        };
        let mut ctx = StageCtx::new(state, &mut budget, &Probe, &invocation);
        run(&mut ctx, skill)
    }

    /// The `perform.charges_misc_buffs` reports.
    fn unmodelled(state: &State) -> usize {
        let kinds = state
            .diagnostics()
            .iter()
            .map(|diagnostic| &diagnostic.kind);
        let unmodelled = |kind: &&DiagnosticKind| matches!(kind, DiagnosticKind::Unsupported { mechanic } if *mechanic == MECHANIC);
        kinds.filter(unmodelled).count()
    }

    const COND: &str = r##""#1":{"type":"Condition","var":"Cond"},"##;

    fn names(name: &str) -> [ModName; 1] {
        [ModName::from_pob(name)]
    }

    #[test]
    fn sum_reads_the_skill_cfg_conditions_and_nil_does_not() {
        let mods = [
            modifier("Damage", "BASE", "3", COND),
            modifier("Damage", "BASE", "2", ""),
        ];
        with_ctx(&mods, |ctx, skill| {
            let mods = Mods::skill(ctx, skill).unwrap();
            let damage = names("Damage");
            let sum = |ctx: &mut StageCtx<'_>, cfg| mods.sum(ctx, ModKind::Base, cfg, &damage);
            assert_eq!(sum(ctx, CfgSel::Skill(skill)).unwrap(), 5.0);
            assert_eq!(sum(ctx, CfgSel::Nil).unwrap(), 2.0);
            let given = QueryCfg::table();
            assert_eq!(sum(ctx, CfgSel::Given(&given)).unwrap(), 2.0);
        });
    }

    #[test]
    fn more_scaler_modifier_and_val_follow_calc_lib() {
        let mods = [
            modifier("Damage", "INC", "50", ""),
            modifier("Damage", "MORE", "20", ""),
            modifier("Damage", "BASE", "10", ""),
        ];
        with_ctx(&mods, |ctx, skill| {
            let mods = Mods::skill(ctx, skill).unwrap();
            let damage = names("Damage");
            let cfg = CfgSel::Skill(skill);
            assert_eq!(mods.more(ctx, cfg, &damage).unwrap(), 1.2);
            assert_eq!(
                mods.scaler(ctx, cfg, &damage).unwrap(),
                Scaler::new(50.0, 1.2)
            );
            assert_eq!(
                mods.modifier(ctx, cfg, &damage).unwrap(),
                Scaler::new(50.0, 1.2).factor()
            );
            assert_eq!(mods.val(ctx, cfg, &damage[0]).unwrap(), 18.0);
        });
    }

    #[test]
    fn flag_max_override_and_list_read_the_store() {
        let mods = [
            modifier("Flagged", "FLAG", "true", COND),
            modifier("Top", "MAX", "4", ""),
            modifier("Top", "MAX", "7", ""),
            modifier("Over", "OVERRIDE", r#""100""#, ""),
            modifier("Items", "LIST", "1", ""),
            modifier("Items", "LIST", "2", ""),
        ];
        with_ctx(&mods, |ctx, skill| {
            let mods = Mods::skill(ctx, skill).unwrap();
            let cfg = CfgSel::Skill(skill);
            assert!(mods.flag(ctx, cfg, &names("Flagged")).unwrap());
            assert!(!mods.flag(ctx, CfgSel::Nil, &names("Flagged")).unwrap());
            assert_eq!(mods.max(ctx, cfg, &names("Top")).unwrap(), Some(7.0));
            assert_eq!(mods.max(ctx, cfg, &names("None")).unwrap(), None);
            let over = mods.override_value(ctx, cfg, &names("Over")).unwrap();
            assert_eq!(over, Some(ModValue::Str("100".into())));
            let list = mods.list(ctx, cfg, &names("Items")).unwrap();
            assert_eq!(list, [ModValue::Number(1.0), ModValue::Number(2.0)]);
        });
    }

    #[test]
    fn actor_queries_the_main_mod_db() {
        with_ctx(&[], |ctx, _| {
            ctx.add_mod(ActorRef::Player, modifier("Life", "BASE", "9", ""))
                .unwrap();
            let mods = Mods::actor(ctx, ActorRef::Player).unwrap();
            let sum = mods.sum(ctx, ModKind::Base, CfgSel::Nil, &names("Life"));
            assert_eq!(sum.unwrap(), 9.0);
            assert!(Mods::actor(ctx, ActorRef::Enemy).is_err());
        });
    }

    #[test]
    fn lua_number_reads_numbers_and_numeral_strings_only() {
        assert_eq!(lua_number(&ModValue::Number(2.5)), Some(2.5));
        assert_eq!(lua_number(&ModValue::Str("100".into())), Some(100.0));
        assert_eq!(lua_number(&ModValue::Str("x".into())), None);
        assert_eq!(lua_number(&ModValue::Bool(true)), None);
    }

    const POWER_CHARGES: &str = r##""#1":{"type":"Multiplier","var":"PowerCharge"},"##;

    #[test]
    fn a_skill_mod_reading_power_charges_reports_once_per_invocation_unless_captured() {
        let mods = [
            modifier("Damage", "BASE", "1", POWER_CHARGES),
            modifier("Speed", "INC", "1", POWER_CHARGES),
        ];
        let (mut state, skill) = state(&mods);
        for invocation in 1..=2 {
            in_ctx(&mut state, &skill, |ctx, skill| {
                let mods = Mods::skill(ctx, skill).unwrap();
                let cfg = CfgSel::Skill(skill);
                mods.sum(ctx, ModKind::Base, cfg, &names("Damage")).unwrap();
                mods.more(ctx, cfg, &names("Damage")).unwrap();
                mods.scaler(ctx, cfg, &names("Speed")).unwrap();
            });
            assert_eq!(unmodelled(&state), invocation);
        }
        state.mark_captured();
        in_ctx(&mut state, &skill, |ctx, skill| {
            let mods = Mods::skill(ctx, skill).unwrap();
            let damage = names("Damage");
            mods.more(ctx, CfgSel::Nil, &damage).unwrap();
        });
        assert_eq!(unmodelled(&state), 2);
    }

    #[test]
    fn a_skill_mod_reading_the_level_multiplier_reports_nothing() {
        let level = r##""#1":{"type":"Multiplier","var":"Level"},"##;
        let mods = [modifier("Damage", "BASE", "1", level)];
        let (mut state, skill) = state(&mods);
        in_ctx(&mut state, &skill, |ctx, skill| {
            let mods = Mods::skill(ctx, skill).unwrap();
            let damage = names("Damage");
            mods.sum(ctx, ModKind::Base, CfgSel::Skill(skill), &damage)
                .unwrap();
        });
        assert_eq!(unmodelled(&state), 0);
    }

    #[test]
    fn an_enemy_mod_reading_shocked_reports_under_an_enemy_query_only() {
        let (mut state, skill) = state(&[]);
        state
            .add_actor(ActorRef::Enemy, &mut RequestBudget::default())
            .unwrap();
        let shocked = r##""#1":{"type":"Condition","var":"Shocked"},"##;
        in_ctx(&mut state, &skill, |ctx, skill| {
            let resist = modifier("FireResist", "BASE", "10", shocked);
            ctx.add_mod(ActorRef::Enemy, resist).unwrap();
            let name = names("FireResist");
            let skill_mods = Mods::skill(ctx, skill).unwrap();
            skill_mods
                .sum(ctx, ModKind::Base, CfgSel::Nil, &name)
                .unwrap();
            assert_eq!(unmodelled(ctx.state()), 0);
            let enemy = Mods::actor(ctx, ActorRef::Enemy).unwrap();
            enemy.sum(ctx, ModKind::Base, CfgSel::Nil, &name).unwrap();
        });
        assert_eq!(unmodelled(&state), 1);
    }

    struct Queries;

    impl Stage for Queries {
        fn id(&self) -> StageId {
            StageId::new("offence.queries")
        }

        fn writes(&self) -> &'static [OutFamily] {
            &[]
        }

        fn run(&self, ctx: &mut StageCtx<'_>, at: &InvocationId) -> Result<(), CalcError> {
            let skill = at.skill.as_ref().unwrap();
            let names =
                ["Speed", "Damage", "CritChance", "DamageGainAsRandom"].map(ModName::from_pob);
            for mods in [Mods::skill(ctx, skill)?, Mods::actor(ctx, ActorRef::Enemy)?] {
                for kind in [ModKind::Base, ModKind::Inc] {
                    mods.sum(ctx, kind, CfgSel::Nil, &names)?;
                }
            }
            Ok(())
        }
    }

    #[test]
    fn setup_alone_gives_no_reads_of_unmodelled_variables() {
        let golden = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/crosscheck/golden/L4");
        let minimal = br#"<PathOfBuilding2><Build level="1" targetVersion="0_1"/><Tree activeSpec="1"><Spec treeVersion="1_0" classInternalId="1" ascendancyInternalId="" nodes=""/></Tree></PathOfBuilding2>"#;
        let fixtures = [
            "port-skills-flicker-strike-power-charges-monk-l50",
            "pass-dual-wield-maces-warrior-l50",
        ];
        let xmls = fixtures.map(|name| std::fs::read(golden.join(name).join("build.xml")).unwrap());
        for xml in xmls.iter().map(Vec::as_slice).chain([minimal.as_slice()]) {
            let (data, budget) = (&*crate::test_data::DATA, &mut RequestBudget::default());
            let build =
                tc_build::Build::from_xml(xml, &tc_build::Limits::default(), budget).unwrap();
            let setup = crate::setup::resolve(&build, data, budget).unwrap();
            let env = crate::CalcEnv::new(&build, data, &setup).unwrap();
            let stages = crate::setup::SetupStages::new(&build, data, &setup, &env, data.oracle());
            let mut state = crate::setup::new_state(data, budget).unwrap();
            let skill = state
                .add_skill(ActorRef::Player, SkillId::new("Probe").unwrap(), budget)
                .unwrap();
            let mut schedule = crate::Schedule::new();
            schedule
                .begin_pass(PassKind::Main, crate::PassEnv::Main, budget)
                .unwrap();
            stages.push(&mut schedule, budget).unwrap();
            schedule
                .invoke(
                    &Queries,
                    crate::Scope::in_perform(ActorRef::Player, skill),
                    budget,
                )
                .unwrap();
            schedule.end_pass(budget).unwrap();
            let mut envs = crate::Envs::new(state);
            schedule.run(&mut envs, budget).unwrap();
            assert_eq!(unmodelled(envs.get(crate::PassEnv::Main)), 0);
        }
    }
}
