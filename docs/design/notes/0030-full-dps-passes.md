# 0030 · Full DPS rounds, skill passes and the skill cache (M5-32)

- Status: proposed (revised after review, 2026-12-30); implemented by M5-32 (`m5-32a`
  onwards), after the bump to PoB 60e8e7c4b (release 0.28.1). Every citation is at 60e8e7c4b;
  §12 lists what changed from 868135ae.
- Task: PLAN M5-32; consumed by M5-16 (minion entries, design note 0028), M5-17 and M5-18
  (trigger sources, note 0029) and the web app
- Requires: M3-16 (design note 0015), the offence, ailment and DoT stages (notes 0010, 0024,
  0027), the defence estimations (notes 0032, 0033: they are skipped in every pass but the main)
- Amends: design note 0015 §4 (per-perform skill lists, now §4) and §6 (the main-skill shortcut is
  dropped); settles note 0010 §3 rule 5 (last sentence)
- Binding: ADR-0001 §4 and §5, `docs/standards/architecture.md`, design notes 0002 (§3: passes
  do not nest), 0010, 0015, `docs/design/crosscheck.md` §7.1 and §7.5

## 1. Behaviour reference (PoB @ 60e8e7c4b)

| What | Where |
|---|---|
| The main output: `initEnv`, one `perform`, Full DPS, then (MAIN) the per-skill cost checks and the totals | `Modules/Calcs.lua:521-590` (`buildOutput`) |
| Harvested fields (gas cloud and necrotic poison split out), merge rules, `mergeFullDPSPass` | `Calcs.lua:150-208` |
| `calcFullDPS`: a round per Full DPS skill in `activeSkillList` order, the harvest (minion first), the in-place rebuild, the named entries, the DoT cap, culling | `Calcs.lua:277-489` (harvest `:367-409`, rebuild `:410-433`, named entries `:438-489`) |
| Which skills run a round: `includeInFullDPS`, `getActiveSkillCount`, Living Lightning | `Calcs.lua:321-366`, `Modules/CalcDefence.lua:157-181`, `Modules/CalcTriggers.lua:719-765` |
| `buildActiveSkill` (a `skill` pass: fresh `initEnv` with the skill's group override, one perform with `skipEHP`), in the caller's mode | `Calcs.lua:492-518` |
| What `skipEHP` skips: the defence estimations of player and minion, the spectre and companion ally life pools | `Modules/CalcPerform.lua:3808`, `:3817`, `:3715`, `:3725` |
| The cache: every perform ends by caching its main skill under its uuid, per mode | `CalcPerform.lua:4016`, `Modules/Common.lua:913-976` (`cacheSkillUUID`, `cacheData`) |
| Per perform, each player skill gets a fresh mod list over its base list; minion skills are rebuilt | `CalcPerform.lua:1433-1441` |
| The in-place rebuild: ModDBs wiped (Hollow Palm kept), cached parent DBs reused, nodes, items and skills kept, each skill's `skillData` re-derived | `Modules/CalcSetup.lua:463-545` (`wipeEnv`), `:873-1080`, `:2764-2788` |
| An entry's name and count | `Modules/CalcActiveSkill.lua:282-297`, `CalcDefence.lua:157-181` |

**State of the code (2026-12-30, `main` and the queued M5 lanes).** `PassKind` already has
`Main`, `FullDps` and `Skill` (`ids.rs`), but `PassEnv` has only `Main` and `Envs` holds one
state. `pipeline.rs` has `MainPass` (begin on a new state, `run` a pushed group, `fail`,
`finish`) and `Pipeline::run`, which runs exactly one pass. `State::add_layered_actor` exists and
is unused. `StatStore` holds a `SkillDPS` list (`stats.rs`, `StageCtx::push_skill_dps`) and the
projection writes `/SkillDPS/#n/*`; no stage fills it, and no stage writes `FullDPS`,
`FullDotDPS`, `Spec:*` or the cost warnings. On the defence lane (`m5-08d`), `PerformStages::push`
pushes the defence estimations and `AfterDefenceEstimations` unconditionally. Note 0015 §6's
`build_output.full_dps` shortcut was never built; this note replaces it.
`m5-32e` adds `DbLayer` (with `Stage::layer` and `State::write_db`), `EnvSetup::FULL_DPS` and
`SetupStages::push_rebuild`.

## 2. What a round inherits: reset and restore (decision)

PoB runs every Full DPS round on **one env, rebuilt in place** after each round that ran.

1. **Kept:** the skill list and every skill object: `SkillCalc` (flags, cfgs), the base skill
   mod list (offence's `ReplaceMod` falls through to it, note 0015 §6), the weapon data, the
   allocated nodes, the item mods, each skill's minion spec (note 0028) and the `HollowPalm`
   condition (`CalcSetup.lua:465`, `:483-485`).
2. **Wiped and rebuilt:** the player, enemy and minion child ModDBs with their conditions and
   multipliers. The parent (cached) DBs stay. The rebuild does not wipe outputs: `initEnv.exit`
   after a rebuild still holds the previous round's output (the trace of
   `pass-fulldps-two-skills-sorceress-l50`), and each perform resets them when it starts
   (`CalcPerform.lua:1443-1444`).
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
through the ten kept keys; skill flags and the base list survive whole. A round that does not run
(§5) leaves the env as the last rebuild left it; the next round that runs starts from there.

## 3. Envs, modes and the setup override

- `PassEnv` gains `FullDps` (the one Full DPS env) and `Skill(u16)` (one per `skill` pass);
  `Envs` holds `main`, `full_dps: Option<State>` and `skill: Vec<State>`. `SkillRef`s are per
  state; the root maps skills between envs by `SkillUuid`, never by index.
- **One stage set serves every pass (decision).** The stages are built once per calculation
  (`Pipeline::new`) and the schedule holds `&'s dyn Stage`, so nothing that differs between envs
  may live in a stage. What differs, the env's mode and its resolved setup, lives in the env's
  `State` and stages read it at run time:
  - `EnvSetup { mode: CalcMode, setup: SetupKey }` in `State`, given to `new_state` when the
    env is made and read with `State::mode()` and `StageCtx::setup()`. `CalcMode` is `Main` or
    `Calculator`: the main pass is `Main`, the Full DPS env `Calculator`, and a `skill` pass
    takes the mode of the pass that asks for it (`Main` for the cost checks, `Calculator` for a
    trigger source inside a Full DPS round, note 0029). Only the stages that read `env.mode`
    read it (the trigger source cache; the party export is not modelled). `BuffMode` is
    unchanged: every pass here is `EFFECTIVE`.
  - `SetupKey` is `Main` (no override) or `Group(u16)`. `n` is a 0-based index into the main
    setup's resolved socket groups, granted groups included, not the saved groups: PoB's
    `mainSocketGroup` indexes the list after grants (`Calcs.lua:264`).
    `Setups<'d>` (`setup/setups.rs`), one per calculation, holds the main setup and one
    `std::sync::OnceLock<Setup<'d>>` per group (`OnceLock`, not `OnceCell`, because `Stage` is
    `Send + Sync`, `crates/engine/src/stage.rs`), sized when the calculation starts; the root
    fills a key with `Setups::fill`, which takes the `&dyn ModSource` source and calls
    `resolve_with`, before it makes an env with that key, never during a stage run. The stage set borrows `&'d Setups<'d>`
    and `StageCtx::setup()` returns the setup of the state's key (an error if the root did not
    fill it).
  - The setup stages that read the resolved setup today through a borrowed `&Setup`
    (`setup.class_attributes`, `setup.items` and `setup.item_bonuses` for the weapon set,
    `setup.tree`, `setup.skills`) read `ctx.setup()` instead. `CalcEnv` stays one per
    calculation: its fields (buff mode, class, enemy level, offence config) are the same in
    every env, and it gains no mode.
  - The resolved setup sits behind a key and not by value in `State` because `Setup<'d>`
    borrows the game data: owning it would put a lifetime on `State` and every user of it.
