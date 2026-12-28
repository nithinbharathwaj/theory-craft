# 0015 · Offence in production: env inputs, the per-skill schedule and Full DPS (M3-16)

- Status: proposed; implemented by M3-16 (`m3-16a` onwards).
- Task: PLAN M3-16; consumed by M5-16 (minion offence), M5-32 (multi-skill Full DPS) and the
  web app
- Requires: M3-07 (the skill mod list and `SkillCalc`, design notes 0013 and 0014), M3-09 to
  M3-15 (the offence stages, design note 0010), M2-30 (gear), M3-24 (the offence slices)
- Amends: design note 0010 §3 rule 5 (last sentence) and §7.7 (the per-perform skill list),
  both moved to M5-32 (§7)
- Binding: ADR-0001 §4 and §5, `docs/standards/architecture.md`, design notes 0002 and 0010,
  `docs/design/crosscheck.md` §5.1, §6, §7.3 and §9.7

## 1. Behaviour reference (PoB @ 868135ae)

| What | Where |
|---|---|
| The main output: `initEnv`, one `perform`, then the Full DPS totals written into it, then (MAIN only) the per-skill cost checks and the `Spec:*` totals | `Modules/Calcs.lua:508-575` (`buildOutput`; `SkillDPS`, `FullDPS`, `FullDotDPS` at `:517-519`) |
| Full DPS: per Full DPS active skill, in `activeSkillList` order, a `perform` on a CALCULATOR env, the harvested fields, the merge, the named entries, the DoT cap, culling | `Calcs.lua:152-205` (`captureFields`, `mergeFullDPSPass`), `:271-476` (`calcFullDPS`) |
| An entry's name and count | `Modules/CalcActiveSkill.lua:268-283`, `Modules/CalcDefence.lua:148-171` |
| The env inputs: mode, class, enemy level, buff mode | `Modules/CalcSetup.lua:879-891`, `:944-967`; `Classes/ConfigTab.lua:1189-1195` |
| The weapon data | `CalcSetup.lua:2187-2219` |
| A perform: keystones, a fresh skill list per skill, then player offence and, with a minion, minion defence and offence | `Modules/CalcPerform.lua:1403-1425`, `:3741-3752` |
| Offence's entry: the stat set's flags by mode, the early return of a disabled skill | `Modules/CalcOffence.lua:670-697` |
| Who sets the attack hand flags: only `buildActiveSkillModList` | `CalcActiveSkill.lua:182`, `:527-581` |

