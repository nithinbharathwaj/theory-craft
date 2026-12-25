//! The engine core with toy stages: run order, occurrences, write checks, budget exhaustion,
//! actor links and determinism.

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

use tc_core::budget::{BudgetLimits, Counter, REQUEST_STAGE, RequestBudget};
use tc_core::canon;
use tc_core::model::{ActorLink, ModKind, ModName, Modifier, OutputName, VarId};
use tc_core::{ModSource, ParseResult};
use tc_engine::{
    ActorRef, CalcError, Capture, CheckpointId, Diagnostic, DiagnosticKind, Envs, Hand,
    InvocationId, LineOrigin, LineProblem, OutFamily, OutStat, PassEnv, PassKind, Progress,
    Schedule, ScheduleProblem, Scope, SkillId, Stage, StageCtx, StageId, State,
};
use tc_moddb::{Precision, QueryCfg};

const ORDER: OutStat = OutStat::Str;
const LIFE: OutStat = OutStat::Life;
const ATTRIBUTES: OutFamily = OutFamily::Attributes;
const POOLS: OutFamily = OutFamily::Pools;

/// A stage that runs a closure and declares `writes`.
struct Toy<F> {
    id: &'static str,
    writes: &'static [OutFamily],
    body: F,
}

impl<F> Stage for Toy<F>
where
    F: Fn(&mut StageCtx<'_>, &InvocationId) -> Result<(), CalcError> + Send + Sync,
{
    fn id(&self) -> StageId {
        StageId::new(self.id)
    }

    fn writes(&self) -> &'static [OutFamily] {
        self.writes
    }

    fn run(&self, ctx: &mut StageCtx<'_>, invocation: &InvocationId) -> Result<(), CalcError> {
        (self.body)(ctx, invocation)
    }
}

fn toy<F>(id: &'static str, writes: &'static [OutFamily], body: F) -> Toy<F>
where
    F: Fn(&mut StageCtx<'_>, &InvocationId) -> Result<(), CalcError> + Send + Sync,
{
    Toy { id, writes, body }
}

/// A stage that appends `digit` to the player's `Order` stat, so the stat spells the run order.
fn digit(id: &'static str, digit: f64) -> impl Stage {
    toy(id, &[ATTRIBUTES], move |ctx, _| {
        let player = ctx.state().stats(ActorRef::Player)?;
        let order = player.get(ORDER).unwrap_or(0.0);
        ctx.set_stat(ActorRef::Player, ORDER, order * 10.0 + digit)
    })
}

fn state(actors: &[ActorRef], budget: &mut RequestBudget) -> State {
    let mut state = State::new(Precision::new(2).unwrap());
    for actor in actors {
        state.add_actor(*actor, budget).unwrap();
    }
    state
}

fn envs(actors: &[ActorRef], budget: &mut RequestBudget) -> Envs {
    Envs::new(state(actors, budget))
}

fn main(envs: &Envs) -> &State {
    envs.get(PassEnv::Main)
}

fn one_pass<'s>(stages: &[&'s dyn Stage], budget: &mut RequestBudget) -> Schedule<'s> {
    let mut schedule = Schedule::new();
    schedule
        .begin_pass(PassKind::Main, PassEnv::Main, budget)
        .unwrap();
    for stage in stages {
        let scope = Scope::actor(ActorRef::Player);
        schedule.invoke(*stage, scope, budget).unwrap();
    }
    schedule.end_pass(budget).unwrap();
    schedule
}

fn order(envs: &Envs) -> Option<f64> {
    main(envs).stats(ActorRef::Player).unwrap().get(ORDER)
}

const LIFE_MOD: &str = r#"{"flags":0,"keywordFlags":0,"name":"Life","type":"BASE","value":1}"#;

/// The sum of base `Life` on `store`, run through the stage's query.
fn sum_life(ctx: &mut StageCtx<'_>, store: tc_moddb::StoreId) -> Result<f64, CalcError> {
    let life = ModName::from_pob("Life");
    let cfg = QueryCfg::default();
    ctx.query(|world, budget| world.sum(store, ModKind::Base, &cfg, &[life], budget))
}

fn decode(json: &str) -> Modifier {
    Modifier::try_from(&canon::decode(json.as_bytes()).unwrap()).unwrap()
}