- `setup::resolve_with(base: &Setup, build, data, source: &dyn ModSource, &SetupOverride,
  budget)` (skills read weapon item text from `source`), where
  `SetupOverride { main_group, weapon_set }` is `getSocketGroupOverride`
  (`Calcs.lua:261-266`): it keeps the base's class and tree resolution and re-resolves the skill
  setup with the override; `resolve` is the `Main` key.
- `SkillUuid` (`skill_uuid.rs`): PoB's `cacheSkillUUID`, `<name>_<slot>_<slot index>_<group
  index>_WS<set>`, computed from the resolved setup; equality is string equality.

## 4. Env construction and the per-perform skill lists

- **Main and `skill` envs** are fresh states (`new_state` with their `EnvSetup`, §3).
- **The Full DPS env** is layered on the main env's cache: its actors are built with
  `State::add_layered_actor(actor, 1, …)`, and the stages whose PoB writes happen inside
  `if not cachedPlayerDB` (`CalcSetup.lua:987-1071`) write the **parent** store, the rest the
  child: class attributes, base mods (player and enemy), level, enemy, config (player and enemy,
  with custom mods if `ConfigTab` puts them in `configTab.modList`; the state test of §10 pins
  it) and the party's enemy list (`setup.party|enemy`, note 0036). The parent is summed apart
  from the child, which changes float sums, so this layering is required, not an optimisation.
  The minion gets no cached parent: `env.minion` is nil inside `initEnv` (`:1075`).
- **Rebuild** (`SetupStages::push_rebuild`, pushed after a round, §5): `setup.wipe` clears the
  child stores, conditions and multipliers of player, enemy and minion, keeping `HollowPalm`;
  the setup stages that write the child run again in their order, with `setup.skill_data` (§2.3)
  **in the slot of `setup.skills`**; then the `RebuiltModDb` checkpoint
  for player and enemy (PoB's capture point is `initEnv.exit`), which the pass-validation instance
  files expect only after a rebuild.
- **Per-perform start** (`perform.start`, the first perform step, `CalcPerform.lua:1429-1444`):
  clears the merged keystones (`env.keystonesAdded = { }`), gives each player skill's mod list a
  fresh child of its base list, and drops the player's and the enemy's results and offence calls.
  Note 0015 §4 skipped the fresh lists because each env ran one perform; the Full DPS env runs one
  per round. Minion skills get no such list: they are rebuilt each perform on their base list
  (note 0028 §4).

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
      if a later skill has includeInFullDPS: rebuild, RebuiltModDb
end
skill passes for the cost checks (Main), decided one at a time (§7)
main pass again:
  build_output.full_dps, build_output.cost_warnings, build_output.spec_totals
end
```

