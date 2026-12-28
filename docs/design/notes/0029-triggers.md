# 0029 · Triggers: meta gems, energy and the trigger-rate handlers (M5-17, M5-18)

- Status: proposed; implemented by M5-17 (`m5-17a` onwards) and M5-18 (`m5-18a` onwards).
- Task: PLAN M5-17, M5-18
- Requires: M5-32 (design note 0030: `skill` passes, `SkillCache`, `SkillUuid`, `CalcMode`), the
  offence stages of note 0010 (which already read `skillData.triggered`, `triggerRate`,
  `triggerTime` and `triggerOverlapsDuration`), M5-13 (the ailment outputs ailment energy reads)
- Binding: ADR-0001 §4 and §5, `docs/standards/{architecture,rust}.md`, design notes 0002 (§3),
  0010 (§5, order-dependent sums), 0030

## 1. Behaviour reference (PoB @ 868135ae, `Modules/CalcTriggers.lua`)

| What | Where |
|---|---|
| Entry: a disabled main skill returns; a config by the main skill's id runs the default handler; else an energy meta gem by the `triggeredBy` support's id; else self-cast is assumed | `:1022-1044` |
| `triggeredBy`: the one `isTrigger` support effect of a skill; two disable it | `Modules/CalcActiveSkill.lua:781-790` |
| Energy: socketed skill cost, the meta skill, maximum energy, hit energy, freeze rate, ailment energy, rounding, block and dodge energy, the nine meta configs | `:57-430` |
| `metaGemTriggerHandler`: capacity, energy multiplier, source, refund outcomes, events per trigger, cooldown and invocation caps, outputs | `:442-637` |
| Comparers, cooldown alignment, `isSupportedBy`, `defaultTriggerHandler` | `:639-937` |
| The thirty trigger configs | `:959-1014` |
| Source data: a source's cached calculation, or a `skill` pass with the main skill limited | `:277-318` (`isUseSource`, `isHitSource`, `getSourceData`), `Modules/Calcs.lua:479-503` |
| Called per perform for the player, then the minion | `Modules/CalcPerform.lua:3743`, `:3751` |

## 2. Where triggers sit

One stage, `triggers` (`stages/triggers.rs` with children), invoked for the player after its
defence and before its offence, and for the minion likewise (note 0028), scope
`(actor, main skill)`, as the `triggers.entry`/`triggers.exit` instances key it. It writes the
`Triggers` family (`SkillTriggerRate`, `TriggerRateCap`, `EffectiveSourceRate`,
`EnergyPerSecond`, `MaxEnergy`) and `Speed` for the default handler, adds the source's
`TriggeredSkillMod` mods to the main skill's mod list, and sets the main skill's `triggered`,
`triggerRate`, `triggerSourceUUID`, `triggerOverlapsDuration` and `ignoresTickRate` data. The
display strings PoB keeps on the skill (`infoTrigger`, `infoMessage`, `infoMessage2`) become
`SkillCalc::trigger_info`, which the Full DPS harvest reads (`trigger` of a `SkillDPS` entry,
note 0030 §5).

The two tables are code, as in PoB: `TRIGGER_CONFIGS` keyed by granted effect id (§4) and
`META_GEM_CONFIGS` keyed by the hidden support's id (§3), each entry a typed record with the
same switches (`comparer`, `source`, `on_use`, `overlaps_duration`, `rate_mult`, `from_support`,
`allow_triggered`, `chance_from_mods`, `assume_every_hit_kills`; `event`, `energy`, `energy_stat`,
`on_crit`, `allow_fake_hit`, `keep_excess`).

Setup records what the stage needs: `SkillCalc::triggered_by` (the support effect's id and gem
instance, from `isTrigger`, which `skills.jsonl` carries) and the gem instance's `triggerChance`
for item-granted skills (`CalcSetup.lua:2031`).

## 3. Sources: skill passes, planned before the stage (decision)

