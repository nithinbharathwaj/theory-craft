# 0032 · Defence estimations A: enemy damage, damage taken and the EHP pools (M5-07)

- Status: proposed; implemented by M5-07 (`m5-07a` to `m5-07f`).
- Task: PLAN M5-07; takes over the damage taken as another type and the damage taken
  multipliers that note 0031 §3 deferred
- Requires: M5-06 (block, hit avoidance, mitigation)
- Binding: ADR-0001 §4 and §5, design notes 0002 §9 and 0031, `docs/standards/{architecture,rust}.md`

## 1. Behaviour reference (PoB @ 868135ae)

All in `Modules/CalcDefence.lua` `calcs.buildDefenceEstimations`, called from
`CalcPerform.lua:3740` after `calcs.defence` and the exposure step (`:3705-3738`).

| What | Lines | Branch |
|---|---|---|
| Chances not to be hit, the configured chances | `:2201-2228` | a |
| Enemy damage: crit chance and effect, damage, penetration, overwhelm, enemy conversion | `:2230-2357` | b |
| Damage taken as another type (the shift tables) | `:2359-2431` | c |
| Damage taken multipliers: hits, attacks and spells, reflected, over time | `:2433-2493` | c |
| Damage taken from hits per type: armour, flat taken, penetration, overwhelm, impale | `:2495-2709` | d |
| Recoverable life, prevented life loss, ES bypass, mind over matter, the total pools | `:2829-3006`, `:3172-3213` | e |
| Guard, aegis, allies, Vaal Arctic Armour | `:3007-3171` | f |

Done is slice `M5-07`, which each branch extends: every key exact against the golden and against
the trace's `buildDefenceEstimations.exit` capture, on the damage taken fixture, its control and
the M5-06 fixtures.

## 2. Schedule

PoB's `buildDefenceEstimations` is its own call, so it gets its own step: after `AfterDefence`,
the player runs `PerformStages::estimations` (an `EstimationStages`, one slot per stage) in the
same perform scope, then the checkpoint `AfterDefenceEstimations`. A new row maps
`buildDefenceEstimations.exit|player|main` to it, `coupled`: PoB keeps writing after our last
stage (stun, hits to die, maximum hit, which M5-08 adds), so the step is compared on its slice
keys only. Only the main pass runs it; PoB skips it only on `skipEHP` calls, none of which the
engine makes. The minion's estimations come with the minion passes (M5-16).

| Stage | Writes | Mutates |
|---|---|---|
| `defence.damage_taken` (a to c) | `DamageTaken` | nothing |
| `defence.taken_from_hit` (d) | `TakenFromHit` | nothing |
| `defence.ehp_pools` (e, f) | `EhpPools` | nothing |

`defence.mitigation` also writes `CritExtraDamageReduction` (b) and `ImpaleAvoidChance` (d),
which PoB writes in `calcs.defence` (`:1977`, `:1944`) and the estimations read.

## 3. Damage taken (`defence.damage_taken`)

- **Not-hit chances.** Each is `100 − Π(1 − chance/100) · 100` over its evade chance, the
  effective dodge chance, the avoid-all chance and, for projectiles, the projectile avoidance
  unless `specificTypeAvoidance`. PoB's `AverageEvadeChance` averages the melee and projectile
  evade chances with the spell and spell projectile **not-hit** chances; kept as PoB has it.
- **Enemy damage.** Crit chance from the `enemyCritChance` override or placeholder, scaled by the
  player's `EnemyCritChance` and the enemy's `CritChance` increases and the configured evade
  chance, between 0 and 100 (0 or 100 under the enemy's `NeverCrit` / `AlwaysCrit`), then
  squared under `EnemyUnluckyCrit`. Crit effect `1 + chance · bonus · (1 − CritExtraDamageReduction)`.
  Per type in `dmgTypeList` order: the placeholder damage plus the mean of the enemy's added
  `<type>Min` and `<type>Max`, its `Damage` multiplier, the placeholder penetration, and the
  overwhelm: the `enemy<type>enemyOverwhelm` placeholder (a key PoB never sets, so 0) plus the
  enemy's `PhysicalOverwhelm` and the player's `EnemyPhysicalOverwhelm`, for every type. The
  enemy's physical conversion (skill conversion first, each capped to 100 in PoB's two steps) and
  gains move physical damage to the other types, each scaled by the multiplier of both types.
  The enemy queries with PoB's `NOT64(MatchAll)` keyword flags match every keyword.
- **Shift tables.** Per source type, each other type's share is the source's (and for an element
  the elemental) `DamageTakenAs<dest>` sum, plus for hits the `DamageFromHitsTakenAs<dest>` sum;
  the source keeps `max(100 − shares, 0)`. Shares above 100 are not scaled. `<type>TakenDamage`
  adds each type's own share first, then the shares moved into it, sources in `dmgTypeList` order
  (`tc_core::calc::damage_shift`). The over-time table is not an output; M5-08 rebuilds it with
  the same block for the damage over time EHP.
- **Multipliers.** The increases sum and the more multipliers multiply in PoB's grouping: the
  type's names, then the elemental names, then the hit, attack or spell, and reflected names on
  top. Hit, attack, spell and reflected multipliers are `max((1 + inc/100) · more, 0)`; the over
  time one is `(1 − resist/100) · (1 − reduction/100) · (1 + inc/100) · more`, left to right,
  floored at 0. `AttackTakenHitMult` and `SpellTakenHitMult` keep the last type's, chaos.
  `AnyTakenReflect` is always false, as PoB has it.