### 5.1 The pass construct (decision)

One construct runs every pass, so the main pass, the rounds, the `skill` passes, the minion's
tail (note 0028) and the trigger source passes (note 0029) share one code path:

- **`Passes`** (`pipeline/passes.rs`), owned by the root for one calculation: the `Schedule`, the
  `Envs`, the `Progress` and a **stack of open passes** `(PassKind, PassEnv)`. `open(kind, env,
  push)` begins a pass and runs `push`'s setup group; `run(push)` pushes a group and runs it with
  `Schedule::run_pending` (the two-phase rule of note 0015 §4); `suspend()` ends the top pass
  (`PassEnd`) to run another; `resume()` begins the suspended pass again on its env; `close()`.
  Passes never nest in the schedule (note 0002 §3): a PoB pass inside a pass is the outer
  `PassEnd`, the inner pass, then the outer resumed, at any depth. Occurrence counts are keyed by
  `PassKind` (as today), so a resumed pass continues its counts.
- **`MainPass`** becomes `Passes` opened with `(Main, Main)`; `fail` moves over unchanged and
  takes the env of the top pass.
- **`PerformCall`** (`pipeline/perform_call.rs`): pushes one `calcs.perform` for a main skill on
  the top pass: the perform stages, then the player's offence (or its disabled path), with
  `PerformOptions { skip_ehp }`; the offence-error handling of today's `Pipeline::run` moves here.
  `PerformStages::push` takes the options and, when `skip_ehp`, pushes neither the estimation
  stages nor `AfterDefenceEstimations` (`CalcPerform.lua:3808`). M5-16 appends the minion's
  defence and offence to `PerformCall`, and note 0029 its trigger stages; nothing else pushes a
  perform.