#[test]
fn run_executes_stages_in_written_order_not_name_order() {
    let mut budget = RequestBudget::default();
    let (c, a, b) = (digit("c", 1.0), digit("a", 2.0), digit("b", 3.0));
    let schedule = one_pass(&[&c, &a, &b, &a], &mut budget);
    let mut envs = envs(&[ActorRef::Player], &mut budget);
    schedule.run(&mut envs, &mut budget).unwrap();
    assert_eq!(order(&envs), Some(1232.0));
}

#[test]
fn invoke_counts_occurrences_per_key_across_passes_and_skills() {
    let mut budget = RequestBudget::default();
    let mut state = state(&[ActorRef::Player], &mut budget);
    let skill = SkillId::new("MeleeUnarmedPlayer").unwrap();
    let first = state.add_skill(ActorRef::Player, skill.clone(), &mut budget);
    let second = state.add_skill(ActorRef::Player, skill, &mut budget);
    let stage = digit("defence", 1.0);
    let mut schedule = Schedule::new();
    for pass in [PassKind::Main, PassKind::FullDps, PassKind::Main] {
        schedule
            .begin_pass(pass, PassEnv::Main, &mut budget)
            .unwrap();
        let scope = Scope::actor(ActorRef::Player);
        schedule.invoke(&stage, scope, &mut budget).unwrap();
        schedule.end_pass(&mut budget).unwrap();
    }
    let main_pass = PassEnv::Main;
    schedule
        .begin_pass(PassKind::Main, main_pass, &mut budget)
        .unwrap();
    for skill in [first.unwrap(), second.unwrap()] {
        let scope = Scope::in_perform(ActorRef::Player, skill).with_hand(Hand::OffHand);
        schedule.invoke(&stage, scope, &mut budget).unwrap();
    }
    schedule.end_pass(&mut budget).unwrap();
    let ids: Vec<_> = schedule.invocations().map(ToString::to_string).collect();
    let want = [
        "defence|player|-|-|main|1",
        "defence|player|-|-|fulldps|1",
        "defence|player|-|-|main|2",
        "defence|player|MeleeUnarmedPlayer|OffHand|main|1",
        "defence|player|MeleeUnarmedPlayer|OffHand|main|2",
    ];
    assert_eq!(ids, want);
}

#[test]
fn set_stat_of_an_undeclared_family_fails_and_writes_nothing() {
    let mut budget = RequestBudget::default();
    let stage = toy("pools", &[POOLS], |ctx, _| {
        ctx.set_stat(ActorRef::Player, LIFE, 1.0)?;
        ctx.set_stat(ActorRef::Player, ORDER, 2.0)
    });
    let schedule = one_pass(&[&stage], &mut budget);
    let mut envs = envs(&[ActorRef::Player], &mut budget);
    let err = schedule.run(&mut envs, &mut budget).unwrap_err();
    assert!(matches!(
        err,
        CalcError::UndeclaredWrite { stage, family } if stage.name() == "pools" && family == ATTRIBUTES
    ));
    let stats = main(&envs).stats(ActorRef::Player).unwrap();
    assert_eq!(stats.iter().collect::<Vec<_>>(), [(LIFE, 1.0)]);
}

#[test]
fn run_over_the_step_budget_fails_before_any_stage_runs() {
    let mut budget = RequestBudget::default();
    let stage = digit("a", 1.0);
    let schedule = one_pass(&[&stage, &stage], &mut budget);
    let mut envs = envs(&[ActorRef::Player], &mut budget);
    let limits = BudgetLimits::default().with(Counter::ScheduleSteps, 3);
    let err = schedule
        .run(&mut envs, &mut RequestBudget::new(limits))
        .unwrap_err();
    let CalcError::BudgetExceeded(exceeded) = err else {
        panic!("not a budget error: {err:?}");
    };
    assert_eq!(exceeded.counter, Counter::ScheduleSteps);
    assert_eq!(exceeded.stage, REQUEST_STAGE);
    assert_eq!(order(&envs), None);
}

