# 0002 · Engine core: state stores and explicit schedule (M1-14)

- Status: proposed with the implementation (first commit of M1-14).
- Task: PLAN M1-14 (consumed by M1-15, M1-17 to M1-20, M1-28, M3-02, M3-08)
- Binding: ADR-0001 §5 and §6, `docs/standards/{rust,architecture}.md`, `docs/design/crosscheck.md`
  §7.1 and §7.3

## 1. Behaviour reference (PoB @ 0ed218c5)

This task adds no stage and no arithmetic; it fixes the shape PoB's env has and the keys its trace
uses.

- **Actors.** `calcs.initEnv` makes `env.player` and `env.enemy`, each with its own `modDB`, links
  `player.enemy = enemy`, `enemy.enemy = player`, and gives both `player = env.player`
  (`CalcSetup.lua:898-912`). A minion has its own `modDB` (`CalcPerform.lua:1206-1207`) and links
  `parent` and `enemy` to the player and enemy, or the reverse for an enemy's minion
  (`CalcActiveSkill.lua:968-972`). Tags reach other actors through `getActor`
  (`Classes/ModStore.lua:73-79`), which `tc_moddb::World::resolve` already implements.
- **Conditions and multipliers** live on the actor's `modDB` (`modDB.conditions`,
  `modDB.multipliers`), which `World::set_condition` and `World::set_multiplier` already hold.
- **Skill mod lists** are `ModList`s whose parent is the actor's `modDB`
  (`CalcActiveSkill.lua:510`).
- **Passes.** `calcs.buildOutput` is the `main` pass and `calcs.calcFullDPS` the `fulldps` pass,
  which runs `initEnv` and `perform` once per skill (`Calcs.lua:269`, `:506`); the per-skill cost
  cache is `skill` (`Calcs.lua:477`). The trace keys every capture by
  `(point, actor, skill, hand, pass, occurrence)` (crosscheck §7.1).

## 2. State stores (`crates/engine/src/state.rs`, `stats.rs`)

| Store | Scope | Held in |
|---|---|---|
| ModDb, conditions, multipliers | per actor | one `tc_moddb::World` per request; each actor has a main `ModDb` store |
| `SkillState` | per active skill | the skill's id, actor and `ModList` store (child of the actor's ModDb) |
| `StatStore` | per actor | typed results, keyed by output family |

- `ActorRef` is `Player | Enemy | Minion`. `State::link` writes the link into the `World`, so tags
  and the engine resolve through the same table; `State::resolve` maps the `World` actor back to
  its `ActorRef`. Two links that reach one actor give equal `ActorRef`s, and the state behind them
  is one store, never a copy.
- `SkillState` holds only what M1 keys need. Flags, cfg and weapon data per hand arrive with skill
  setup (M3-04).
- Until M1-03 generates `OutStat`, an output family is a named scalar (`OutFamily`), so a
  `StatStore` maps `OutFamily → f64`. M1-03 replaces the key with `OutStat` and keeps
  `OutStat::family()` for the write check.

## 3. Stages and the schedule (`stage.rs`, `schedule.rs`)

- `Stage` is ADR-0001 §5's trait: `id`, `writes`, `run(ctx, invocation)`. A stage reaches state
  only through `StageCtx`, which charges the budget, maps store errors to `CalcError` with the
  stage id, and **rejects a stat write whose family the stage does not declare**
  (`CalcError::UndeclaredWrite`). The check is a lookup in a short slice, so it is on in every
  build, not only in tests: native and WASM then behave the same.
- `Schedule` is an ordered list of `Step`s: `PassBegin(PassKind)`, `Run(Invocation)`, `PassEnd`.
  Steps are pushed in order and checked as they are pushed: a run outside a pass, a pass inside a
  pass, and an end without a begin are `ScheduleProblem`s; `run` rejects a pass left open.
  Nothing is sorted or derived.
- Each `Run` carries its `InvocationId` `(stage, actor, skill, hand, pass, occurrence)`, fixed at
  push time. `occurrence` counts, from 1, the runs with the same other five fields, so a repeated
  pass or a repeated stage (the attribute double evaluation, M1-18) gets 2, 3, …