Each round and each `skill` pass is `PerformCall` on its env; the root decides the next group
only from typed state the earlier groups left.

**Which skills, and which run a round** (`Calcs.lua:321-366`):

- The plan is every skill of the Full DPS env's `activeSkillList` whose group has
  `includeInFullDPS`, in order. A main group's skills are in the list even when the group is
  disabled, because setup builds the main group's skills whatever its state
  (`CalcSetup.lua:2618`); the plan does not filter on `enabled`.
- `getActiveSkillCount` gives `(count, enabled)`: the group's `groupCount`, else the gem's count,
  else 1, always enabled. Its Vaal branch (`enableGlobal1`/`enableGlobal2`) is unreachable at
  60e8e7c4b: no gem in `Data/Gems.lua` has `vaalGem`. The engine has no Vaal branch; a data test
  fails if the dumped gems ever carry one. **A count of 0 still runs**: its entry joins
  `SkillDPS` with `count = 0` when `TotalDPS > 0`, it adds `0 × TotalDPS` to the total, and its
  ailments still join the `max` merge.
- A Living Lightning skill runs only if `canTriggerLivingBolt` finds a source, which needs the
  source passes of note 0029 §4; until `m5-18b` lands it reports `fulldps.living_lightning`.
- The main skill is set for every listed skill, enabled or not, before the check (`:349`).
- A rebuild follows **every round that ran** when any later skill in the list has
  `includeInFullDPS`, whether or not that skill will run (`:410-433`).

**Weapon sets.** A Full DPS skill whose group uses another weapon set needs PoB's per-set envs
(`weaponSetEnvs`, `CalcSetup.lua:2727-2763`). Setup already reports such builds as
`skills.weapon_set_contexts`, so no supported build reaches a cross-set round, and M5-32 builds
none. PoB's state machine for it (fresh env per set, `findActiveSkillInEnv`, a fresh env instead
of a rebuild after a set change, `:323-333`, `:419-422`) is a follow-up for the task that lifts
`skills.weapon_set_contexts`. PoB's `fullDPSCache` is nil in `buildOutput` and is not modelled.

**Harvest and import.** The rebuild re-runs `setup.items`, `setup.tree` and
`setup.item_bonuses`, so they report their diagnostics again under `fulldps` invocations (as the
cached setup stages also do in the Full DPS env's first setup). When `m5-32f` imports Full DPS
diagnostics into the main state, it drops any diagnostic whose kind the main pass already
reported.

After each round's offence the root reads a `FullDpsPass` (pure data,
one `FullDpsActor` per actor, **minion first**) and keeps it in the calculation, never in another
state (`Calcs.lua:367-409`):

- fields: `captureFields` (`:152-164`): the ten harvested outputs, with `PoisonDPS` moved to
  `GasCloudPoisonDPS` when the round's output has `GasCloudPoison`, else to `NecroticPoisonDPS`
  when it has `NecroticPoison`;
- the minion actor, when the state holds one: name = the skill's display name, count, trigger,
  `skillPart` = `"<minion data name>: " .. skillPartName`, source = display name, dot scale 1;