#[test]
fn stage_work_over_the_budget_names_the_stage_and_counter() {
    let looped = toy("loop", &[], |ctx, _| ctx.charge_iter(11));
    let queried = toy("query", &[], |ctx, _| {
        ctx.add_mod(ActorRef::Player, decode(LIFE_MOD))?;
        let store = ctx.state().mod_db(ActorRef::Player)?;
        sum_life(ctx, store).map(drop)
    });
    let grown = toy("grow", &[], |ctx, _| {
        ctx.add_mod(ActorRef::Player, decode(LIFE_MOD))
    });
    let cases: [(&dyn Stage, Counter, u64); 3] = [
        (&looped, Counter::Iterations, 10),
        (&queried, Counter::ModEvals, 0),
        (&grown, Counter::Memory, 0),
    ];
    for (stage, counter, limit) in cases {
        let mut setup = RequestBudget::default();
        let schedule = one_pass(&[stage], &mut setup);
        let mut envs = envs(&[ActorRef::Player], &mut setup);
        let mut budget = RequestBudget::new(BudgetLimits::default().with(counter, limit));
        let err = schedule.run(&mut envs, &mut budget).unwrap_err();
        let CalcError::BudgetExceeded(exceeded) = err else {
            panic!("{counter}: not a budget error: {err:?}");
        };
        assert_eq!(
            (exceeded.stage, exceeded.counter),
            (stage.id().name(), counter)
        );
        assert_eq!(budget.used(counter), 0, "{counter}");
    }
}

#[test]
fn query_errors_carry_the_stage() {
    let mut budget = RequestBudget::default();
    let stage = toy("query", &[], |ctx, _| {
        let names = vec![ModName::from_pob("Life"); 9];
        let cfg = QueryCfg::default();
        let store = ctx.state().mod_db(ActorRef::Player)?;
        ctx.query(|world, budget| world.sum(store, ModKind::Base, &cfg, &names, budget))?;
        Ok(())
    });
    let schedule = one_pass(&[&stage], &mut budget);
    let mut envs = envs(&[ActorRef::Player], &mut budget);
    let err = schedule.run(&mut envs, &mut budget).unwrap_err();
    assert!(matches!(
        err,
        CalcError::ModDb { stage: Some(stage), source: tc_moddb::Error::TooManyNames { count: 9 } }
            if stage.name() == "query"
    ));
}

#[test]
fn actor_condition_reads_the_aliased_actor_a_stage_wrote() {
    let mut budget = RequestBudget::default();
    let actors = [ActorRef::Player, ActorRef::Minion];
    let mut state = state(&actors, &mut budget);
    state
        .link(
            ActorRef::Minion,
            ActorLink::Parent,
            ActorRef::Player,
            &mut budget,
        )
        .unwrap();
    let stage = toy("routing", &[POOLS], |ctx, _| {
        ctx.set_condition(ActorRef::Player, VarId::from_pob("Shocked"), true)?;
        let tagged = r##"{"#1":{"type":"ActorCondition","actor":"parent","var":"Shocked"},"flags":0,"keywordFlags":0,"name":"Life","type":"BASE","value":7}"##;
        ctx.add_mod(ActorRef::Minion, decode(tagged))?;
        let store = ctx.state().mod_db(ActorRef::Minion)?;
        let sum = sum_life(ctx, store)?;
        ctx.set_stat(ActorRef::Minion, LIFE, sum)
    });
    let schedule = one_pass(&[&stage], &mut budget);
    let mut envs = Envs::new(state);
    schedule.run(&mut envs, &mut budget).unwrap();
    let minion = main(&envs).stats(ActorRef::Minion).unwrap();
    assert_eq!(minion.get(LIFE), Some(7.0));
}

#[test]
fn schedule_misuse_is_rejected() {
    let mut budget = RequestBudget::default();
    let stage = digit("a", 1.0);
    let problem = |result: Result<(), CalcError>| match result {
        Err(CalcError::Schedule { problem }) => problem,
        other => panic!("not a schedule problem: {other:?}"),
    };
    let mut schedule = Schedule::new();
    let scope = Scope::actor(ActorRef::Player);
    let outside = schedule.invoke(&stage, scope, &mut budget);
    assert_eq!(problem(outside), ScheduleProblem::RunOutsidePass);
    let unopened = schedule.end_pass(&mut budget);
    assert_eq!(problem(unopened), ScheduleProblem::EndOutsidePass);
    let checkpoint = CheckpointId::new("AfterDefence");
    let outside = schedule.checkpoint(checkpoint, Scope::actor(ActorRef::Player), &mut budget);
    assert_eq!(problem(outside), ScheduleProblem::RunOutsidePass);
    let env = PassEnv::Main;
    schedule
        .begin_pass(PassKind::Main, env, &mut budget)
        .unwrap();
    let nested = schedule.begin_pass(PassKind::FullDps, env, &mut budget);
    assert_eq!(problem(nested), ScheduleProblem::NestedPass);
    let mut envs = envs(&[ActorRef::Player], &mut budget);
    let unclosed = schedule.run(&mut envs, &mut budget);
    assert_eq!(problem(unclosed), ScheduleProblem::UnclosedPass);
    assert_eq!(schedule.steps().len(), 1);
}

