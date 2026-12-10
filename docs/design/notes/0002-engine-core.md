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
| ModDb, conditions, multipliers | per actor | one `tc_moddb::World` per env; each actor has a main `ModDb` store |
| `SkillState` | per active skill | the skill's id, actor and `ModList` store (child of the actor's ModDb) |
| `StatStore` | per actor | typed results, keyed by output family, mirrored into the `World` (§8) |

- `ActorRef` is `Player | Enemy | Minion`. `State::link` writes the link into the `World`, so tags
  and the engine resolve through the same table; `State::resolve` maps the `World` actor back to
  its `ActorRef`. Two links that reach one actor give equal `ActorRef`s, and the state behind them
  is one store, never a copy.
- `SkillState` holds only what M1 keys need. Flags, cfg and weapon data per hand arrive with skill
  setup (M3-04). A `SkillRef` names a skill by position and id; a ref the state does not hold
  fails with `UnknownSkill` when it is used. A state identity would need process-wide mutable
  state, as for `World` ids. When a second `PassEnv` lands, a `SkillRef` gains the env it was
  made in, so a ref from one env cannot name a skill of another.
- Until M1-03 generates `OutStat`, an output family is a named scalar (`OutFamily`), so a
  `StatStore` maps `OutFamily → f64`. M1-03 replaces the key with `OutStat` and keeps
  `OutStat::family()` for the write check.

## 3. Stages and the schedule (`stage.rs`, `schedule.rs`)

- `Stage` is ADR-0001 §5's trait: `id`, `writes`, `run(ctx, invocation)`. A stage reaches state
  only through `StageCtx`: its read view of the state has no `World`, so every ModDb query goes
  through `StageCtx::query`, whose queries `tc-moddb` charges per mod visited (§5). `StageCtx`
  maps store errors to `CalcError` with the stage id, and **rejects a stat write whose family
  the stage does not declare** (`CalcError::UndeclaredWrite`). The check is a lookup in a short
  slice, so it is on in every build, not only in tests: native and WASM then behave the same.
  Mod, condition and multiplier writes are not declared, so they stay unchecked until M6-01's
  effect declarations.
- `Schedule` is an ordered list of `Step`s: `PassBegin { kind, env }`, `Run`, `Checkpoint` and
  `PassEnd`. Steps are pushed in order and checked as they are pushed: a run or checkpoint
  outside a pass, a pass inside a pass, and an end without a begin are `ScheduleProblem`s; `run`
  rejects a pass left open. Nothing is sorted or derived.
- **Envs.** PoB runs the `fulldps` and `skill` passes on fresh envs while the main env stays
  live, and a nested `skill` pass resumes `main` afterwards. A `PassBegin` names its `PassEnv`,
  and `Schedule::run` takes the set of envs, one `State` each, so a later pass can resume an env
  an earlier one left. Only `PassEnv::Main` exists in M1; the fresh envs, and the reset and
  restore rules between passes, come from the pass-validation traces in M3-08.
- Each `Run` carries its `InvocationId` `(stage, actor, skill, hand, pass, occurrence)` and each
  `Checkpoint` its `CheckpointInstance` `(checkpoint, actor, skill, hand, pass, occurrence)`, both
  fixed at push time. Each kind counts its own occurrences, from 1, among the steps of the same
  kind with the same other five fields, as `trace.lua` counts captures per capture-point key
  (`Session:capture_actor`). So a repeated pass or stage (the attribute double evaluation, M1-18)
  gets 2, 3, … Occurrences count within one fixture run, so a request builds **one** `Schedule`.
- `Schedule::run` charges one `ScheduleSteps` per step before the first step, then runs the steps
  in their written order. The first error ends the run. Checkpoint steps record nothing yet:
  M1-15 emits their instances.

## 4. Ids and trace instance keys

`InvocationId` and `CheckpointInstance` display as a trace instance key,
`point|actor|skill|hand|pass|occurrence` with `-` for none, for example
`attributes|player|MeleeUnarmedPlayer|-|main|2`. The fields map 1:1:

| Ours | Trace (crosscheck §7.1) |
|---|---|
| `StageId` or `CheckpointId` | `point` (a checkpoint, through `checkpoint_map.toml`) |
| `ActorRef::{Player, Enemy, Minion}` | `player`, `enemy`, `minion` |
| `SkillRef`'s skill id (granted effect id) | `skill` |
| `Hand::{MainHand, OffHand}` | `MainHand`, `OffHand` |
| `PassKind::{Main, FullDps, Skill}` | `main`, `fulldps`, `skill` |
| `occurrence` | `occurrence` |