- the player actor: same name, count and trigger; `skillPart` = the skill's `infoMessage2` when
  the minion's `TotalDPS > 0`, else `skillPartName`; dot scale = count when the skill's
  `DotCanStack` flag is set, else 1;
- the Absolution count fix (`:386-390`) is unreachable at the pin (no skill named Absolution);
  a data test pins that, as for Vaal gems.

Before the resumed main pass, the root installs the passes and the cached costs (§7) into the main
state; the build-output stages read only their own state.

## 6. Build output and accumulation order

- **`tc_core::calc::full_dps`** (pure): `FullDpsActor`, `merge(&mut FullDps, &mut Sources,
  &FullDpsPass)` and `finish`. `build_output.full_dps` is the only caller.
- **Accumulation order** (coupled: one block owns it, ADR-0001 coupled-arithmetic rule):
  1. rounds in plan order; inside a round, actors in harvest order (minion, player);
  2. per actor: an entry `{name, dps, count, trigger, skillPart}` and `combined += TotalDPS ×
     count` only when `TotalDPS > 0`; then `mergeStatsSpec` in its order (`:166-177`): `max`
     fields replace on a strictly larger value and record the actor's source name, `add` fields
     add `value × count` (if scaled) when `value > 0`, `cull` keeps the largest value above 1;
     then `dotDPS += TotalDot × dotScale` when `TotalDot > 0`;
  3. `finish` (`:438-489`): `TotalDotDPS = 0`, then the named entries in this order, each adding
     to `TotalDotDPS` when above 0: Best Bleed, Best Ignite, Best Burning Ground, Best Poison, Best
     Gas Cloud, Necrotic Poison, Best Caustic Ground; then **Full Impale DPS adds to `combined`**,
     not to the DoT total; then Full Decay, Full DoT; then `TotalDotDPS = min(TotalDotDPS,
     DotDpsCap)`, `combined += TotalDotDPS`; then, when `cullingMulti > 0`, Full Culling DPS =
     `combined × (cullingMulti − 1)`, added last.
- **Best-ailment entries** carry `source` = the recorded source name, `""` when none was
  recorded; Best Gas Cloud carries the source with no `""` fallback (always recorded when its
  value is above 0); Necrotic Poison, Full Impale, Full Decay, Full DoT and Full Culling carry no
  `source`. All have `count = 1`.
- **`build_output.full_dps`** writes `SkillDPS` (in merge order; PoB's empty table with no
  entry), `FullDPS`, `FullDotDPS` on the player. `fulldps.skill_pass` is never reported. The
  sidebar's sort of `SkillDPS` (`Modules/Build.lua:2399`) is display only; goldens keep merge
  order (crosscheck.md §7.5).
