# 0029 · Triggers: meta gems, energy and the trigger-rate handlers (M5-17, M5-18)

- Status: proposed; implemented by M5-17 (`m5-17a` onwards) and M5-18 (`m5-18a` onwards), after
  the bump to PoB 60e8e7c4b (release 0.28.1). Every citation is at 60e8e7c4b; §10 lists what
  changed from 868135ae.
- Task: PLAN M5-17, M5-18
- Requires: M5-32 (design note 0030: `skill` passes, `SkillCache`, `SkillUuid`, `CalcMode`, the
  resumable pass stack), the offence stages of note 0010 (which already read
  `skillData.triggered`, `triggerRate`, `triggerTime` and `triggerOverlapsDuration`), M5-13 (the
  ailment outputs ailment energy reads)
- Amends: design note 0030 §7 (the fields a `CachedSkill` holds)
- Binding: ADR-0001 §4 and §5, `docs/standards/{architecture,rust}.md`, design notes 0002 (§3),
  0010 (§5, order-dependent sums), 0030

## 1. Behaviour reference (PoB @ 60e8e7c4b, `Modules/CalcTriggers.lua`)

| What | Where |
|---|---|
| Entry (§2) | `:1193-1216` |
| `triggeredBy`: the one `isTrigger` support effect of a skill; two disable it | `Modules/CalcActiveSkill.lua:819-828` |
| Energy: socketed skill cost, the meta skill, maximum energy, hit energy, freeze rate, ailment energy, rounding, hit, block and dodge energy, the nine meta configs | `:57-426` |
| `assumeSelfCast`, `metaGemTriggerHandler`: exits, capacity, energy multiplier, source, refund outcomes, events per trigger, cooldown and invocation caps, outputs | `:427-630` |
| Comparers, `findTriggerSkill`, cooldown alignment, `isSupportedBy` | `:632-717` |
| Living Lightning: which skills, whether a bolt can be triggered | `:719-765` |
| `defaultTriggerHandler`, with the optional `sourceRate` | `:767-990` |
| Doom Blast's source rate, Doedre's frogs, Plague Bearer | `:1011-1121` |
| The 29 trigger configs | `:1124-1182` |
| Source data: `isUseSource`, `isHitSource`, `getSourceData` (a `skill` pass with the main skill limited) | `:272-314`, `Modules/Calcs.lua:492-518` |
| The source cache of one Full DPS call | `Calcs.lua:279`, `:332`, `CalcTriggers.lua:296-314` |
| Called per perform for the player, then the minion | `Modules/CalcPerform.lua:3812`, `:3820` |

## 2. Where triggers sit, and the entry rule

One stage, `triggers` (`stages/triggers.rs` with children), invoked for the player after its
defence and before its offence, and for the minion likewise (note 0028 §4), scope
`(actor, main skill)`, as the `triggers.entry`/`triggers.exit` instances key it. It writes the
`Triggers` family (`SkillTriggerRate`, `TriggerRateCap`, `EffectiveSourceRate`,
`EnergyPerSecond`, `MaxEnergy`, the Plague Bearer outputs) and `Speed` for the default handler,
adds `TriggeredSkillMod` mods to the main skill's mod list, and sets the main skill's
`triggered`, `triggerRate`, `triggerSourceUUID`, `triggerOverlapsDuration` and
`ignoresTickRate` data. The display strings PoB keeps on the skill (`infoTrigger`,
`infoMessage`, `infoMessage2`) become `SkillCalc::trigger_info`, which the Full DPS harvest
reads (`trigger` of a `SkillDPS` entry, note 0030 §5).

**Entry, in PoB's order** (`:1193-1216`):

1. no actor, or a disabled main skill: return;
2. a `TRIGGER_CONFIGS` entry for the main skill's granted effect id: its handler (the default
   one unless the entry names another), return;
3. no `triggeredBy`, or no `energyPerCastTimeMs` in the main skill's data: **return with the
   skill untouched**; a `skillData.triggered` that setup or a mod set stays;
4. a `META_GEM_CONFIGS` entry for `triggeredBy` and a meta skill (`findMetaGemSkill`, `:68-75`):
   the meta handler;
5. otherwise `assume_self_cast` ("… is not supported yet"), which clears `triggered`.