MAIN and CALCULATOR differ only in UI bookkeeping, the trigger cache (`CalcPerform.lua:30`), the
party export (`:1431`) and skipped EHP (`:3652`, `:3661`): all M5 features that M3 diagnoses.
CALCS (the calcs tab's stat set and buff mode) is left to the task that needs it.

## 2. Env inputs: one builder

`tc_engine::CalcEnv` (`calc_env.rs`) holds what `initEnv` puts on `env` and stages take as
constructor arguments (note 0010 §7.6): `buffs: BuffMode` (EFFECTIVE), `class_id`,
`enemy_level` (ConfigTab's rule: the input, else the placeholder, else the character level, each
capped at `MaxEnemyLevel`) and `offence: OffenceConfig`. `OffenceConfig` holds each stage's typed
config: both repeat modes (crit compares `"None"`, speed `"NONE"`/`"FINAL"`), Ruthless, PvP
scaling and `HitDamageConfig`. It is built by one function from a lookup of `env.configInput`
(the saved input, else the default input; never a placeholder), which calls each stage module's
`from_input`; every mapping is total, so no input value fails a calculation. Two lookups feed it:
the build's config with `ConfigDefaults` in production, and `EnvCheckpoint` in the testkit. The
inputs it reads are one constant that `setup.config` also uses as its read inputs, and setup's
enemy level comes from `CalcEnv`. Setup-derived env state (`keystonesAdded`, the item ModDB's
multipliers) stays in the `State`, where the stages already read it.

## 3. Stage construction

`Offence::new(data, &CalcEnv)` (`stages/offence.rs`) owns the twelve stages of note 0010 §3, built
from `data` and the env (`ConfigurePasses` takes the class, `HitChanceSpeed`, `HandBuffs`, `Crit`,
`DamageEffects` and `HitDamage` the buff mode, the config-reading stages their `OffenceConfig`
field), and lends them as `OffenceStages`. A missing game constant fails construction, before
anything runs. `Pipeline` (`pipeline.rs`) owns setup, the perform stages, `Offence` and the
build-output stages of §6; `calculate` builds it and runs it.

## 4. The schedule of one calculation

The pass list depends on the skill's flags, which setup computes, and only setup writes the hand
flags (§1). So the composition root builds the schedule in two phases at the `initEnv` boundary,
as PoB decides `calcs.offence`'s passes at run time: it pushes and runs setup, reads the main skill
and its `SkillCalc` from the state, then pushes the rest and runs it. `Schedule` keeps one list of
steps and one occurrence count; `run_pending` runs the steps pushed since the last run (a pass may
be open) and charges only those. The schedule stays explicit: every step is pushed by reviewed
code from typed state, never inferred.

```
main pass, main env:
  setup stages, SetupModDb                               -- run; the state now has the skills
  main = the player's main skill (setup records PoB's env.player.mainSkill)
  perform stages for main, AfterDefence
  offence for (player, main): OffenceStages::push with PassList::from(&flags)
  offence for (minion, its main skill)   -- only when the state has a minion actor (M5-15/16)
  build_output.full_dps, build_output.spec_totals        -- scope (player, main)
end pass                                                 -- run
```

- **Loops** are note 0010 §3's: four skill-level stages, loop A over the passes, combine A, loop B
  hand by hand (hand buffs, crit, damage effects, hit damage, average DPS), combine B,
  `AfterOffence`. A spell has the one `Skill` pass, an attack a pass per attacking hand.
- **A disabled skill** (`skillFlags.disable`, set only by setup, among others for an attack no
  equipped weapon can use, `CalcActiveSkill.lua:557-573`) pushes `offence.skill_data` and
  `AfterOffence` only: PoB returns from `calcs.offence` there, so no later stage can fail on it.
  The prelude then writes PoB's `CombinedDPS = 0` instead of reporting `offence.disabled_skill`;
  `offence-dual-wield-mixed-warrior-l50` (Boneshatter with a club and a sword: no `/MainHand`,
  no `TotalDPS`) pins it.
- **Minion offence** runs in the same perform, after the player's, on the minion actor and its
  main skill, with the minion's own pass list (`CalcPerform.lua:3745-3752`). The stages are
  actor-generic (the `-minion` injected slices pass), so M5-15 (the minion actor) and M5-16 (its
  defence) only make the branch reachable. Until then the player's offence on a minion skill
  reports `offence.minion_data` (M3-09).
- **Per-perform skill lists** (note 0010 §7.7) are not added: each env runs one perform in M3, and
  with one perform a fresh child list and the base list give the same queries, appends and
  `ReplaceMod` results (PoB's `ReplaceModInternal` falls through to the parent list). M5-32, which
  runs a second perform on one env, adds them.

## 5. Diagnostics

A stage reports `DiagnosticKind::Unsupported { mechanic }` through its `StageCtx`; the env's
`State` keeps every report with its invocation id, in order; `Calculation::diagnostics` returns
them and `tc-wasm` serialises them with the invocation. Nothing is deduplicated in the engine.
Under crosscheck.md §9.7 any `Unsupported` makes a fixture non-pass, so the M3-16 test asserts
none on every slice fixture.

Production adds one source that injected runs could not need: offence reads a variable that an
unmodelled part of `calcs.perform` sets (charges, buffs, auras, curses, flasks; note 0004 §6's
lists). The offence query helper (`stages/offence/mods.rs`) checks, the first time an invocation
queries a mod name, whether a mod of that name in the queried store chain reads such a
variable, and reports `perform.charges_misc_buffs` once per invocation, as the defence stages
do. New mechanic id: `fulldps.skill_pass` (§6). Each joins `MECHANIC_MESSAGES`.

## 6. Full DPS and the build output

`build_output.full_dps` writes `SkillDPS`, `FullDPS` and `FullDotDPS`. Its constructor takes the
Full DPS plan from the resolved skills: each active skill of an enabled group in Full DPS, in
`activeSkillList` order, with its display name, count (`getActiveSkillCount`), enabled state and
whether it is the main skill. At the pin no skill has parts and no M3 trigger sets `infoTrigger`.
An entry for the main skill harvests `captureFields` from the player's own output: within M3
the CALCULATOR env PoB builds for it gives the same output (§1). Any other entry reports
`fulldps.skill_pass` and adds nothing; M5-32 replaces that with real per-skill rounds. The merge
is a pure block, `tc_core::calc::full_dps`: `mergeFullDPSPass` (entries for `TotalDPS > 0`,
`combinedDPS += TotalDPS × count`, the max, add and cull rules in `mergeStatsSpec` order, the DoT
sum), then the named entries in PoB's order, the `DotDpsCap`, and culling. A build with no Full
DPS skill gets PoB's empty `SkillDPS` and zero totals.

`build_output.spec_totals` writes the MAIN-only totals of `Calcs.lua:565-575`: `ExtraPoints`,
`WeaponSetPassivePoints`, `PassivePointsToWeaponSetPoints` and the five `Spec:*Inc` sums (the
tree ones with a `source = "Tree"` cfg). The per-skill cost checks (`:521-563`) need the
`skill` passes and are M5-32's.

Note 0010 §3 rule 5 left to M3-16 whether `skillData` writes survive a Full DPS round's in-place
rebuild. M3-16 runs no second round, so it moves to M5-32, with one finding: offence's
`ReplaceMod` can rewrite the base skill list, which the rebuild keeps.

## 7. Checkpoint map

One row, `offence.exit|player|main` → `AfterOffence|player|main`, stages the twelve offence
stage ids, `reliable` (both observe the state after `calcs.offence` returns). PoB's `fulldps`
and `skill` instances are unmapped. A minion row joins with M5-16.

## 8. Slices

Fixture rule: an offence fixture is in M3-16 when its end-to-end path is M3's: no config input
other than those `CalcEnv` reads, no minion main skill, at most one Full DPS skill, and no aura,
herald, curse, mark, warcry, Ruthless or flask in the build. Every candidate the engine flags with
an `Unsupported` leaves the slice with that mechanic named in the slice comment; a candidate that
fails with no diagnostic is a bug, never an exclusion.

| Slice | Fixtures | Keys |
|---|---|---|
| `M3-16` | the in-scope fixtures (48 candidates, at least 40) | hit: `AverageDamage`, `AverageBurstDamage`, `Speed`, `PreEffectiveCritChance`, `CritChance`, `CritMultiplier`, `HitChance`, `TotalDPS`; the 16 costs of the current slice; `Spec:LifeInc`, `Spec:ManaInc`, `Spec:ArmourInc`, `Spec:EvasionInc`, `Spec:EnergyShieldInc`. Exact: `Str`, `Dex`, `Int`, `Spirit`, `Life`, `Mana`. Absent: `/Minion`. `setup_mods = true` |
| `M3-16-full-dps` | in-scope fixtures whose `SkillDPS` holds no named entry | `FullDPS`, `FullDotDPS` |
| `M3-16-skill-dps` | in-scope fixtures with exactly one `SkillDPS` entry | `/SkillDPS/#1/name`, `/dps`, `/count`; absent `/SkillDPS/#2` |

All three run in `oracle` and `parser` modes. The current slice's other keys leave it with their
owners: EHP and maximum hit taken (M5-07, M5-08), evasion, deflect, block, dodge and suppression
(M5-06), leech (M5-09), ailments, DoT and the combined DPS (M5-10 to M5-14), regeneration and
movement (M5-04, M5-06), Nightguard and reservation (M5-05), gear defences (M2-31).

## 9. Tests

- `CalcEnv` from each trace.v2 fixture's `build.xml` equals the env decoded at its main-pass
  `offence.entry`; the same for the actor's weapons and each skill's `SkillCalc`.
- `run_pending` in two phases gives the same steps, ids, captures and diagnostics as one run.
- The pushed invocation ids for a spell, a one-hand attack, a dual wield and a disabled skill;
  our `AfterOffence` instances equal PoB's main-pass `offence.exit` instances on the
  pass-validation fixtures.
- The Full DPS block against the goldens: count 0.5 (`port-skills-fractional-count-fulldps-`),
  culling (`offence-cull-warrior-l50`'s ratio), the named entries and the DoT cap by hand.
- The three slices at 100% with no `Unsupported`, in oracle mode and in parser mode, and each
  excluded candidate reports its named mechanic.

## 10. Rejected

- A real CALCULATOR env for the main skill's Full DPS round: twice the work for the same numbers
  within M3; M5-32 builds the rounds.
- Pushing every hand's passes and skipping unused ones at run time: invocation ids that never
  ran, and a schedule that no longer says what runs.
- One stage running the loops internally: loses the per-pass invocation ids the captures,
  diagnostics and injected slices key on.
- Two schedules (setup, then the rest): splits the occurrence count that instance keys need.