#[test]
fn identical_runs_give_identical_results() {
    let report = toy("report", &[POOLS], |ctx, invocation| {
        let mechanic = "toy";
        ctx.diagnose(DiagnosticKind::Unsupported { mechanic })?;
        let occurrence = f64::from(invocation.occurrence.get());
        ctx.set_stat(ActorRef::Enemy, LIFE, occurrence)
    });
    let (a, b) = (digit("a", 1.0), digit("b", 2.0));
    let run = || {
        let mut budget = RequestBudget::default();
        let mut envs = envs(&[ActorRef::Enemy, ActorRef::Player], &mut budget);
        let mut schedule = Schedule::new();
        for pass in [PassKind::Main, PassKind::Main] {
            schedule
                .begin_pass(pass, PassEnv::Main, &mut budget)
                .unwrap();
            for (stage, actor) in [
                (&b as &dyn Stage, ActorRef::Player),
                (&report, ActorRef::Enemy),
            ] {
                schedule
                    .invoke(stage, Scope::actor(actor), &mut budget)
                    .unwrap();
            }
            schedule
                .invoke(&a, Scope::actor(ActorRef::Player), &mut budget)
                .unwrap();
            schedule.end_pass(&mut budget).unwrap();
        }
        schedule.run(&mut envs, &mut budget).unwrap();
        let ids: Vec<_> = schedule.invocations().map(ToString::to_string).collect();
        let state = main(&envs);
        let stats: Vec<_> = [ActorRef::Player, ActorRef::Enemy]
            .map(|actor| state.stats(actor).unwrap().iter().collect::<Vec<_>>())
            .into();
        let counters = [Counter::ScheduleSteps, Counter::ModEvals, Counter::Memory];
        let used = counters.map(|counter| budget.used(counter));
        (ids, stats, state.diagnostics().to_vec(), used)
    };
    let first = run();
    assert_eq!(first, run());
    assert_eq!(first.1, [vec![(ORDER, 2121.0)], vec![(LIFE, 2.0)]]);
    assert_eq!(first.2.len(), 2);
    assert_eq!(first.2[1].invocation.to_string(), "report|enemy|-|-|main|2");
}

#[test]
fn checkpoints_count_their_own_occurrences_apart_from_stage_runs() {
    let mut budget = RequestBudget::default();
    let mut state = state(&[ActorRef::Player, ActorRef::Enemy], &mut budget);
    let main_skill = SkillId::new("MeleeUnarmedPlayer").unwrap();
    let main_skill = state
        .add_skill(ActorRef::Player, main_skill, &mut budget)
        .unwrap();
    let defence = CheckpointId::new("AfterDefence");
    let stage = digit("AfterDefence", 1.0);
    let mut schedule = Schedule::new();
    for _ in 0..2 {
        schedule
            .begin_pass(PassKind::Main, PassEnv::Main, &mut budget)
            .unwrap();
        let enemy = Scope::in_perform(ActorRef::Enemy, main_skill.clone());
        schedule.invoke(&stage, enemy.clone(), &mut budget).unwrap();
        schedule.checkpoint(defence, enemy, &mut budget).unwrap();
        schedule.end_pass(&mut budget).unwrap();
    }
    let instances: Vec<_> = schedule.checkpoints().map(ToString::to_string).collect();
    let want = [
        "AfterDefence|enemy|MeleeUnarmedPlayer|-|main|1",
        "AfterDefence|enemy|MeleeUnarmedPlayer|-|main|2",
    ];
    assert_eq!(instances, want);
    let last_run = schedule.invocations().last().unwrap();
    assert_eq!(
        last_run.to_string(),
        "AfterDefence|enemy|MeleeUnarmedPlayer|-|main|2"
    );
    schedule.run(&mut Envs::new(state), &mut budget).unwrap();
}