- `Schedule::run` charges one `ScheduleSteps` per step before the first step, then runs the steps
  in their written order. The first error ends the run.

## 4. Ids and trace instance keys

`InvocationId` displays as a trace instance key, `stage|actor|skill|hand|pass|occurrence` with `-`
for none: `attributes|player|-|-|main|2`. The fields map 1:1:

| Ours | Trace (crosscheck §7.1) |
|---|---|
| `StageId` (a name such as `setup.tree`) | `point`; M1-15's checkpoint instances put the checkpoint here and keep the other five fields |
| `ActorRef::{Player, Enemy, Minion}` | `player`, `enemy`, `minion` |
| `SkillRef`'s skill id (granted effect id) | `skill` |
| `Hand::{MainHand, OffHand}` | `MainHand`, `OffHand` |
| `PassKind::{Main, FullDps, Skill}` | `main`, `fulldps`, `skill` |
| `occurrence` | `occurrence` |

Occurrences are counted by the key, not by the skill's position, so two skill groups with one
granted effect count 1 and 2, as PoB's trace counts them.

## 5. Request budget (`tc-core`, `budget.rs`)

- `RequestBudget::new(BudgetLimits)` meters work per `Counter` and memory in bytes, both before the
  work: `charge_iter(counter, n)` before an input-dependent loop, `reserve_bytes(n)` before growth.
  Reservations only add up, so they bound peak use from above.
- `BudgetedVec` and `BudgetedMap` reserve before they grow: a vector its new capacity, a map one
  entry per new key.
- Exhaustion is `BudgetExceeded { stage, counter }`; `stage` is the name of the stage that was
  running (`StageCtx` sets it to the stage id), or `request` outside any stage.
- Engine charges in M1-14: schedule steps, one `ModEvals` per ModDb query made through `StageCtx`,
  `Iterations` for stage and setup loops (`StageCtx::charge_iter`), and memory for mods,
  conditions, multipliers, stats, skills, schedule steps and diagnostics.

## 6. Errors and diagnostics

`CalcError` is the crate's one `#[non_exhaustive]` enum: `BudgetExceeded`, `ModDb { stage,
source }`, `UndeclaredWrite { stage, family }`, `UnknownActor`, `UnknownSkill`,
`DuplicateActor`, `Schedule { problem }`. A `Diagnostic` is `{ invocation, kind }`, recorded
through `StageCtx::diagnose` into the state, in order; it never ends the run.

## 7. Test plan

Toy stages only: the written order is the run order (each stage folds its index into one stat);
a repeated pass gives occurrence 2; an undeclared write fails; budget exhaustion of steps,
iterations and memory each return `BudgetExceeded` before the work; aliased links resolve to one
actor and a tag reads through them; two identical runs give identical stats, diagnostics and
ids; schedule misuse is rejected.

## 8. Decisions and open questions

- **Decided here:** passes do not nest (PoB's drivers nest, but the trace keys a call by its
  innermost driver only, which a flat list expresses); the write check is on in every build;
  ModDb queries are charged one unit each.
- **Q1 · Pass entry state.** ADR-0001 shows `PassBegin { kind, entry_state }`. The entry state and
  reset/restore rules come from the pass-validation traces (M3-08), so `PassBegin` holds only the
  kind until then.
- **Q2 · How does `GetStat` read the `StatStore`?** PoB's tags read `actor.output`, which the
  engine's typed `StatStore` replaces. M1-03 resolves `OutputName → OutStat`; M1-18 needs either
  a resolver the `World` calls or a mirror into `World::set_stat`. Not decided here.
- **Q3 · Several minions.** ADR-0001 names "minion *n*", but the trace has one `minion` actor
  (the main skill's). `ActorRef::Minion` has no index until a fixture needs two.
- **Q4 · Per-mod charging.** Charging each mod a query visits needs `tc-moddb` to take the
  budget; M1-28 decides whether one unit per query is enough.