### Damage taken from hits (`defence.taken_from_hit`)

- Per type, with the `Average` category: the resistance (PoB's `<type>ResistWhenHit` is never
  written, so the resistance) less the configured penetration when positive, the base damage
  reduction from hits, the armour that applies (armour by its `ArmourAppliesTo…` share times
  `1 + ArmourDefense`, plus the evasion and energy shield shares, in that order; PoB adds them in
  `pairs` order), `calcs.armourReduction` against the damage taken (`tc_core::calc::armour`),
  the overwhelm, the flat damage taken (hits, attacks halved, projectile attacks quartered, spells
  halved, spell projectiles quartered) and the mean of the attack and spell multipliers, times
  the suppression and deflection multipliers when their chance is 100.
- Impale adds the stored physical damage by the enemy's attack `ImpaleChance`, halved for the
  `Average` category, times `1 − ImpaleAvoidChance`: PoB does not divide the avoid chance by 100,
  kept as PoB has it.
- `<type>TakenHitMult` is the taken hit over the damage taken (0 without damage); this stage
  alone writes it. `<type>TakenReflectMult` is written only under `AnyTakenReflect`, never.

### The pools behind each type (`defence.ehp_pools`)

- **Life.** The recoverable life is the unreserved life (the cancellable share of life under
  `DamageInsteadReservesLife`), at least 1; with `conditionLowLife` unset it is not halved. The
  life loss prevented, and the share prevented below half life, give the life hit pool.
- **Energy shield bypass.** Per type the `<type>EnergyShieldBypass` override or sum (100 under
  `UnblockedDamageDoesBypassES`), between 0 and 100, and the minimum over the types.
- **Mind over matter.** The shared share and each typed share (at most what the shared leaves)
  put the mana, with the energy shield in front of it under `EnergyShieldProtectsMana` and a
  bypass below 100, in front of life. A type has its own pools when it has a typed share or a
  bypass above the minimum while the shared share is set.
- **Guard, aegis and allies.** Written as PoB writes them; the guard absorb, the allies' life and
  the allied energy shield only while their share is set (the Vaal Rejuvenation Totem's share
  starts from the totems'). The companion's share adds its deflected share by `DeflectChance`.
  The party members' energy shield (soul link) is not modelled: 0, and it reports `party`.
- **Total pools.** The energy shield (twice the chaos damage unless `ChaosNotDoubleESDamage`,
  all of it under `EternalLife`) in front of the mana pools by the bypass, plus the ward unless
  `WardBypass` for the total pool; the hit pool leaves the ward out.

## 4. Configuration

The config options are not modelled yet (M5-23), and a saved value that differs from the snapshot
already reports `config.options`. Until then the step reads the snapshot: `enemyDamageType` is
`Average` (the configured chances are the averages), `EHPUnluckyWorstOf` is 1, the enemy damage,
penetration and crit placeholders come from `ConfigDefaults::placeholders`, and
`conditionLowLife` is unset. Only the `Average` category is modelled.

## 5. Reported, not modelled

- **`perform.exposure`**: PoB's exposure step between `calcs.defence` and the estimations lowers
  the enemy's resistances and sets `AppliedExposureRecently` when the enemy has an
  `<element>Exposure` mod. The stage reports it when the enemy has one.
- **`party`**: damage taken from the party members' energy shield first, when set.
- Stun (`:2711-2827`), hits to die, survival time, the maximum hit and the EHP totals: M5-08.
- **Glorious Madness stacks.** The config's default ten stacks add `DamageTaken` mods behind
  `AffectedByGloriousMadness` to every build. PoB sets that condition only from the
  `embraceMadnessActive` config option (`ConfigOptions.lua:362-364`), so the unmodelled-read scan
  (note 0004 §6) skips it; otherwise every build would report `perform.charges_misc_buffs`. A
  build that sets the option reports `config.options`, as config options are not modelled yet.

## 6. Pin bump to 60e8e7c4b

In this area the release changes: the enemy's crit bonus scaling becomes `calcLib.mod` (more
multipliers too; `enemy_crit_bonus` in `defence.damage_taken`), the companion life weighting by
`loyaltyRedirect` (f; `TotalCompanionLife` in `allies`, where the life sum becomes the weighted
sum), the stun threshold from energy shield or mana and the stun chance's `>=`
(M5-08), and only a breakdown graph in the taken-from-hit block. The placeholders come from the
snapshot, so new defaults arrive with the data.

## 7. Tests

`crates/core` unit tests for `damage_shift`. `crates/engine/tests/damage_taken.rs` runs the
defence stages and the new stage on hand-built ModDbs, each branch of §3 with a value that tells
it apart (shares above 100, an elemental share, a reflected and an over-time multiplier, enemy
crit flags and conversion); `taken_from_hit.rs` and `ehp_pools.rs` do the same for their stages
(eternal life, the ward, the mana pools behind a bypass, guard, aegis and allies, which no
fixture sets).
`m1_slices.rs` runs slice `M5-07` with the real stages and compares
the `AfterDefenceEstimations` capture with the golden and the trace's
`buildDefenceEstimations.exit` capture on every key. The fixture `custom-damage-taken-ranger-l50`
(evasion, shares, multipliers, enemy crit and overwhelm, armour applying to other types, life loss
prevention, energy shield bypass and mana before life) serves every branch, with control
`empty-ranger-l50`; the M5-06 fixtures cover the defaults.