/// The steps fill their first buffer of 4 while the occurrence map still has room, so the failed
/// invoke is the step push, after the count would have been taken.
#[test]
fn invoke_over_the_memory_budget_counts_no_occurrence() {
    let mut budget = RequestBudget::default();
    let (a, b, c) = (digit("a", 1.0), digit("b", 2.0), digit("c", 3.0));
    let mut schedule = Schedule::new();
    schedule
        .begin_pass(PassKind::Main, PassEnv::Main, &mut budget)
        .unwrap();
    let scope = Scope::actor(ActorRef::Player);
    for stage in [&a as &dyn Stage, &b, &c] {
        schedule.invoke(stage, scope.clone(), &mut budget).unwrap();
    }
    let mut broke = RequestBudget::new(BudgetLimits::default().with(Counter::Memory, 0));
    let err = schedule.invoke(&a, scope.clone(), &mut broke).unwrap_err();
    assert!(
        matches!(err, CalcError::BudgetExceeded(exceeded) if exceeded.counter == Counter::Memory)
    );
    schedule.invoke(&a, scope, &mut budget).unwrap();
    let last = schedule.invocations().last().unwrap();
    assert_eq!(last.to_string(), "a|player|-|-|main|2");
}

#[test]
fn run_rejects_a_skill_of_another_state() {
    let mut budget = RequestBudget::default();
    let mut other = state(&[ActorRef::Player], &mut budget);
    let id = SkillId::new("MeleeUnarmedPlayer").unwrap();
    let foreign = other.add_skill(ActorRef::Player, id, &mut budget).unwrap();
    let stage = digit("a", 1.0);
    let mut schedule = Schedule::new();
    schedule
        .begin_pass(PassKind::Main, PassEnv::Main, &mut budget)
        .unwrap();
    let scope = Scope::in_perform(ActorRef::Player, foreign);
    schedule.invoke(&stage, scope, &mut budget).unwrap();
    schedule.end_pass(&mut budget).unwrap();
    let mut envs = envs(&[ActorRef::Player], &mut budget);
    let err = schedule.run(&mut envs, &mut budget).unwrap_err();
    assert!(matches!(err, CalcError::UnknownSkill));
    assert_eq!(order(&envs), None);
}

#[test]
fn query_reads_a_skill_mod_list_and_charges_each_mod_scanned() {
    let mut budget = RequestBudget::default();
    let mut state = state(&[ActorRef::Player], &mut budget);
    let id = SkillId::new("MeleeUnarmedPlayer").unwrap();
    let skill = state.add_skill(ActorRef::Player, id, &mut budget).unwrap();
    let stage = toy("skill", &[POOLS], move |ctx, _| {
        ctx.add_mod(ActorRef::Player, decode(LIFE_MOD))?;
        ctx.add_mod(ActorRef::Player, decode(LIFE_MOD))?;
        let list = ctx.state().skill(&skill)?.mod_list();
        let sum = sum_life(ctx, list)?;
        ctx.set_stat(ActorRef::Player, LIFE, sum)
    });
    let schedule = one_pass(&[&stage], &mut budget);
    let mut envs = Envs::new(state);
    let mut run = RequestBudget::default();
    schedule.run(&mut envs, &mut run).unwrap();
    assert_eq!(
        main(&envs).stats(ActorRef::Player).unwrap().get(LIFE),
        Some(2.0)
    );
    assert_eq!(run.used(Counter::ModEvals), 2);
}

#[test]
fn set_stat_of_a_flag_fails_and_writes_nothing() {
    let mut budget = RequestBudget::default();
    let stage = toy("pools", &[POOLS], |ctx, _| {
        ctx.set_stat(ActorRef::Player, OutStat::ChaosInoculation, 1.0)
    });
    let schedule = one_pass(&[&stage], &mut budget);
    let mut envs = envs(&[ActorRef::Player], &mut budget);
    let err = schedule.run(&mut envs, &mut budget).unwrap_err();
    assert!(matches!(
        err,
        CalcError::WrongKind { stage, stat: "ChaosInoculation", expected: tc_core::stats::ValueKind::Bool }
            if stage.name() == "pools"
    ));
    assert_eq!(
        main(&envs).stats(ActorRef::Player).unwrap().iter().count(),
        0
    );
}