A handler needs other skills' finished calculations (`cachedData`: speed, hit and crit chance,
the stored averages, `DpsMultiplier`, ailment outputs, the source's `EnergyGeneratedFromSkill`
more and its `combinesHitsWhenDualWielding`). PoB computes them on demand, inside the perform. The
engine plans them:

1. After the actor's defence steps run, the root computes the **trigger plan** from the state:
   the handler the main skill takes (§2's entry rules) and its candidate sources, in
   `activeSkillList` order, by PoB's filters (`isUseSource`, `isHitSource`, `sourceCond`,
   `fromSupport`, the weapon set, `disable`, `triggered`, the limited set).
2. For each candidate without a usable entry, a `skill` pass runs (note 0030 §7: fresh env, the
   group's override, main skill := the candidate, `skip_ehp`) with the limited set of
   `getSourceData` (the outer main skill added). In `Main` mode an entry of the `SkillCache`
   is usable; in `Calculator` mode only an entry from the same Full DPS call is (PoB's
   `triggerSourceCache`), so a Full DPS round recomputes a source once per call.
3. The root imports one `SourceSkill` per candidate into the actor's state
   (`State::set_trigger_sources`) and pushes `triggers` and the offence stages.

A `skill` pass may itself plan triggers; the limited set grows by one per level, so the depth is
at most the number of skills, and every pass is charged to the budget. The plan only decides
which passes run; the stage applies PoB's comparisons in PoB's order to the imported records, so
the source choice stays in the stage. The `skill` passes appear as `PassEnd`, the passes, then
the outer pass resumed (note 0002 §3).

## 4. Handlers

**Meta gems (M5-17).** `tc_core::calc::trigger` holds the pure blocks: `socketed_energy`,
`max_energy` (with `maxEnergyFromSocketedSkills` and invocations), `round_energy`
(`floor(e × m × 100 + 1e-9) / 100`), `hit_energy`, `ailment_energy`, `freeze_rate` (PoB's
simulation, 32 skipped and 32 measured freezes), `refund_outcomes` and `events_per_trigger`. The
stage runs `metaGemTriggerHandler` in order: maximum energy, the invocation capacity check, energy
multiplier, the config's energy (hit sources compared by trigger rate), rounding, the zero-energy
exits, refunds, events, the cooldown cap, the invocation cap, outputs and data. Energy sources:

| Config | Energy | Reads |
|---|---|---|
| Cast on Critical, Cast on Melee Hit (two) | hit energy | source records, `MonsterPower`, `EnemyAilmentThreshold` |
| Cast on Elemental Ailment, Elemental Invocation | ailment energy | source records' shock, ignite and freeze outputs |
| Cast on Block, Curse on Block | block energy | the player's evade, dodge and block chances, `enemySkillTime` |
| Cast on Dodge | dodge metres | `DodgeRoll*` mods, `MovementSpeedMod`, `ActionSpeedMod` |
| Cast on Charm Use | charm charges | `Multiplier:CharmChargesUsedPerSecond` |

**Trigger configs (M5-18).** The stage runs `defaultTriggerHandler`: the best source by the
config's comparer (`defaultComparer`, `critComparer`, `elementalCritComparer`), its trigger
mods, the trigger rate (use or hit speed), cooldown through the shared `calcSkillCooldown`
(already in the skill data stage), `cooldownMode`, the chance (hit or crit chance, both hands for
`doubleHitsWhenDualWielding`, `triggerChance`, `TriggerChance` mods), the tick-rate or
cooldown-alignment rate, `rateMult` (Elemental Expression's attribute share), outputs and data.

## 5. Order-sensitive arithmetic

The refund outcomes are built and summed with `pairs` on number keys: each outcome's chance
accumulates into the next table (`:507-512`), and `events` and `averageCost` sum over the last
one (`:521-525`), in an order PoB does not fix in a way we can reproduce. The block sums them in every
order of the outcome keys when there are at most six; when the sums differ between orders, or
there are more than six keys, the stage reports `triggers.energy_refund_order` and uses ascending
key order, as note 0010 §5 does for conversions. With no refund or consume-half chance there is
one key and no report.

## 6. Diagnostics (`Unsupported`)

| Mechanic | When | Until |
|---|---|---|
| `triggers.meta_gem`, `triggers.config` | from `m5-17a`, a main skill a handler would treat | M5-17, M5-18 lift them |
| `triggers.block_energy` | a block meta gem while the engine writes no block or evade chances | M5-06 |
| `triggers.energy_refund_order` | §5 | — |

PoB's self-cast exits (`assumeSelfCast`, and a `triggeredBy` support with no energy) are
reproduced, not reported: the result is PoB's. `m5-17a` adds the stage with only these reports, so a triggered main skill no longer gives a
silent self-cast result. Each id joins `MECHANIC_MESSAGES`.

## 7. Tests

- **Unit:** each pure block on hand-checked values (rounding at the 0.01 floor, the freeze
  simulation against PoB's numbers for three rates, refund outcomes for one and two skills,
  order detection); each comparer; cooldown alignment.
- **Stage:** each config switch; each self-cast exit; the trigger mods added in order; source
  choice ties (PoB keeps the first).
- **Plan:** candidates and limited sets on hand-built states; `Main` reuses a cached source,
  `Calculator` recomputes once per Full DPS call; the instances of a fixture whose source needs a
  `skill` pass equal PoB's.
- **Production and crosscheck:** slices `M5-17` and `M5-18`, keys `SkillTriggerRate`,
  `TriggerRateCap`, `EffectiveSourceRate`, `EnergyPerSecond`, `MaxEnergy`, `Speed`, `TotalDPS`, and
  `/SkillDPS/#n/trigger` on Full DPS fixtures, in oracle and parser modes.

## 8. Rejected

- Computing sources inside the stage: a stage would run other passes and read other states.
- A global cache across calculations: PoB's is per process; ours is per request (note 0030 §7).
- Data-driven configs from the dump: the configs are code at the pin, not data.

## 9. Branches

Each at most 1,000 changed lines; engine branches start from the M5-32 stack (`m5-32e`) or main
once it lands.

| Branch | Content | After | Fixtures and tests |
|---|---|---|---|
| `m5-17a-trigger-stage` | `triggered_by`, `triggerChance`, `trigger_info`, the `triggers` stage for player and minion with the §6 reports, checkpoint rows for `triggers.exit` | `m5-13e` (parallel to M5-32) | schedule test; report on a meta fixture |
| `m5-17b-trigger-blocks` | `tc_core::calc::trigger` (§4, §5) | — (parallel) | units |
| `m5-17c-trigger-plan` | the plan, source `skill` passes, `SourceSkill` import | `m5-32e`, `m5-17a` | plan tests |
| `m5-17d-meta-handler` | §4 meta handler and the nine configs; lifts `triggers.meta_gem` | b, c | meta fixtures |
| `m5-18a-default-handler` | §4 default handler and the thirty configs; lifts `triggers.config` | c | config fixtures |
| `m5-18b-trigger-slices` | fixtures, slices `M5-17`, `M5-18` | d, `m5-18a` | — |

New fixtures (M5-27, controls generated): `meta-cast-on-crit-spark-ranger-l50` (an attack source
and a socketed spell), `meta-cast-on-melee-hit-warrior-l50`, `meta-cast-on-ailment-sorceress-l50`
(shock and ignite), `meta-elemental-invocation-sorceress-l50` (capacity), `meta-cast-on-dodge-
monk-l50`, `meta-cast-on-charm-shaman-l90`, `meta-refund-chance-sorceress-l50` (two socketed
skills), `meta-no-source-sorceress-l50` (self-cast exit), `trigger-mana-flare-sorceress-l50`,
`trigger-fan-the-flames-warrior-l50`, `trigger-impending-doom-witch-l50` (on use),
`trigger-elemental-expression-invoker-l50` (`rateMult`), and one Full DPS build with a triggered
skill (the `trigger` field).