The two tables are code, as in PoB: `TRIGGER_CONFIGS` keyed by granted effect id and
`META_GEM_CONFIGS` keyed by the hidden support's id, each entry a typed record with the same
switches (`comparer`, `source_cond`, `trigger_on_use`, `overlaps_duration`, `rate_mult`,
`source_rate`, `handler`, `from_support`, `allow_triggered`, `chance_from_mods`,
`assume_every_hit_kills`; `event`, `energy`, `energy_stat`, `source_energy`, `on_crit`,
`allow_fake_hit`, `keep_excess`).

Setup records what the stage needs: `SkillCalc::triggered_by` (the support effect's id and gem
instance) and the gem instance's `triggerChance` for item-granted skills
(`CalcSetup.lua:2138`).

## 3. Sources: one selection function, two callers (decision)

A handler needs other skills' finished calculations. PoB computes them on demand, inside the
perform. The engine splits each handler in two:

- **`select`** (`stages/triggers/select.rs`): a pure function of the state and the run's answer
  list over the current pass's cache. It runs the handler's control flow **up to and including
  its last source read**, with every exit in PoB's order: the entry rule (§2), `maxEnergy <= 0`, the
  invocation capacity, the energy function (block, dodge and charm read no source), the
  candidate loops of `hitEnergy` (`:322-345`), `defaultTriggerHandler` (`:776-788`),
  Doom Blast's Hexblast search (`:1029-1035`, only when `doomBlastSource` is `hexblast` and the
  curse is not a curse zone) and Plague Bearer (`:1083-1094`), including their comparisons. It
  returns `Selected(TriggerSelection)`, an exit, or `NeedSource(candidate)` at the first lookup
  the answer list (below) cannot answer.
- **`apply`** (the stage): runs `select` again over the same answer list (every lookup now
  answers), then the rest of the handler from the selection: trigger mods, rates, cooldowns,
  chances, outputs and data.

**The answer list.** For each handler run (one `triggers` invocation, or one Living Lightning
check, §4) the root keeps `SourceAnswers`: an ordered list with one answer per lookup, in call
order, each `Entry(CachedSkill)` or `NoEntry`. The `n`-th lookup of a run of `select` takes the
`n`-th answer; no lookup is ever answered by uuid from an earlier position. A lookup past the end
of the list is answered, then appended, as `getSourceData` does (`:296-314`):

1. in a pass with a cache (the main pass and `Main` `skill` passes: the `SkillCache`'s
   `(Main, uuid)` entry; the Full DPS env: its trigger source cache), a cache hit is appended as
   `Entry` without a pass;