#[test]
fn set_stat_mirrors_every_value_into_the_outputs_get_stat_reads() {
    let mut budget = RequestBudget::default();
    let stage = toy("pools", &[POOLS, ATTRIBUTES], |ctx, _| {
        for (stat, value) in [(LIFE, 1.0), (ORDER, 2.0), (LIFE, 3.0)] {
            ctx.set_stat(ActorRef::Player, stat, value)?;
        }
        let store = ctx.state().mod_db(ActorRef::Player)?;
        let stats: Vec<_> = ctx.state().stats(ActorRef::Player)?.iter().collect();
        let cfg = QueryCfg::default();
        for (stat, value) in stats {
            let name = OutputName::from_pob(stat.pob_name());
            let mirrored = ctx.query(|world, _| world.stat(store, &name, &cfg))?;
            assert_eq!(mirrored.to_bits(), value.to_bits(), "{stat:?}");
        }
        Ok(())
    });
    let schedule = one_pass(&[&stage], &mut budget);
    let mut envs = envs(&[ActorRef::Player], &mut budget);
    schedule.run(&mut envs, &mut budget).unwrap();
    let stats: Vec<_> = main(&envs)
        .stats(ActorRef::Player)
        .unwrap()
        .iter()
        .collect();
    assert_eq!(stats, [(ORDER, 2.0), (LIFE, 3.0)]);
}

#[test]
fn query_meter_spends_only_mod_evaluations() {
    let stage = toy("meter", &[], |ctx, _| {
        ctx.query(|_, meter| Ok(meter.reserve_bytes(1)?))
    });
    let mut budget = RequestBudget::default();
    let schedule = one_pass(&[&stage], &mut budget);
    let mut envs = envs(&[ActorRef::Player], &mut budget);
    let mut run = RequestBudget::default();
    let err = schedule.run(&mut envs, &mut run).unwrap_err();
    assert!(matches!(
        err,
        CalcError::BudgetExceeded(exceeded)
            if exceeded.counter == Counter::Memory && exceeded.stage == "meter"
    ));
    assert_eq!(run.used(Counter::Memory), 0);
}

#[test]
fn add_mod_reserves_the_heap_of_the_mod_it_stores() {
    let tagged = r##"{"#1":{"type":"Condition","varList":["Shocked","Chilled"]},"flags":0,"keywordFlags":0,"name":"Life","source":"Tree:1","type":"BASE","value":7}"##;
    let modifier = decode(tagged);
    #[expect(
        clippy::redundant_clone,
        reason = "a clone's lists have no spare capacity: its bound is what each run reserves"
    )]
    let heap = u64::try_from(modifier.clone().heap_bytes()).unwrap();
    let stage = toy("grow", &[], move |ctx, _| {
        ctx.add_mod(ActorRef::Player, modifier.clone())
    });
    let mut budget = RequestBudget::default();
    let schedule = one_pass(&[&stage], &mut budget);
    let mut envs = envs(&[ActorRef::Player], &mut budget);
    let mut run = RequestBudget::default();
    schedule.run(&mut envs, &mut run).unwrap();
    assert!(run.used(Counter::Memory) > heap);
    let limits = BudgetLimits::default().with(Counter::Memory, heap - 1);
    let err = schedule
        .run(&mut envs, &mut RequestBudget::new(limits))
        .unwrap_err();
    assert!(
        matches!(err, CalcError::BudgetExceeded(exceeded) if exceeded.counter == Counter::Memory)
    );
}

/// A mod source that charges one iteration per line, then answers `Life` for `"life"`, fails
/// on `"broken"` and has no answer otherwise.
struct Source;

impl ModSource for Source {
    fn parse(
        &self,
        line: &str,
        budget: &mut RequestBudget,
    ) -> Result<Option<ParseResult>, tc_core::Error> {
        budget.charge_iter(Counter::Iterations, 1)?;
        match line {
            "life" => Ok(Some(ParseResult {
                mods: Some(vec![decode(LIFE_MOD)]),
                extra: None,
            })),
            "broken" => Err(tc_core::Error::IntKeyOutOfRange),
            _ => Ok(None),
        }
    }
}

fn parse_in_stage(
    line: &'static str,
    limits: BudgetLimits,
) -> Result<Option<ParseResult>, CalcError> {
    let answer = std::sync::Mutex::new(None);
    let stage = toy("parse", &[], |ctx, _| {
        *answer.lock().unwrap() = Some(ctx.parse(&Source, line)?);
        Ok(())
    });
    let mut budget = RequestBudget::default();
    let schedule = one_pass(&[&stage], &mut budget);
    let mut envs = envs(&[ActorRef::Player], &mut budget);
    schedule.run(&mut envs, &mut RequestBudget::new(limits))?;
    Ok(answer.into_inner().unwrap().unwrap())
}