- **`build_output.spec_totals`**: `Calcs.lua:579-590` (`ExtraPoints`, the weapon-set point
  totals, `Spec:*`), MAIN only.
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
entry **at that moment**, the root runs its `skill` pass (fresh env with `EnvSetup { Main,
Group(n) }` for its group n, the root first filling that key with `resolve_with`, main skill := it,
`skip_ehp`) and records the entries that pass's performs
leave (its trigger sources included); then it moves to the next skill and checks the cache again.
Then the root imports one `CachedCost` per skill and `build_output.cost_warnings` writes
`<Cost>Warning` (only for the main skill's name), `<Cost>WarningList`,
`<Cost>PercentCostWarningList`, `EnergyShieldProtectsMana` and `EternalLifeWarning` in skill
order, with the reservation fallback of `:552-557`. A skill triggered by Blasphemy still gets its
pass but writes no warning (`:546`). Each list is per resource, so PoB's `pairs` over the
resource table orders nothing we write.

## 8. Diagnostics

| Mechanic | When | Until |
|---|---|---|
| `fulldps.living_lightning` | a Living Lightning skill in the plan | `m5-18b` (note 0029) |
| `skills.skill_data_entry` | `setup.skill_data` skips a `SkillData` mod whose value is not a `{ key, value }` table with a string key and a number, boolean, string or absent value | no task yet |

Each joins `MECHANIC_MESSAGES`. A diagnostic of a round or a `skill` pass is reported in the main
state with its own invocation id (pass `fulldps` or `skill`), so the gate's no-`Unsupported` rule
sees it; a Full DPS diagnostic whose kind the main pass already reported is dropped (§5).

## 9. Checkpoint map

Rows for the `fulldps` and `skill` instances of `offence.exit`, `defence.exit`, `perform.exit`
and `initEnv.exit` join `checkpoint_map.toml` in the branch that first produces them (`m5-32e`
for `initEnv.exit`, `m5-32f` for `fulldps`, `m5-32h` for `skill`). The maintainer approves these
inventory changes. The `AfterDefence` map row now starts with `perform.start`.
The `initEnv.exit` rows map to our post-rebuild checkpoint, `RebuiltModDb`.

## 10. Tests

- **Unit:** the merge block (count 0.5, count 0, culling, named entries and their order, Impale
  into the combined total, DoT cap, an entry with `TotalDPS = 0` adds nothing but its ailments,
  gas cloud and necrotic poison, minion-first order); `SkillUuid` on hand-built groups; the plan
  (order, a disabled main group, count 0); data tests: no Vaal gem, no Absolution skill.
- **Passes:** `Passes` resumes a pass suspended two levels deep, both outer passes in order, and
  their occurrence counts continue; `skip_ehp` drops exactly the estimation steps.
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
- A pass type per caller (main, round, skill, trigger source): four copies of the perform push
  and the error handling; `Passes` plus `PerformCall` is one.
- A stage set per pass (a `SetupStages` arena per override and mode): the schedule borrows its
  stages for its whole life, so every arena would have to outlive it, and the sets multiply with
  the passes; per-env data in `State` keeps one set.
- Reusing PoB's Full DPS result cache (`fullDPSCache`): nil in `buildOutput`; M6's optimiser
  decides whether to cache rounds.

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

## 13. Implementation brief

Each branch at most 1,000 changed non-generated lines, on `main` after the pin bump (or on the
bump's catch-up stack while it drains). Sizes are estimates of changed lines. Every fixture is an
M5-27 pair: the fixture, its control, and the key whose PoB value differs between them; the
fixture names its mechanic and `meta/mechanics.toml` records the case.

| Branch | Content | After | Size | Verify |
|---|---|---|---|---|
| `m5-32a-fixtures` | the fixtures below, their goldens and traces (harness, via `heavy.sh`), `mechanics.toml` cases; no slice yet | the bump | ~350 + generated | `cargo test -p xtask --test fixture_slices` |
| `m5-32b-full-dps-merge` | `tc_core::calc::full_dps` with the §6 order, unit tests of §10 | — | ~550 | `cargo test -p tc-core` |
| `m5-32c-passes` | `PassEnv::{FullDps, Skill}`, `Envs`, `EnvSetup` and `CalcMode` in `State` (`new_state` takes them, `State::mode`), `Passes` with the pass stack, `PerformCall`, `PerformOptions { skip_ehp }` on `PerformStages::push`; `Pipeline::run` and `calculate_with` move onto them with no change in the schedule | the defence lane on `main` (`EstimationStages`, `AFTER_DEFENCE_ESTIMATIONS`, `origin/m5-08d-maximum-hit`) | ~800 | existing schedule and instance tests unchanged; pass-stack and `skip_ehp` tests |
| `m5-32d1-setups` | `SetupKey`, `Setups`, `SetupOverride`, `resolve_with` | — | ~600 | setup tests unchanged; the setup of key `Group(n)` resolves group n as main |
| `m5-32d3-setup-switch` | deferred from d1 until c lands: `StageCtx::setup()`; the four setup stages read it; `SetupStages::new` takes `&Setups`; the roots (`calculate`, `calculate_with`, testkit, `tc-wasm`, `tc-cli`) build `Setups` | c, d1 | ~300 | existing production tests unchanged; a state with key `Group(n)` reads that setup |
| `m5-32d2-skill-uuid` | `SkillUuid` | d1 | ~350 | uuid units on hand-built groups |
| `m5-32e-env-rebuild` | layered Full DPS env (`EnvSetup { Calculator, Main }`), `setup.wipe`, `setup.skill_data`, `SetupStages::push_rebuild`, `initEnv.exit` and its map rows, `perform.start` | d3 | ~900 | state tests of §10 |
| `m5-32f-rounds` | the plan, rounds, rebuild placement, harvest, import; map rows for `fulldps` instances; data tests (Vaal, Absolution) | b, e | ~800 | the `main` and `fulldps` instances of `tests/crosscheck/fixtures-inventory/instances/pass-fulldps-two-skills-sorceress-l50.toml` |
| `m5-32g-build-output` | `build_output.full_dps`, `build_output.spec_totals` | f | ~400 | production test on every Full DPS fixture |
| `m5-32h-skill-cache` | `SkillCache`, one-at-a-time cost-check `skill` passes (`EnvSetup { Main, Group(n) }`), `build_output.cost_warnings`, map rows for `skill` instances | g, d2 | ~900 | the whole instance file of `pass-fulldps-two-skills-sorceress-l50`, `skill` pass included; cost-warning fixture |
| `m5-32i-slices` | slices `M5-32`, `M5-32-skill-dps` (§10) | a, h | ~250 | `cargo xtask` slice check, crosscheck in CI |

a, b, c and d1 run in parallel; d2 follows d1, d3 follows c and d1, and e follows d3. Against the first cut, `CalcMode` moved from `CalcEnv` into `State` (task c), and task d grew the `Setups` arena and the stage switch, so `SkillUuid` split off into d2 and the stage switch into d3. The minion entries of `pass-minion-fulldps-witch-l50` pass only
after M5-16 (note 0028); until then the minion skill reports its setup diagnostics.

**Fixtures** (`tests/crosscheck/fixtures/L4/`):

| Fixture | Control | Key that differs in PoB |
|---|---|---|
| `fulldps-three-skills-sorceress-l50` (Arc, Spark, Fireball in Full DPS: two rebuilds) | `pass-fulldps-two-skills-sorceress-l50` | `FullDPS`, `/SkillDPS/#3/dps` |
| `fulldps-best-ignite-sorceress-l50` (two fire skills in Full DPS, custom mod "100% chance to Ignite") | the same without the mod | `/SkillDPS/#3/name` = "Best Ignite DPS", its `source`, `FullDotDPS` |
| `fulldps-count-zero-witch-l50` (Spark with count 0 beside Arc) | the same with count 1 | `FullDPS`, `/SkillDPS/#2/count` |
| `fulldps-disabled-main-group-witch-l50` (the main group disabled but in Full DPS: setup still builds its skills, `CalcSetup.lua:2618`) | the same disabled group made non-main (setup builds no skill for it) | `/SkillDPS/#1/name` (the disabled main group's entry is absent in the control) |
| `fulldps-skill-data-round-sorceress-l50` (a skill whose offence writes a `skillData` key that the next round reads, before a skill with a kept key) | one skill only | the second entry's `dps` |
| `cost-warning-mana-sorceress-l1` (a second skill whose cost exceeds unreserved mana) | the same at level 50 | `ManaCostWarningList` |

The `fulldps-skill-data-round` case is chosen by the task from the offence `skillData` writes
(note 0010 §3) and is kept only if PoB's values differ; if no pair at the pin differs, the state
test of §10 carries the rule alone and the task says so.
