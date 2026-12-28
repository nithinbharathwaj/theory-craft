# 0030 · Full DPS rounds, skill passes and the skill cache (M5-32)

- Status: proposed; implemented by M5-32 (`m5-32a` onwards), after the bump to PoB 60e8e7c4b
  (release 0.28.1). Every citation is at 60e8e7c4b; §12 lists what changed from 868135ae.
- Task: PLAN M5-32; consumed by M5-16 (minion entries), M5-17 and M5-18 (trigger sources) and
  the web app
- Requires: M3-16 (design note 0015), the offence and ailment stages (notes 0010, 0024, 0027)
- Amends: design note 0015 §4 (per-perform skill lists, now §4) and §6 (the main-skill shortcut is
  dropped); settles note 0010 §3 rule 5 (last sentence)
- Binding: ADR-0001 §4 and §5, `docs/standards/architecture.md`, design notes 0002 (§3: passes
  do not nest), 0010, 0015, `docs/design/crosscheck.md` §7.1 and §7.5

## 1. Behaviour reference (PoB @ 60e8e7c4b)

| What | Where |
|---|---|
| The main output: `initEnv`, one `perform`, Full DPS, then (MAIN) the per-skill cost checks and the `Spec:*` totals | `Modules/Calcs.lua:521-590` (`buildOutput`) |
| Harvested fields (gas cloud and necrotic poison split out), merge rules, `mergeFullDPSPass` | `Calcs.lua:150-208` |
| `calcFullDPS`: a round per Full DPS skill in `activeSkillList` order, the in-place rebuild after a round, the named entries, the DoT cap, culling | `Calcs.lua:277-489` |
| Which skills run a round: `includeInFullDPS`, `getActiveSkillCount`, Living Lightning | `Calcs.lua:323-366`, `Modules/CalcDefence.lua:157-181`, `Modules/CalcTriggers.lua:719-765` |
| `buildActiveSkill` (a `skill` pass: fresh `initEnv` with the skill's group override, one perform with `skipEHP`), in the caller's mode | `Calcs.lua:492-518` |
| The cache: every perform ends by caching its main skill under its uuid, per mode | `Modules/CalcPerform.lua:4016`, `Modules/Common.lua:913-976` (`cacheSkillUUID`, `cacheData`) |
| Per perform, each player skill gets a fresh mod list over its base list; minion skills are rebuilt | `CalcPerform.lua:1433-1441` |
| The in-place rebuild: ModDBs wiped (Hollow Palm kept), cached parent DBs reused, nodes, items and skills kept, each skill's `skillData` re-derived | `Modules/CalcSetup.lua:463-545` (`wipeEnv`), `:873-1080`, `:2764-2788` |
| An entry's name and count | `Modules/CalcActiveSkill.lua:282-297`, `CalcDefence.lua:157-181` |

**State of the code.** Design note 0015 §6 planned `build_output.full_dps` (the main skill's
entry taken from the main output) and `build_output.spec_totals`. Neither exists on any
branch: no stage writes `SkillDPS`, `FullDPS`, `FullDotDPS` or `Spec:*`. This note replaces the
shortcut with the real rounds. Nothing has to be removed first.

## 2. What a round inherits (decision)

PoB runs every Full DPS round on **one env, rebuilt in place** after each round.

1. **Kept:** the skill list and every skill object: `SkillCalc` (flags, cfgs), the base skill
   mod list (offence's `ReplaceMod` falls through to it, note 0015 §6), the weapon data, the
   allocated nodes, the item mods, each skill's minion spec (note 0028) and the `HollowPalm`
   condition (`CalcSetup.lua:465`, `:483-485`).
2. **Wiped and rebuilt:** the player, enemy and minion child ModDBs with their conditions and
   multipliers, and every output (perform resets them). The parent DBs stay as cached.
3. **Re-derived** (`CalcSetup.lua:2764-2788`), for each skill, last write wins:
   1. `skillData` becomes empty;
   2. each `SkillData` entry of the actor's new ModDB, in list order (child, then parent);
   3. each `SkillData` entry of the skill's **current** mod list, the one the last perform left,
      in list order: its own mods (those the last perform and offence added), then the base
      list, then the actor's child ModDB, then its parent;
   4. the ten kept keys are written from the old table, `nil` included, so a key the old table
      lacked is cleared even if a mod set it: `manaReservationPercent`, `cooldown`,
      `storedUses`, `CritChance`, `attackTime`, `attackSpeedMultiplier`,
      `additionalAttackTime`, `soulPreventionDuration`, `totemLevel`, `damageEffectiveness`.

   Any other write (offence's, the reservation keys, `inheritsGemLevel`, `totemBase`) is lost
   unless a mod re-creates it.

So the engine keeps PoB's lifetime: **one Full DPS `State`, reused across its rounds**, never a
fresh state per round. This settles note 0010 §3 rule 5: `skillData` writes survive a round only
through the ten kept keys; skill flags and the base list survive whole.

## 3. Envs, modes and the setup override

- `PassEnv` gains `FullDps` (the one Full DPS env) and `Skill(u16)` (one per `skill` pass);
  `Envs` holds `main`, `full_dps: Option<State>` and `skill: Vec<State>`. `SkillRef`s are per
  state; the root maps skills between envs by `SkillUuid`, never by index.
- `CalcEnv` gains `mode: CalcMode` (`Main`, `Calculator`). The main pass is `Main`, the Full DPS
  env `Calculator`, and a `skill` pass takes the mode of the pass that asks for it: `Main` for
  the cost checks, `Calculator` for a trigger source inside a Full DPS round (note 0029). Only the
  stages that read `env.mode` take it (the trigger source cache, the party export of M5-33).
- `setup::resolve_with(build, data, &SetupOverride, budget)`, where `SetupOverride { main_group,
  weapon_set }` is `getSocketGroupOverride` (`Calcs.lua:261-266`); `resolve` is `resolve_with`
  with no override.
- `SkillUuid` (`skill_uuid.rs`): PoB's `cacheSkillUUID`, `<name>_<slot>_<slot index>_<group
  index>_WS<set>`, computed from the resolved setup; equality is string equality.

## 4. Env construction and the per-perform skill lists

- **Main and `skill` envs** are fresh states (`new_state`), as today.
- **The Full DPS env** is layered on the main env's cache: its actors are built with
  `State::add_layered_actor(actor, 1, …)`, and the stages whose PoB writes happen inside
  `if not cachedPlayerDB` (`CalcSetup.lua:987-1071`) write the **parent** store, the rest the
  child: class attributes, base mods (player and enemy), level, enemy, config (player and enemy,
  with custom mods if `ConfigTab` puts them in `configTab.modList`; the state test of §10 pins
  it). The parent is summed apart from the child, which changes float sums, so this layering is
  required, not an optimisation.
- **Rebuild** (`setup.rebuild`, pushed after a round, §5): `setup.wipe` clears the child stores,
  conditions, multipliers and outputs of player, enemy and minion, keeping `HollowPalm`; the setup
  stages that write the child run again in their order, with `setup.skill_data` (§2.3) **in the
  slot of `setup.skills`**; then the `initEnv.exit` checkpoint for player and enemy, which the
  pass-validation instance files expect only after a rebuild.
- **Per-perform skill lists** (`perform.skill_lists`, the first perform step,
  `CalcPerform.lua:1433-1434`): each player skill's mod list becomes a fresh child of its base
  list. Note 0015 §4 skipped this because each env ran one perform; the Full DPS env runs one per
  round. Minion skills get no such list: they are rebuilt each perform on their base list (note
  0028 §4).

## 5. The schedule of one calculation

```
main pass (Main):
  setup; perform for main; offence (player, then minion); perform.exit checkpoints
end
fulldps pass on the Full DPS env (Calculator):
  setup (layered)
  for each Full DPS skill S, in activeSkillList order:
    main skill := S
    if S runs a round: perform (skip_ehp), offence; harvest
      if a later skill has includeInFullDPS: setup.rebuild, initEnv.exit
end
skill passes for the cost checks (Main), decided one at a time (§7)
main pass again:
  build_output.full_dps, build_output.cost_warnings, build_output.spec_totals
end
```

The root keeps the two-phase rule of note 0015 §4: each group of steps is pushed from typed state
the earlier steps left, then run. Passes never nest (note 0002 §3); a nested PoB pass (cost
checks after Full DPS, trigger sources inside a perform, note 0029) is a `PassEnd`, the `skill`
pass, and the outer pass resumed on its env.

**Which skills, and which run a round** (`Calcs.lua:321-366`):

- The plan is every skill of the Full DPS env's `activeSkillList` whose group has
  `includeInFullDPS`, in order. A main group's skills are in the list even when the group is
  disabled, because setup builds the main group's skills whatever its state
  (`CalcSetup.lua:2618`); the plan does not filter on `enabled`.
- `getActiveSkillCount` gives `(count, enabled)`: the group's `groupCount`, else the gem's count,
  else 1. Only a Vaal gem's effect whose `enableGlobal1`/`enableGlobal2` is false is not enabled.
  **A count of 0 still runs**: its entry joins `SkillDPS` with `count = 0` when `TotalDPS > 0`,
  it adds `0 × TotalDPS` to the total, and its ailments still join the `max` merge.
- A Living Lightning skill runs only if `canTriggerLivingBolt` finds a source, which needs the
  source passes of note 0029 §4; until `m5-18b` lands it reports `fulldps.living_lightning`.
- The main skill is set for every listed skill, enabled or not, before the check (`:349`).
- A rebuild follows **every round that ran** when any later skill in the list has
  `includeInFullDPS`, whether or not that skill will run (`:410-433`).

**Weapon sets.** A Full DPS skill whose group uses another weapon set needs PoB's per-set envs
(`weaponSetEnvs`, `CalcSetup.lua:2727-2763`). Setup already reports such builds as
`skills.weapon_set_contexts`, so no supported build reaches a cross-set round, and M5-32 builds
none. PoB's state machine for it (fresh env per set, `findActiveSkillInEnv`, a fresh env instead
of a rebuild after a set change, `:323-333`, `:419-422`) is recorded as a follow-up for the task
that lifts `skills.weapon_set_contexts`.

**Harvest and import.** After each round's offence the root reads a `FullDpsPass` (pure data: per
actor, minion first, the harvested fields with gas cloud and necrotic poison split out, name,
count, trigger, `skillPart`, source name, dot scale, as `Calcs.lua:153-164`, `:367-404`) and
keeps it in the calculation, never in another state. Before the resumed main pass, it installs
the passes and the cached costs (§7) into the main state; the build-output stages read only
their own state.

## 6. Build output

- **`tc_core::calc::full_dps`** (pure): `FullDpsActor`, `merge(&mut FullDps, &mut Sources,
  &FullDpsPass)` with `mergeStatsSpec` in order (`Calcs.lua:166-177`), then `finish`: the named
  entries in PoB's order (`:438-479`, Best Gas Cloud and Necrotic Poison included), `DotDpsCap`,
  culling. Count 0.5, count 0 and the culling ratio are its unit fixtures.
- **`build_output.full_dps`** writes `SkillDPS` (in merge order; PoB's empty table with no
  entry), `FullDPS`, `FullDotDPS` on the player. `fulldps.skill_pass` is never reported.
- **`build_output.spec_totals`**: `Calcs.lua:579-590`.
- **`build_output.cost_warnings`**: §7.

## 7. Skill passes and the skill cache

`SkillCache` (per calculation, `skill_cache.rs`) maps `(CalcMode, SkillUuid)` to a `CachedSkill`,
recorded by the root after **every** perform (main pass, each round, each `skill` pass), as
`CalcPerform.lua:4016` does; a later perform of the same key replaces it. It holds:

- the `cacheData` fields (name, `Speed`, `HitSpeed`, the costs, `HitChance`,
  `AccuracyHitChance`, `PreEffectiveCritChance`, `CritChance`, `TotalDPS`);
- the source env's whole player output (`StatStore`, hand tables included), which the cost
  checks and the trigger handlers read: the percent costs, `DpsMultiplier`, the stored crit and
  combined averages per type and hand, `EnemyAilmentThreshold`, `ShockChance`,
  `IgniteChancePerHit`, `FreezeBuildupAvg`, `FreezeDurationMod`, `IgniteUnmitigatedDamage`,
  `PoisonDPSUnmitigated`, the hit and crit averages per type, `Repeats`, `Duration`,
  `SkillTriggerRate`;
- from the skill: its `skillData` (the `<Pool>ReservedPercent` keys, `combinesHitsWhenDualWielding`,
  `doubleHitsWhenDualWielding`, `chanceToTriggerOnCrit`), its
  `EnergyGeneratedFromSkill` more, and the env's `UsingMartialWeapon` condition (note 0029 §3).

The cache starts empty for each calculation: PoB's `GlobalCache` is empty when the harness calls
`buildOutput` (the pass-validation instance files run exactly one `skill` pass, for the skill
that is not the main one).

**Cost checks** (MAIN only, `Calcs.lua:536-577`), **one skill at a time**, in `activeSkillList`
order, skipping a bare default attack of the other set (`:541-542`): if the skill has no `Main`
entry **at that moment**, the root runs its `skill` pass (fresh env, `SetupOverride` of its
group, main skill := it, `skip_ehp`, mode `Main`) and records the entries that pass's performs
leave (its trigger sources included); then it moves to the next skill and checks the cache again.
Then the root imports one `CachedCost` per skill and `build_output.cost_warnings` writes
`<Cost>Warning`, `<Cost>WarningList`, `<Cost>PercentCostWarningList`,
`EnergyShieldProtectsMana` and `EternalLifeWarning` in skill order. A skill triggered by
Blasphemy still gets its pass but writes no warning (`:546`). Each list is per resource, so PoB's
`pairs` over the resource table orders nothing we write.

## 8. Diagnostics

| Mechanic | When | Until |
|---|---|---|
| `fulldps.living_lightning` | a Living Lightning skill in the plan | `m5-18b` (note 0029) |

Each joins `MECHANIC_MESSAGES`. A diagnostic of a round or a `skill` pass is reported in the main
state with its own invocation id (pass `fulldps` or `skill`), so the gate's no-`Unsupported` rule
sees it.

## 9. Checkpoint map

Rows for the `fulldps` and `skill` instances of `offence.exit`, `defence.exit`, `perform.exit`
and `initEnv.exit` join `checkpoint_map.toml` in the branch that first produces them (`m5-32c`
for `initEnv.exit`, `m5-32d1` for the rest). The maintainer approves these inventory changes.

## 10. Tests

- **Unit:** the merge block (count 0.5, count 0, culling, named entries, DoT cap, an entry with
  `TotalDPS = 0` adds nothing but its ailments, gas cloud and necrotic poison); `SkillUuid` on
  hand-built groups; the plan (order, a disabled main group, a disabled Vaal effect, count 0).
- **State:** a rebuilt Full DPS env equals a fresh layered one in every store, except the kept
  skill state of §2.1 and the ten keys of §2.3; a `skillData` write by offence is gone after
  `setup.skill_data` unless it is one of the ten; a kept key absent from the old table is
  cleared; a skill's per-perform list holds no mod of the previous round.
- **Schedule:** our invocation and checkpoint instances equal the mapped PoB instances of
  `pass-fulldps-two-skills-sorceress-l50` and `pass-minion-fulldps-witch-l50` (the latter after
  M5-16), `fulldps` and `skill` passes included.
- **Production:** `SkillDPS`, `FullDPS`, `FullDotDPS`, `Spec:*` and the cost warnings on every
  fixture with a Full DPS skill, against its golden.
- **Crosscheck:** slices `M5-32` (`FullDPS`, `FullDotDPS`, the cost warnings), `M5-32-skill-dps`
  (`/SkillDPS/#n/name`, `dps`, `count`, `trigger`, `skillPart`, `source`), in oracle and parser
  modes, plus the absent keys of single-skill builds.

## 11. Rejected

- A fresh state per round: loses the kept skill flags, base-list rewrites and the ten kept keys.
- Harvesting the main skill's entry from the main output (note 0015 §6): differs whenever MAIN and
  CALCULATOR differ (triggers, party), and the pass-validation traces expect its round anyway.
- A stage reading another env's state: stages share only their own `State` (ADR-0001 §5); the
  root imports typed records instead.
- Deciding all cost-check passes up front: a pass can cache other skills (trigger sources), which
  PoB then does not recompute.
- Reusing PoB's Full DPS result cache (`fullDPSCache`): CALCULATOR-only, for repeated calls; M6's
  optimiser decides whether to cache rounds.

## 12. Changes from 868135ae

- Harvest and merge: Corrupting Blood is gone; `GasCloudPoisonDPS` (max) and
  `NecroticPoisonDPS` (add, scaled by count) are new, with entries "Best Gas Cloud DPS" and
  "Necrotic Poison DPS" (`Calcs.lua:152-177`, `:456-463`).
- A Full DPS round sets the main skill before the enabled check and skips Living Lightning when
  no source can trigger it (`:335-366`).
- `skillData` re-derivation keeps a tenth key, `additionalAttackTime`; `wipeEnv` keeps
  `HollowPalm` on accelerated passes (`CalcSetup.lua:465-485`, `:2782`).
- Accelerated passes reuse `env.nodeCounts` (`CalcSetup.lua:1086-1176`); only override nodes use
  it, which M5-32 never sets.

## 13. Branches

Each at most 1,000 changed lines, written after the pin bump, on `main` (or on the bump's
catch-up stack while it drains).

| Branch | Content | After | Fixtures and tests |
|---|---|---|---|
| `m5-32a-full-dps-merge` | `tc_core::calc::full_dps`, unit tests (§6) | — (parallel) | goldens of `port-skills-fractional-count-fulldps-sorceress-l50`, `proj-two-skill-sorceress-l50` by hand |
| `m5-32b-envs` | `PassEnv::{FullDps, Skill}`, `Envs`, `CalcMode`, `SetupOverride`, `resolve_with`, `SkillUuid` | — (parallel) | uuid units; existing schedule tests unchanged |
| `m5-32c-env-rebuild` | layered Full DPS env, `setup.wipe`, `setup.skill_data`, `initEnv.exit` and its map rows, `perform.skill_lists` | b | state tests of §10 |
| `m5-32d1-rounds` | the plan, rounds, rebuild placement, harvest, import; map rows for `fulldps` instances | a, c | instance test on `pass-fulldps-two-skills-sorceress-l50` |
| `m5-32d2-build-output` | `build_output.full_dps`, `build_output.spec_totals` | d1 | production test |
| `m5-32e-skill-cache` | `SkillCache`, one-at-a-time cost-check `skill` passes, `build_output.cost_warnings`, map rows for `skill` instances, the resumable pass stack (outer pass, `skill` pass, nested `skill` pass) that note 0029 reuses | d2 | instance test incl. the `skill` pass; cost-warning fixture; a test that a pass two levels deep resumes both outer passes in order |
| `m5-32f-slices` | fixtures below (harness), slices of §10 | d2, e | — |

`m5-32e` owns the resumable pass stack (about 250 lines of its budget): the root keeps a stack of
open passes, ends the top one when a `skill` pass is needed and resumes it after, at any depth.

New fixtures (M5-27 wave, control variants generated): `fulldps-three-skills-sorceress-l50`
(two rebuilds), `fulldps-best-ignite-sorceress-l50` (two igniting skills: the best-ailment entry
and its `source`), `fulldps-count-zero-witch-l50` (a gem with count 0 and a disabled Vaal
effect), `fulldps-disabled-main-group-witch-l50` (the main group disabled but in Full DPS),
`cost-warning-mana-sorceress-l1` (a skill whose cost exceeds unreserved mana).
