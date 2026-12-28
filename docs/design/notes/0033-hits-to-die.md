# 0033 · Defence estimations B: stun, hits to die and the maximum hit (M5-08)

- Status: proposed; implemented by M5-08 (`m5-08a` to `m5-08d`).
- Task: PLAN M5-08; the rest of `calcs.buildDefenceEstimations` after note 0032
- Requires: M5-07 (damage taken, taken from hit, the EHP pools)
- Binding: ADR-0001 §4 and §5, design notes 0002 §9 and 0032, `docs/standards/{architecture,rust}.md`

## 1. Behaviour reference (PoB @ 868135ae)

All in `Modules/CalcDefence.lua`.

| What | Lines | Branch |
|---|---|---|
| Stun threshold, avoid chance, stun and block duration, self stun chance | `:2711-2827` | a |
| The enemy's skill time (in `calcs.defence`), `calcs.actionSpeedMod` (`CalcPerform.lua:1231`) | `:1631` | c |
| Pool reduction by one hit (`calcs.reducePoolsByDamage`, `calcLifeHitPoolWithLossPrevention`) | `:461-704` | b |
| Hits to die (`numberOfHitsToDie`), mitigated hits, total hits, total EHP, survival time | `:2021-2187`, `:3214-3412` | b, c |
| Life loss prevented over time and its degen | `:3503-3558` | c |
| Maximum hit per type (`calcs.takenHitFromDamage`, `damageMitigationMultiplierForType`), the second minimum | `:426-459`, `:3608-3833` | d |
| EHP against damage over time | `:3835-3845` | d |

Done is slice `M5-08`, which each branch extends: every key exact against the golden and the
trace's `buildDefenceEstimations.exit` capture on the M5-07 fixtures, which already reach stun,
block, deflection, life loss prevention, armour against every type and damage taken as another
type with real values.

## 2. Schedule

Three stages join `EstimationStages`, in PoB's order; none mutates state.

| Stage | Position | Writes |
|---|---|---|
| `defence.stun` | after `defence.taken_from_hit` | `Stun` |
| `defence.hits_to_die` | after `defence.ehp_pools` | `HitsToDie` |
| `defence.maximum_hit` | last | `MaximumHit`, and `EhpPools`' `<type>TotalHitPool` |

PoB adds the ward, aegis, guard and the allies to each `<type>TotalHitPool` once the hits to die
no longer read it; `defence.maximum_hit` rewrites it so, which is the value the exit capture
holds. `enemySkillTime` belongs to `calcs.defence`, so `defence.hit_avoidance` writes it, after
the dodge chances as PoB does. With the last stage in, the checkpoint row stays `coupled` only
for what M5-08 leaves out (§5).

## 3. Stun (`defence.stun`)

- **Threshold.** The base is a share of energy shield or mana under their flags, the `Life`
  `BASE` sum under `ChaosInoculation`, else the life; `AddESToStunThreshold` adds a share of the
  energy shield. Then `(base + StunThreshold BASE) · (1 + inc/100) · more`.
- **Avoidance.** 0 under `StunImmune`, else `100 − min(AvoidStun, 100)`, halved while the energy
  shield is above the total damage taken from a hit, unless `EnergyShieldProtectsMana`.
- **Durations.** At 100 avoidance both are 0; otherwise the base duration by the increased
  duration over the stun (and for blocks, stun and block) recovery, rounded up to a server tick.
- **Self stun chance.** The damage taken from a hit plus a quarter of the physical, by
  `PhysicalStunMult` (the `Average` category), by `StunBaseMult` over the threshold, at most 100;
  0 unless above `MinStunChanceNeeded`; then scaled by the chance not to avoid.

## 4. Hits to die (`defence.hits_to_die`)

The pool reduction (`tc_core::calc::hit_pools`) is a pure block over a snapshot of the outputs it
reads: the allies take their share first (§5), then each type's aegis, the shared elemental and
shared aegis, its guard and the shared guard, in `dmgTypeList` order; then, in reverse order, the
energy shield (with the bypass, doubled chaos damage and eternal life), mind over matter, the life
loss prevented above and below half life, life down to 1, the ward, the rest of life, and the
overkill. Hits to die repeats it on full pools, gains on block and suppression applied between
hits, and speeds up with a nested run at `ehpCalcSpeedUp` (4 with life loss prevention, recoup or
gains), sharing `ehpCalcMaxIterationsToCalc` across the nesting; Vaal Arctic Armour mitigates its
first hits (`m5-08b` adds the block, `m5-08c` the stage). The configured damage chance multiplies block, suppression and deflection effects and
the chance a type's avoidance fails. The life loss lost over time comes from the mitigated run
only, as PoB resets it before that run; slice `M5-08-life-loss` holds those keys for the fixtures
that prevent life loss.

The maximum hit (`tc_core::calc::max_hit`, `m5-08d`) puts the ward, the largest aegis, the shared
guard (PoB reads only its rate and absorb) and the allies in front of each hit pool, solves each
type a hit is taken as back from its pool (directly without armour, else the armour quadratic
within the reduction caps) and refines a split hit by up to `maxHitSmoothingPasses` overkill steps.

## 5. Reported, not modelled

- **`defence.recoup`**: recoup and pseudo-recoup (`calcs.defence:1819-1870`, the recoup block at
  `:3414-3501`). Hits to die treats any recoup mod as `anyRecoup > 0`, which only limits the
  speed-up, so the hits stay exact; the recoup outputs are not written, and the net life recovery
  under life loss prevention leaves recoup out. The stage reports it whenever a recoup mod is
  present. The M1 slices fail on the diagnostics of the stages before `AfterDefence` only.
- **`defence.ally_order`**: PoB applies the allies taken before you in `pairs` order; with two or
  more allies holding life the order changes the result.
- **`perform.charges_misc_buffs`**: the enemy's action speed from curses and slows (M5-03); the
  enemy's skill time reads its `Speed` and action speed mods as they are.
- PvP scaling, degens and net regeneration (`:3560-3606`, `:3847-4360`, the regeneration of
  `calcs.defence`): configuration and recovery, later tasks.

## 6. Pin bump to 60e8e7c4b

The release rewrites the stun threshold base (`output.ChaosInoculation` with
`LifeBeforeChaosInoculation`, and `StunThresholdFromEnergyShield` from energy shield or, under
`IndomitableWill`, mana, floored, in place of `AddESToStunThreshold`) and stuns from
`MinStunChanceNeeded` inclusive (`>=`). `stun::threshold_base`, `stun::added_from_pools` and
`stun::stuns` hold those three spots. The maximum hit block changes only a breakdown graph.

## 7. Tests

`crates/engine/tests/stun.rs`, `hits_to_die.rs` and `maximum_hit.rs` run each stage after the
stages it reads, with values derived from PoB's formulas for the branches no fixture reaches
(energy shield or mana thresholds, chaos inoculation, stun immunity, the energy shield halving,
gains on block, Vaal Arctic Armour, guard and allies in the maximum hit). `tc_core::calc::hit_pools`
has unit tests per pool. `m1_slices.rs` runs slice `M5-08` with the real stages against the golden
and the `buildDefenceEstimations.exit` capture on every key.