#[test]
fn parse_answers_with_the_sources_answer() {
    let answer = parse_in_stage("life", BudgetLimits::default()).unwrap();
    assert_eq!(answer.unwrap().mods, Some(vec![decode(LIFE_MOD)]));
    assert_eq!(
        parse_in_stage("other", BudgetLimits::default()).unwrap(),
        None
    );
}

#[test]
fn parse_source_failure_carries_the_stage() {
    let err = parse_in_stage("broken", BudgetLimits::default()).unwrap_err();
    assert!(
        matches!(
            &err,
            CalcError::ModSource { stage, source: tc_core::Error::IntKeyOutOfRange }
                if *stage == StageId::new("parse")
        ),
        "{err:?}"
    );
}

#[test]
fn parse_charges_the_request_budget() {
    let limits = BudgetLimits::default().with(Counter::Iterations, 0);
    let err = parse_in_stage("life", limits).unwrap_err();
    assert!(
        matches!(&err, CalcError::BudgetExceeded(exceeded)
            if exceeded.counter == Counter::Iterations && exceeded.stage == "parse"),
        "{err:?}"
    );
}

#[test]
fn diagnose_mod_line_reserves_the_line() {
    let line = "x".repeat(4096);
    let kind = DiagnosticKind::ModLine {
        origin: LineOrigin::Custom { block: 0 },
        line: line.into(),
        problem: LineProblem::NotInSource,
    };
    let reported = kind.clone();
    let stage = toy("report", &[], move |ctx, _| ctx.diagnose(kind.clone()));
    let mut budget = RequestBudget::default();
    let schedule = one_pass(&[&stage], &mut budget);
    let mut envs = envs(&[ActorRef::Player], &mut budget);
    let mut run = RequestBudget::default();
    schedule.run(&mut envs, &mut run).unwrap();
    assert_eq!(main(&envs).diagnostics()[0].kind, reported);
    assert!(run.used(Counter::Memory) >= 4096);
    let limits = BudgetLimits::default().with(Counter::Memory, 4095);
    let err = schedule
        .run(&mut envs, &mut RequestBudget::new(limits))
        .unwrap_err();
    assert!(
        matches!(err, CalcError::BudgetExceeded(exceeded) if exceeded.counter == Counter::Memory)
    );
}

/// What a run of [`run_in_phases`] observed.
#[derive(Debug, PartialEq)]
struct Observed {
    steps: String,
    ids: Vec<String>,
    captures: Vec<Capture>,
    stats: Vec<(OutStat, f64)>,
    diagnostics: Vec<Diagnostic>,
    charged: u64,
}

/// Pushes a pass of `a`, a checkpoint, `report` (which diagnoses), `b`, `a` and a checkpoint,
/// running the steps pushed so far after the first checkpoint when `split`, then the rest.
fn run_in_phases(split: bool) -> Observed {
    let report = toy("report", &[], |ctx, _| {
        ctx.diagnose(DiagnosticKind::Unsupported { mechanic: "toy" })
    });
    let (a, b) = (digit("a", 1.0), digit("b", 2.0));
    let mut budget = RequestBudget::default();
    let mut envs = envs(&[ActorRef::Player], &mut budget);
    let mut run = RequestBudget::default();
    let mut progress = Progress::capturing();
    let player = Scope::actor(ActorRef::Player);
    let checkpoint = CheckpointId::new("AfterDefence");
    let mut schedule = Schedule::new();
    schedule
        .begin_pass(PassKind::Main, PassEnv::Main, &mut budget)
        .unwrap();
    schedule.invoke(&a, player.clone(), &mut budget).unwrap();
    schedule
        .checkpoint(checkpoint, player.clone(), &mut budget)
        .unwrap();
    if split {
        schedule
            .run_pending(&mut progress, &mut envs, &mut run)
            .unwrap();
        assert_eq!(order(&envs), Some(1.0));
    }
    for stage in [&report as &dyn Stage, &b, &a] {
        schedule.invoke(stage, player.clone(), &mut budget).unwrap();
    }
    schedule
        .checkpoint(checkpoint, player, &mut budget)
        .unwrap();
    schedule.end_pass(&mut budget).unwrap();
    let captures = if split {
        schedule
            .run_pending(&mut progress, &mut envs, &mut run)
            .unwrap();
        progress.into_captures()
    } else {
        schedule.run_captured(&mut envs, &mut run).unwrap()
    };
    let state = main(&envs);
    Observed {
        steps: format!("{:?}", schedule.steps()),
        ids: schedule.invocations().map(ToString::to_string).collect(),
        captures: captures.as_slice().to_vec(),
        stats: state.stats(ActorRef::Player).unwrap().iter().collect(),
        diagnostics: state.diagnostics().to_vec(),
        charged: run.used(Counter::ScheduleSteps),
    }
}