2. otherwise (a cache miss, or a `Calculator` `skill` pass, which has no source cache) `select`
   returns `NeedSource(candidate)`. The root ends the current pass, runs the `skill` pass for the
   candidate (note 0030 §7: fresh env, `SetupOverride` of its group, main skill := it, `skip_ehp`,
   the caller's mode, limited set = the caller's plus the caller's main skill), resumes the pass,
   and appends what the `SkillCache` then holds for `(mode, uuid)`: `Entry`, or `NoEntry` when
   `buildActiveSkill` found no skill and nothing is cached (`Calcs.lua:509-517`). In `Calculator`
   mode that may be an older entry of the same uuid, as in PoB. In the Full DPS env an `Entry` is
   also stored in the trigger source cache.

**The root's loop.** After the actor's defence steps the root calls `select` with an empty list,
and after each appended pass answer calls it again from the start. Each run consumes the whole
list and adds at most one pass, so the loop ends, and every new lookup position that misses runs
exactly one pass: PoB's pass count, also where PoB recomputes the same source twice. When
`select` returns anything but `NeedSource`, the root pushes `triggers` (which reads the same
list) and the offence stages. Candidates are thus decided **one at a time**: a source pass may
record entries (its own trigger sources) that a later candidate then finds, as in PoB. The resumable pass stack of note 0030 (`m5-32c`) carries the nesting
(round → source pass → nested source pass); the limited set grows by one per level, so the depth
is at most the number of skills, and every pass is charged to the budget.

**Lookups** (`getSourceData`, `:296-314`), by the pass that asks:

| Asking pass | Usable entry | New entry recorded in |
|---|---|---|
| main pass, or a `skill` pass in `Main` mode | any `(Main, uuid)` entry of the `SkillCache` | the `SkillCache` (every perform records itself, note 0030 §7) |
| the Full DPS env (rounds and rebuilds), `Calculator` | only an entry of this call's **trigger source cache**, filled by `getSourceData`'s own passes, never by a round's perform | the trigger source cache and the `SkillCache` |
| a `skill` pass in `Calculator` mode (a nested source) | none: PoB gives it no source cache and recomputes each lookup (`:301-303`) | the `SkillCache` only |

**What a source carries.** `SourceSkill { candidate: SkillRef, cached: CachedSkill }`:
`candidate` is the skill in the **current** state, whose per-perform mod list gives the
`TriggeredSkillMod` mods (`:23-29`; for meta gems, the meta skill's) and whose data gives
`doubleHitsWhenDualWielding`; `cached` is the source pass's record (note 0030 §7, amended:
`DpsMultiplier`, `HitChance`, `CritChance`, the stored averages and per-type unmitigated values
by hand, `EnemyAilmentThreshold`, `ShockChance`, `IgniteChancePerHit`, `FreezeBuildupAvg`,
`FreezeDurationMod`, `IgniteUnmitigatedDamage`, `PoisonDPSUnmitigated`, `Repeats`, `Duration`,
`SkillTriggerRate`, the source skill's `skillData` and `EnergyGeneratedFromSkill` more, its
env's `UsingMartialWeapon`). PoB's entry holds references to the source env and skill; a
snapshot is equal because no env such an entry points to is performed again before it is read
(the source passes' envs are fresh; the Full DPS env's own entries are never read as sources).

## 4. Handlers

**Meta gems (M5-17).** `tc_core::calc::trigger` holds the pure blocks: `socketed_energy`,
`max_energy` (with `maxEnergyFromSocketedSkills` and invocations), `round_energy`
(`floor(e × m × 100 + 1e-9) / 100`), `hit_energy`, `ailment_energy`, `freeze_rate` (PoB's
simulation, 32 skipped and 32 measured freezes), `refund_outcomes` (§5) and `events_per_trigger`.

| Config | Energy | Reads |
|---|---|---|
| Cast on Critical, Cast on Melee Hit (two) | hit energy | source records, `MonsterPower`, `EnemyAilmentThreshold` |
| Cast on Elemental Ailment, Elemental Invocation | ailment energy | source records' shock, ignite and freeze outputs |
| Cast on Block, Curse on Block | block energy | the player's evade, dodge and block chances, `enemySkillTime` |
| Cast on Dodge | dodge metres | `DodgeRoll*` mods, `MovementSpeedMod`, `ActionSpeedMod` |
| Cast on Charm Use | charm charges | `Multiplier:CharmChargesUsedPerSecond` |

**Trigger configs (M5-18).** The default handler: the best source by the config's comparer
(`defaultComparer`, `critComparer`, `elementalCritComparer`; ties keep the first), its trigger
mods, the trigger rate (use or hit speed, or the config's `sourceRate`: Doom Blast's curse
expiry, replacement or Hexblast rate, Doedre's frog rate), cooldown through the shared
`calcSkillCooldown`, `cooldownMode`, the chance (hit or crit chance, both hands for
`doubleHitsWhenDualWielding`, `triggerChance`, `TriggerChance` mods), the tick-rate or
cooldown-alignment rate, `rateMult` (Elemental Expression), outputs and data. Plague Bearer has
its own handler (stored damage from the best poisoning skill's `PoisonDPSUnmitigated`).

**Living Lightning** (`:719-765`) is not a trigger config: the Full DPS plan of note 0030 asks
`can_trigger_living_bolt`, a `select`-style function over the same lookup, before a Living
Lightning skill's round; the Full DPS root runs the source passes it asks for.

## 5. Order-sensitive arithmetic: the refund table (measured, decision)

The refund outcomes are built and summed with `pairs` over number keys (`:492-521`): each
triggered skill maps the previous table into a new one, accumulating each outcome's chance by key
(`:503-510`), and `events` and `averageCost` sum over the last table (`:517-521`).

**Measurement.** A LuaJIT script, run in the harness image (pinned in `harness/pob.lock.toml`),
reproduced `:490-521` for 1 to 4 socketed skills, cast times 0.6 to 1.5 s, `energyPerCastTimeMs`
10, 12.5 and 20, refund chance 5 to 50 %, consume-half chance 0, 25 and 50 %, five energy-per-
event values, with and without kept excess energy, and repeated costs (9,720 cases). For each
case it compared LuaJIT's own `pairs` order with random orders of both loops (20 to 60 per case)
and with ascending key order, in ULPs of `events`:

| Socketed skills | Worst difference |
|---|---|
| 1 | 2 ULP |
| 2 | 3 ULP |
| 3 | 5 ULP |
| 4 | 9 ULP (ascending order alone: 7 ULP) |

Above two skills the order exceeds the judge's 4-ULP tolerance, so neither a fixed order nor a
report-only rule is enough. LuaJIT's order is deterministic: number keys hash by their bits with
no seed, and the layout follows from the insertion sequence (the same table built twice iterated
identically). Both loops matter: the first decides each key's sum and the next table's insertion
order, the second the final sums.

**Decision.** `tc_core::lua_table::NumberTable<V>`: a map from `f64` keys that mirrors LuaJIT 2.1's
table layout for number keys (the array part with slot 0 and its sizing on rehash, the hash part's
power-of-two size, the main position from the key's bits, collision chains and the free-slot
cursor, re-insertion order on resize) and iterates in `lj_tab_next` order (array part, then hash
nodes). Over it:

- `refund_outcomes`: each table (`refunds`, then each `nextRefunds`, a new empty `NumberTable`
  per socketed skill) is iterated in `NumberTable` order; for each key and each outcome with a
  positive chance, in outcome order, `chance × outcome chance` is added to the next table's value
  for the key `amount + outcome cost`, the key compared as an exact `f64` (a new key is inserted,
  an existing one updated in place);
- `events_per_trigger`: `events` and `averageCost` are summed in **one** shared pass over the
  final table in `NumberTable` order, as `:517-521` does.

The order script, its fixture and the regeneration command live in `crates/core/tests/`
(`lua_table_order.lua`, `lua_table_order.json`, the command in the test's doc comment); the
script runs in the harness image pinned in `harness/pob.lock.toml`, through `heavy.sh`. It dumps
`pairs` orders for tables of 1 to 200 keys from the refund generator and from random integer and
half-integer keys. Nothing goes under `harness/`. No `Unsupported` report is needed. If a
future LuaJIT in the harness changes the order, the fixture test fails at the pin bump.

## 6. Diagnostics (`Unsupported`)

| Mechanic | When | Until |
|---|---|---|
| `triggers.meta_gem`, `triggers.config` | from `m5-17a`, a main skill a handler would treat | `m5-17e`, `m5-18a` lift them |
| `triggers.block_energy` | a block meta gem while the engine writes no block or evade chances | M5-06 |

PoB's self-cast results (§2 rules 3 and 5, and the handlers' `assumeSelfCast` exits) are
reproduced, not reported. `m5-17a` adds the stage with only these reports, so a triggered main
skill no longer gives a silent self-cast result. Each id joins `MECHANIC_MESSAGES`.

## 7. Tests

- **Unit:** each pure block on hand-checked values (rounding at the 0.01 floor, the freeze
  simulation against PoB's numbers for three rates, refund outcomes for one to four skills);
  `NumberTable` against the LuaJIT order fixture; each comparer; cooldown alignment; Doom Blast's
  three modes; the frog rate.
- **Selection:** each exit in order on hand-built states; the entry rule (rule 3 keeps
  `triggered`, rule 5 clears it); `NeedSource` for the first missing candidate only; a second call
  after the import continues past it; a source recorded by an earlier source pass is used without
  a pass in `Main` mode; `Calculator` uses only the trigger source cache in the Full DPS env; in a
  `Calculator` `skill` pass with no source cache, every lookup position runs its own pass (two
  lookups of one uuid run two passes) and the loop ends; a failed pass (no skill found, nothing
  cached) appends `NoEntry`, the candidate is skipped and the loop ends, and in `Calculator` mode
  an older entry of that uuid is returned instead; `apply` sees the same answers as the last
  `select`; trigger mods read from the current state's candidate.
- **Schedule:** the instances of a fixture whose source needs a `skill` pass, and of one whose
  source pass needs another, equal PoB's.
- **Production and crosscheck:** slices `M5-17` and `M5-18`, keys `SkillTriggerRate`,
  `TriggerRateCap`, `EffectiveSourceRate`, `EnergyPerSecond`, `MaxEnergy`, `Speed`, `TotalDPS`, and
  `/SkillDPS/#n/trigger` on Full DPS fixtures, in oracle and parser modes.

## 8. Rejected

- Computing sources inside the stage: a stage would run other passes and read other states.
- A separate trigger plan copying the handlers' exits: two copies of the control flow drift; the
  selection function is the handler's own first half.
- Deciding all source passes up front: a source pass can record another candidate's entry.
- Answering lookups by uuid: a `Calculator` pass without a source cache, or a pass that caches
  nothing, would ask for the same pass forever, and PoB's repeated passes would be skipped.
- A fixed or ascending refund order, or an `Unsupported` report on order-sensitive cases: the
  measurement shows misses beyond tolerance with three or more socketed skills, which builds use.
- A global cache across calculations: PoB's is per process; ours is per request (note 0030 §7).

## 9. Branches

Each at most 1,000 changed lines, after the pin bump; engine branches start from the M5-32 stack
(`m5-32c`) or main once it lands.

| Branch | Content | After | Fixtures and tests |
|---|---|---|---|
| `m5-17a-trigger-stage` | `triggered_by`, `triggerChance`, `trigger_info`, the `triggers` stage for the player with the §6 reports, checkpoint rows for `triggers.exit` | the bump (parallel to M5-32) | schedule test; report on a meta fixture |
| `m5-17b-trigger-blocks` | `tc_core::calc::trigger` (§4) without the refund blocks | — (parallel) | units |
| `m5-17c-lua-number-table` | `tc_core::lua_table::NumberTable`; `crates/core/tests/lua_table_order.{lua,json}` (script run in the pinned harness image through `heavy.sh`, command in the test's doc comment); `refund_outcomes`, `events_per_trigger` | — (parallel) | fixture test; refund units |
| `m5-17d-trigger-select` | `select` over `SourceAnswers`, the root's loop over the pass stack, the trigger source cache, `SourceSkill` import, the `CachedSkill` fields of §3 | `m5-32c`, `m5-17a` | selection and schedule tests |
| `m5-17e-meta-handler` | meta `apply` and the nine configs; lifts `triggers.meta_gem` | b, c, d | meta fixtures |
| `m5-18a-default-handler` | default `apply`, the 29 configs, `sourceRate`, Plague Bearer; lifts `triggers.config` | d | config fixtures |
| `m5-18b-living-lightning` | `can_trigger_living_bolt` and its use in the Full DPS plan; lifts `fulldps.living_lightning` | d, `m5-32d1` | Living Lightning fixture |
| `m5-18c-trigger-slices` | fixtures, slices `M5-17`, `M5-18` | e, `m5-18a`, `m5-18b` | — |

The minion's `triggers` invocation is wired by whichever of `m5-17a` and `m5-16b` (note 0028)
lands second.

New fixtures (M5-27, controls generated): `meta-cast-on-crit-spark-ranger-l50` (an attack source
and a socketed spell), `meta-cast-on-melee-hit-warrior-l50`, `meta-cast-on-ailment-sorceress-l50`
(shock and ignite), `meta-elemental-invocation-sorceress-l50` (capacity),
`meta-cast-on-dodge-monk-l50`, `meta-cast-on-charm-shaman-l90`,
`meta-refund-chance-sorceress-l50` (three socketed skills, so the order matters),
`meta-no-source-sorceress-l50` (self-cast exit), `trigger-mana-flare-sorceress-l50`,
`trigger-fan-the-flames-warrior-l50`, `trigger-impending-doom-witch-l50` (on use),
`trigger-doom-blast-hexblast-witch-l50` (`doomBlastSource = hexblast`: a second source search),
`trigger-elemental-expression-invoker-l50` (`rateMult`), `trigger-plague-bearer-witch-l50`,
`trigger-nested-source-witch-l50` (a source that is itself triggered, `allowTriggered`),
`fulldps-living-lightning-sorceress-l50`, and one Full DPS build with a triggered skill (the
`trigger` field).

## 10. Changes from 868135ae

- A hit source is a skill with the `hit` flag (`:287-290`), not an attack or damage skill type.
- New configs: Plague Bearer (own handler), Blood Nova, Doom Blast Two (`sourceRate`), Chaos Frog
  Explosion (`sourceRate`); 25 configs became 29. The default handler gained `sourceRate`
  (`:802-885`).
- Living Lightning (`:719-765`) gates Full DPS rounds (note 0030 §5).
- The entry function, the meta handler, the energy blocks and the refund loops are unchanged
  apart from line numbers.