**The skill field.** `trace.lua` (`Session:enter`) gives a call the skill it was passed, else its
actor's main skill, else, for a call without an actor (`calcs.perform`), the player's main skill;
`initEnv` and the drivers have none. A `perform` call captures one instance per actor, so the
enemy's and minion's perform-level instances carry the **player's** main skill. The schedule
writes this with `Scope::in_perform(actor, main)`, where `main` is the skill the trace would
record; setup stages, which run inside `initEnv`, use `Scope::actor(actor)`, giving `-`.

Occurrences are counted by the key, not by the skill's position, so two skill groups with one
granted effect count 1 and 2, as PoB's trace counts them. A `SkillId` is checked as the trace
checks one: not empty, not `-`, and without `|` or control characters.

## 5. Request budget (`tc-core` `budget`, `tc-moddb`)

- `RequestBudget::new(BudgetLimits)` meters work per `Counter` and memory in bytes, both before the
  work: `charge_iter(counter, n)` before an input-dependent loop, `reserve_bytes(n)` before growth.
  Reservations only add up, so they bound peak use from above.
- `reserve_vec` and `reserve_map` grow a `Vec` or `HashMap` to at least double its capacity, and
  reserve the whole new buffer first: a vector its exact size, a map the largest table std may
  allocate for it. The old and new buffers that coexist while a container reallocates are then
  covered. `BudgetedVec` is built on `reserve_vec`, and `BudgetedMap` is a sorted `BudgetedVec`.
  None is `Clone`, and overwriting a value reserves nothing.
- `tc-moddb` takes the budget: every `World` mutation reserves its growth (actors, stores,
  links, mod buckets, conditions, multipliers, outputs) before it happens, and every query charges
  `ModEvals` for each mod it scans, before scanning, nested tag queries included; ReplaceMod,
  ConvertMod and MergeMod charge their scans to `Iterations`. A mod's own heap belongs to
  whoever built it: `Modifier::heap_bytes` bounds it (tags and payloads, source, string, function
  and table values, nested mods), `StageCtx::add_mod` reserves it before storing the mod, and
  `add_db` reserves it for each copy. `StageCtx::query` hands its closure a meter scoped to the
  call, which holds only the request's remaining `ModEvals`.
- Exhaustion is `BudgetExceeded { stage, counter }`; `stage` is the name of the stage that was
  running (`Schedule::run` sets it to the stage id), or `request` outside any stage.
- Engine charges in M1-14: schedule steps, `Iterations` for stage and setup loops
  (`StageCtx::charge_iter`), and memory for skills, schedule steps, occurrences, results and
  diagnostics. A counting-allocator test bounds peak memory of a mod loop, a tagged-mod loop with
  the limit just above a doubling, and a condition loop by the limit plus a fixed overhead.

## 6. Errors and diagnostics

`CalcError` is the crate's one `#[non_exhaustive]` enum: `BudgetExceeded`, `ModDb { stage,
source }`, `UndeclaredWrite { stage, family }`, `UnknownActor`, `UnknownSkill`, `InvalidSkillId`,
`DuplicateActor`, `Schedule { problem }`. A `Diagnostic` is `{ invocation, kind }`, recorded
through `StageCtx::diagnose` into the state, in order; it never ends the run.

## 7. Test plan

Toy stages only: the written order is the run order (each stage folds its index into one stat);
a repeated pass gives occurrence 2, for runs and checkpoints separately; an undeclared write
fails; budget exhaustion of steps, iterations, mod evaluations and memory each return
`BudgetExceeded` before the work; aliased links resolve to one actor and a tag reads through
them; the `World`'s outputs equal the `StatStore`; two identical runs give identical stats,
diagnostics and ids; schedule misuse is rejected; a counting allocator bounds peak memory.

## 8. Decisions and open questions

- **Decided here:** passes do not nest (PoB's drivers nest, but the trace keys a call by its
  innermost driver only, which a flat list expresses; a `skill` pass inside `main` is
  `PassEnd`, the `skill` pass, then `main` again on the same env); the write check is on in every
  build; queries are charged per mod scanned.
- **`GetStat` reads a mirror (decided in review).** PoB's tags read `actor.output`, which the
  typed `StatStore` replaces. `StageCtx::set_stat` also writes the value into the `World`'s
  outputs, reserving its memory, so tags read what stages wrote. Until M1-03, the mirror's key is
  `OutputName::from_pob(family.name())`; M1-03 swaps in its `OutStat → OutputName` mapping. The
  mirror must cover every stat a tag reads before any stage whose keys depend on such a tag lands
  (for example `ManaRegen` `PerStat` `Mana`, `CalcSetup.lua:984`).
- **Q1 · Pass entry state.** ADR-0001 shows `PassBegin { kind, entry_state }`. `PassBegin` names
  its env instead (§3); the entry state, fresh envs and reset/restore rules come from the
  pass-validation traces (M3-08).
- **Q3 · Several minions.** ADR-0001 names "minion *n*", but the trace has one `minion` actor
  (the main skill's). `ActorRef::Minion` has no index until a fixture needs two.