#[test]
fn run_pending_in_two_phases_matches_one_run() {
    let split = run_in_phases(true);
    assert_eq!(split, run_in_phases(false));
    let ids = [
        "a|player|-|-|main|1",
        "report|player|-|-|main|1",
        "b|player|-|-|main|1",
        "a|player|-|-|main|2",
    ];
    assert_eq!(split.ids, ids);
    let captured: Vec<_> = split
        .captures
        .iter()
        .map(|capture| capture.instance.to_string())
        .collect();
    let want = [
        "AfterDefence|player|-|-|main|1",
        "AfterDefence|player|-|-|main|2",
    ];
    assert_eq!(captured, want);
    assert_ne!(split.captures[0].output, split.captures[1].output);
    assert_eq!(split.stats, [(ORDER, 121.0)]);
    assert_eq!(split.diagnostics.len(), 1);
    assert_eq!(split.charged, 8);
}

#[test]
fn run_pending_with_nothing_pending_runs_and_charges_nothing() {
    let mut budget = RequestBudget::default();
    let a = digit("a", 1.0);
    let schedule = one_pass(&[&a], &mut budget);
    let mut envs = envs(&[ActorRef::Player], &mut budget);
    let mut run = RequestBudget::default();
    let mut progress = Progress::new();
    for _ in 0..2 {
        schedule
            .run_pending(&mut progress, &mut envs, &mut run)
            .unwrap();
    }
    assert_eq!(order(&envs), Some(1.0));
    assert_eq!(run.used(Counter::ScheduleSteps), 3);
    assert!(progress.into_captures().as_slice().is_empty());
}

#[test]
fn run_pending_over_the_step_budget_fails_before_any_pending_step_runs() {
    let mut budget = RequestBudget::default();
    let (a, b) = (digit("a", 1.0), digit("b", 2.0));
    let mut schedule = Schedule::new();
    schedule
        .begin_pass(PassKind::Main, PassEnv::Main, &mut budget)
        .unwrap();
    let player = Scope::actor(ActorRef::Player);
    schedule.invoke(&a, player.clone(), &mut budget).unwrap();
    let mut envs = envs(&[ActorRef::Player], &mut budget);
    let mut run = RequestBudget::new(BudgetLimits::default().with(Counter::ScheduleSteps, 3));
    let mut progress = Progress::new();
    schedule
        .run_pending(&mut progress, &mut envs, &mut run)
        .unwrap();
    schedule.invoke(&b, player, &mut budget).unwrap();
    schedule.end_pass(&mut budget).unwrap();
    let err = schedule
        .run_pending(&mut progress, &mut envs, &mut run)
        .unwrap_err();
    assert!(matches!(
        err,
        CalcError::BudgetExceeded(exceeded) if exceeded.counter == Counter::ScheduleSteps
    ));
    assert_eq!(order(&envs), Some(1.0));
    assert_eq!(run.used(Counter::ScheduleSteps), 2);
}

#[test]
fn run_captured_with_a_pass_left_open_fails_and_runs_nothing() {
    let mut budget = RequestBudget::default();
    let a = digit("a", 1.0);
    let mut schedule = Schedule::new();
    schedule
        .begin_pass(PassKind::Main, PassEnv::Main, &mut budget)
        .unwrap();
    let player = Scope::actor(ActorRef::Player);
    schedule.invoke(&a, player, &mut budget).unwrap();
    let mut envs = envs(&[ActorRef::Player], &mut budget);
    let mut run = RequestBudget::default();
    schedule
        .run_pending(&mut Progress::new(), &mut envs, &mut run)
        .unwrap();
    let err = schedule.run_captured(&mut envs, &mut run).unwrap_err();
    assert!(matches!(
        err,
        CalcError::Schedule {
            problem: ScheduleProblem::UnclosedPass
        }
    ));
    assert_eq!(order(&envs), Some(1.0));
    assert_eq!(run.used(Counter::ScheduleSteps), 2);
}
