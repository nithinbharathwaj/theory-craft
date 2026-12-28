# 0030 · Full DPS rounds, skill passes and the skill cache (M5-32)

- Status: proposed; implemented by M5-32 (`m5-32a` onwards).
- Task: PLAN M5-32; consumed by M5-16 (minion entries), M5-17 and M5-18 (trigger sources) and
  the web app
- Requires: M3-16 (design note 0015), the offence and ailment stages (notes 0010, 0024, 0027)
- Amends: design note 0015 §4 (per-perform skill lists) and §6 (the main-skill shortcut is
  dropped); settles note 0010 §3 rule 5 (last sentence)
- Binding: ADR-0001 §4 and §5, `docs/standards/architecture.md`, design notes 0002 (§3: passes
  do not nest), 0010, 0015, `docs/design/crosscheck.md` §7.1 and §7.5

## 1. Behaviour reference (PoB @ 868135ae)

| What | Where |
|---|---|
| The main output: `initEnv`, one `perform`, Full DPS, then (MAIN) the per-skill cost checks and the `Spec:*` totals | `Modules/Calcs.lua:508-575` (`buildOutput`) |
| Harvested fields, merge rules, `mergeFullDPSPass` | `Calcs.lua:151-205` |
| `calcFullDPS`: one env per weapon set, a round per Full DPS skill in `activeSkillList` order, the in-place rebuild between rounds, the named entries, the DoT cap, culling | `Calcs.lua:271-476` |
| `buildActiveSkill` (a `skill` pass: fresh `initEnv` with the skill's group override, one perform with `skipEHP`) | `Calcs.lua:479-503` |
| The cache: every perform ends by caching its main skill under its uuid, per mode | `Modules/CalcPerform.lua:3947`, `Modules/Common.lua:913-975` (`cacheSkillUUID`, `cacheData`) |
| The in-place rebuild: ModDBs wiped, the cached parent DBs reused, nodes, items and skills kept, each skill's `skillData` re-derived keeping nine keys | `Modules/CalcSetup.lua:463-534` (`wipeEnv`), `:857-1060`, `:2641-2662` |
| An entry's name and count | `Modules/CalcActiveSkill.lua:268-283`, `Modules/CalcDefence.lua:148-171` |

**State of the code.** Design note 0015 §6 planned `build_output.full_dps` (the main skill's
entry harvested from the main output) and `build_output.spec_totals`. Neither exists on any
branch: no stage writes `SkillDPS`, `FullDPS`, `FullDotDPS` or `Spec:*`. This note replaces the
shortcut with the real rounds; nothing is to be removed.

## 2. What a round inherits (decision)

PoB runs each Full DPS round of one weapon set on **one env rebuilt in place**. From the code:

1. **Kept:** the skill list and every skill object: `SkillCalc` (flags, cfgs), the base skill
   mod list (offence's `ReplaceMod` falls through to it, note 0015 §6), the weapon data, the
   allocated nodes, the item mods and each skill's minion spec (note 0028).
2. **Wiped and rebuilt:** the player, enemy and minion ModDBs with their conditions and
   multipliers; every output (perform resets them); the parent DBs stay as cached.
3. **Re-derived:** each skill's `skillData` is rebuilt from the `SkillData` list of the actor's
   new ModDB and of the skill's mod list as the previous round left it, then the nine keys
   `manaReservationPercent`, `cooldown`, `storedUses`, `CritChance`, `attackTime`,
   `attackSpeedMultiplier`, `soulPreventionDuration`, `totemLevel` and `damageEffectiveness` are
   restored from the previous values. Any other write (offence's, perform's reservation keys,
   `inheritsGemLevel`, `totemBase`) is lost unless a mod re-creates it.

So the engine keeps PoB's lifetime: **one `State` per Full DPS weapon-set env, reused across its
rounds**, never a fresh state per round. This settles note 0010 §3 rule 5: `skillData` writes
survive a round only through the nine kept keys; skill flags and the base list survive whole.

## 3. Envs, modes and the setup override

- `PassEnv` gains `FullDps(u8)` (one per weapon-set env, in creation order) and `Skill(u16)`
  (one per `skill` pass); `Envs` holds `main`, `full_dps: Vec<State>` and `skill: Vec<State>`.
  `SkillRef`s are per state; the root maps skills between envs by `SkillUuid` (below), never by
  index.
- `CalcEnv` gains `mode: CalcMode` (`Main`, `Calculator`). Main pass and `skill` passes are
  `Main`; Full DPS envs are `Calculator`. Only the stages that read `env.mode` take it (the
  trigger cache of note 0029, the party export, M5-33).
- `setup::resolve_with(build, data, &SetupOverride, budget)`, where `SetupOverride { main_group,
  weapon_set }` is `getSocketGroupOverride`; `resolve` is `resolve_with` with no override.
- `SkillUuid` (`skill_uuid.rs`): PoB's `cacheSkillUUID`, `<name>_<slot>_<slot index>_<group
  index>_WS<set>`, computed from the resolved setup; equality is string equality.

## 4. Env construction

- **Main and `skill` envs** are fresh states (`new_state`), as today.
- **Full DPS envs** are built with layered actors (`State::add_layered_actor(actor, 1, …)`): the
  stages whose PoB writes happen inside `if not cachedPlayerDB` (`CalcSetup.lua:970-1054`) write
  the **parent** store, the rest the child: class attributes, base mods (player and enemy),
  level, enemy, config (player and enemy, with custom mods if `ConfigTab` puts them in
  `configTab.modList`; the state test of §9 pins it). Parent first or child first changes float
  sums, so this is not an optimisation.
- **Rebuild steps** (`setup.rebuild`, pushed between rounds of one env): `setup.wipe` clears the
  child stores, conditions, multipliers and outputs of player, enemy and minion; the setup stages
  that write the child run again in their order **except** `setup.skills`; `setup.skill_data`
  re-derives `skillData` as §2.3. Then the `initEnv.exit` checkpoint for player and enemy, which
  the pass-validation instance files expect only between rounds.

## 5. The schedule of one calculation

```
main pass (Main):
  setup; perform for main; offence (player, then minion); perform.exit checkpoints
end
for each weapon-set env E, in PoB's order (the main env's set first):
  fulldps pass on E (Calculator):
    round 1: setup (layered), perform with skip_ehp, offence      -- main skill := round skill
    round k>1: setup.rebuild, initEnv.exit, perform, offence
  end
skill passes (Main), one per skill the cost checks need (§7), each on a fresh env
main pass again:
  build_output.full_dps, build_output.cost_warnings, build_output.spec_totals
end
```

The root keeps the two-phase rule of note 0015 §4: each group of steps is pushed from typed state
the earlier steps left, then run. Passes never nest (note 0002 §3); PoB's nested `skill` passes
(cost checks after Full DPS, trigger sources inside a perform, note 0029) are a `PassEnd`, the
`skill` pass, and the outer pass resumed on its env.

- **The Full DPS plan** is computed after the main pass from the main state: each active skill of
  an enabled group with `includeInFullDPS`, in `activeSkillList` order, with its uuid, group,
  weapon set, display name, count and enabled state. A skill whose count is 0 or that is not
  enabled runs no round.
- **Weapon sets.** A round whose group uses another set runs on that set's env (fresh, built with
  the override); after a cross-set round the next round gets a fresh env, not a rebuild
  (`Calcs.lua:410-413`). If setup composes weapon-set contexts (`weaponSetEnvs`,
  `CalcSetup.lua:2604-2640`), a round reports `fulldps.weapon_set_envs` (`Unsupported`) until a
  fixture needs it.
- **Harvest.** After each round's offence the root reads a `FullDpsPass` (pure data: per actor,
  minion first, the harvested fields, name, count, trigger, `skillPart`, source name, dot scale,
  as `Calcs.lua:358-394`) from the env and keeps it in the calculation, never in another state.
- **Import.** Before the resumed main pass, the root installs the passes into the main state
  (`State::set_full_dps_passes`), and the cached costs (§7). The build-output stages read only
  their own state.

## 6. Build output

- **`tc_core::calc::full_dps`** (pure): `FullDpsActor`, `merge(&mut FullDps, &mut Sources,
  &FullDpsPass)` with `mergeStatsSpec` in order, then `finish` (the named entries in PoB's order,
  `DotDpsCap`, culling). Count 0.5 and the culling ratio are its unit fixtures (note 0015 §9).
- **`build_output.full_dps`** writes `SkillDPS` (in merge order; PoB's empty table with no
  entry), `FullDPS`, `FullDotDPS` on the player. `fulldps.skill_pass` is never reported.
- **`build_output.spec_totals`** as note 0015 §6.
- **`build_output.cost_warnings`**: §7.

## 7. Skill passes and the skill cache

`SkillCache` (per calculation, `skill_cache.rs`) maps `(CalcMode, SkillUuid)` to a `CachedSkill`:
the `cacheData` fields (name, `Speed`, `HitSpeed`, the four costs, `HitChance`,
`AccuracyHitChance`, `PreEffectiveCritChance`, `CritChance`, `TotalDPS`), the percent costs, the
main skill's `<Pool>ReservedPercent` data and the env it came from. The root records an entry
after **every** perform (main pass, each round, each `skill` pass), as `CalcPerform.lua:3947`
does; a later perform of the same key replaces it. The cache starts empty for each calculation:
PoB's `GlobalCache` is empty when the harness calls `buildOutput` (the pass-validation instance
files run exactly one `skill` pass, for the skill that is not the main one).

**Cost checks** (MAIN only, `Calcs.lua:521-563`): for each active skill in order, skipping a bare
default attack of the other set (`:526-529`), a skill with no `Main` entry gets a `skill` pass
(fresh env, `SetupOverride` of its group, main skill := it, `skip_ehp`). Then the root imports one
`CachedCost` per skill and `build_output.cost_warnings` writes `<Cost>Warning`,
`<Cost>WarningList`, `<Cost>PercentCostWarningList`, `EnergyShieldProtectsMana` and
`EternalLifeWarning` in PoB's skill order. Each list is per resource, so PoB's `pairs` over the
resource table orders nothing we write. A skill triggered by Blasphemy is skipped (`:533`).

## 8. Diagnostics

| Mechanic | When |
|---|---|
| `fulldps.weapon_set_envs` | a round needs a composed weapon-set context (§5) |

Each joins `MECHANIC_MESSAGES`. A diagnostic of a round or a `skill` pass is reported in the main
state with its own invocation id (pass `fulldps` or `skill`), so the gate's no-`Unsupported` rule
sees it.

## 9. Tests

- **Unit:** the merge block (count 0.5, culling, named entries, DoT cap, an entry with
  `TotalDPS = 0` adds nothing but its ailments); `SkillUuid` on hand-built groups; the plan's
  order, disabled and zero-count skills.
- **State:** a rebuilt Full DPS env equals a fresh layered one in every store, except the kept
  skill state of §2.1 and the nine keys of §2.3; a `skillData` write by offence is gone after
  `setup.skill_data` unless it is one of the nine.
- **Schedule:** our invocation and checkpoint instances equal the mapped PoB instances of
  `pass-fulldps-two-skills-sorceress-l50` and `pass-minion-fulldps-witch-l50` (the latter after
  M5-16), `fulldps` and `skill` passes included.
- **Production:** `SkillDPS`, `FullDPS`, `FullDotDPS`, `Spec:*` and the cost warnings on every
  fixture with a Full DPS skill, against its golden.
- **Crosscheck:** slices `M5-32` (`FullDPS`, `FullDotDPS`, the cost warnings), `M5-32-skill-dps`
  (`/SkillDPS/#n/name`, `dps`, `count`, `trigger`, `skillPart`, `source`), in oracle and parser
  modes, plus the absent keys of single-skill builds.

## 10. Rejected

- A fresh state per round: loses the kept skill flags, base-list rewrites and the nine kept keys.
- Harvesting the main skill's entry from the main output (note 0015 §6): differs whenever MAIN and
  CALCULATOR differ (triggers, party), and the pass-validation traces expect its round anyway.
- A stage reading another env's state: stages share only their own `State` (ADR-0001 §5); the
  root imports typed records instead.
- Reusing PoB's Full DPS result cache (`fullDPSCache`): CALCULATOR-only, for repeated calls; M6's
  optimiser decides whether to cache rounds.

## 11. Branches

Each at most 1,000 changed lines. Until `m5-13e-nondamaging-review` merges, the engine branches
start from it (it holds the M5 offence and ailment stages, through `m5-14c`).

| Branch | Content | After | Fixtures and tests |
|---|---|---|---|
| `m5-32a-full-dps-merge` | `tc_core::calc::full_dps`, unit tests (§6) | — (parallel) | goldens of `port-skills-fractional-count-fulldps-sorceress-l50`, `proj-two-skill-sorceress-l50` by hand |
| `m5-32b-envs` | `PassEnv::{FullDps, Skill}`, `Envs` vectors, `CalcMode`, `SetupOverride`, `resolve_with`, `SkillUuid` | — (parallel) | uuid units; existing schedule tests unchanged |
| `m5-32c-env-rebuild` | layered Full DPS envs, `setup.wipe`, `setup.skill_data`, `initEnv.exit` | b | state tests of §9 |
| `m5-32d-rounds` | the plan, rounds, harvest, import, `build_output.full_dps`, `build_output.spec_totals` | a, c | instance test on `pass-fulldps-two-skills-sorceress-l50`; production test |
| `m5-32e-skill-cache` | `SkillCache`, cost-check `skill` passes, `build_output.cost_warnings` | d | instance test incl. the `skill` pass; cost-warning fixture |
| `m5-32f-slices` | fixtures below (harness), slices of §9, checkpoint-map rows for `fulldps`/`skill` instances (protected paths) | d, e | — |

New fixtures (M5-27 wave, control variants generated): `fulldps-three-skills-sorceress-l50`
(two rebuilds), `fulldps-best-ignite-sorceress-l50` (two igniting skills: the best-ailment entry
and its `source`), `fulldps-weapon-set-two-witch-l50` (a round on the second set),
`fulldps-disabled-group-witch-l50` (an excluded and a zero-count skill),
`cost-warning-mana-sorceress-l1` (a skill whose cost exceeds unreserved mana).
