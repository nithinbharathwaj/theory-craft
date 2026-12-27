# 0024 · Ailments: the shared framework and ignite (M5-10)

- Status: proposed; implemented by M5-10 (`m5-10a` onwards).
- Task: PLAN M5-10; consumed by M5-11 (bleed), M5-12 (poison), M5-13 (non-damaging ailments and
  thresholds) and M5-14 (skill DoT and the combined DPS)
- Requires: M3-16 (offence in production, design note 0015), the offence stages of note 0010
- Binding: ADR-0001 §4 and §5, `docs/standards/{architecture,rust}.md`, design notes 0002 and 0010
  (§3 rules 2 to 4, §7), `docs/design/crosscheck.md` §6

## 1. Behaviour reference (PoB @ 868135ae, `Modules/CalcOffence.lua`)

| What | Where |
|---|---|
| Ailment skill flags reset, the enemy's ailment threshold | `:5311-5319` |
| Loop C per pass: legacy chances, knockback, the flat chances of bleed and poison, chill, poise, the threshold chances of ignite and shock, exposure, `ailmentMode` | `:5322-6017` |
| Shared helpers: `canDoAilment`, the unmitigated source damage, `calcAilmentDamage` | `:5348-5544` |
| A damaging ailment, in the order bleed, poison, ignite: entry, its dot cfg, stacks, duration, stack potential and average roll, base damage, effective multiplier, DPS, burning and caustic ground | `:5546-5873`, called at `:6019-6031` |
| Non-damaging effects, knockback, stun, impale | `:6033-6303` |
| Combine C: an attack's two hands | `:6305-6327` (`combineStat` modes `CHANCE`, `CHANCE_AILMENT`, `:2773-2830`) |
| Constants: `IgnitePercentBase`, `IgniteDurationBase`, `DotDpsCap`; `IgniteChanceMultiplier`, `BaseFlammabilityDuration`; `monsterAilmentThresholdTable`; `defaultAilmentDamageTypes` | `Modules/Data.lua:278-286`, `:456-488`; `Data/Misc.lua` |

Done means: every ignite key PoB writes (`IgniteChanceOnHit`, `IgniteChanceOnCrit`, `IgniteChance`,
`IgniteChancePerHit`, `IgniteDPS`, `IgniteDamage`, `IgniteDuration`, `IgniteStacksMax`,
`IgniteStackPotential`, `IgniteStackPotentialPercent`, `IgniteRollAverage`,
`IgniteMagnitudeEffect`, `IgniteEffMult`, `IgniteUnmitigatedDamage`, `Ignite<Type>Min` and `Max`)
and `EnemyAilmentThreshold` match, bit for bit, on the L4 fixtures whose hit damage already
matches (slice `M5-10`, §7).

## 2. Stages and families

Four stages join offence between `offence.combine_dps` and `offence.per_second_costs`, which is
PoB's order (`:6569` follows loop C):

| # | Stage | Runs | Writes | State it mutates |
|---|---|---|---|---|
| 1 | `offence.ailment_threshold` | once | `OffenceAilments` | skill flags `bleed`, `poison`, `ignite`, `chill`, `freeze`, `shock`, `impale` set false |
| 2 | `offence.ailment_chances` | per pass (loop C) | `HandOffence`, `Offence` | the pass cfg's `CriticalStrike` (below); skill flags `inflictBleed`, `inflictPoison`, `inflictIgnite` |
| 3 | `offence.damaging_ailments` | per pass (loop C) | `HandOffence`, `Offence`, `OffenceAilments` | the `Condition:Single<Ailment>` skill mod; skill flags `<ailment>`, `<ailment>CanStack` |
| 4 | `offence.combine_ailments` | once, attacks only | `Offence` | none |

`OffenceAilments` is a new actor family: `EnemyAilmentThreshold`, `BurningGroundDPS` and the flag
`BurningGroundFromIgnite` (with M5-12, `CausticGroundDPS` and `CausticGroundFromPoison`), and per damaging ailment `ChancePerHit`, `Duration`, `StackPotential`,
`StackPotentialPercent`, `RollAverage`, `MagnitudeEffect`, `EffMult` and `UnmitigatedDamage`.
`HandOffence` and its twin `Offence` gain per damaging ailment `ChanceOnHit`, `ChanceOnCrit`,
`Chance`, `DPS`, `Damage`, `Total…DPS` and `StacksMax`, and `Ignite<Type>Min`/`Max`. A loop C
stage writes a pass stat to the pass (`set_pass_stat`) and a `globalOutput` stat to the actor, so
for a spell both land on the actor, as in PoB.

**The pass cfg's crit condition.** The flat chances copy the pass cfg with `copyTable(cfg, true)`,
a shallow copy, so setting the copy's `skillCond.CriticalStrike` sets the pass cfg's: after the
bleed and poison chances a hit skill's pass cfg holds `CriticalStrike = true` (its own entry on a
hand cfg) for the rest of the call. `offence.ailment_chances` sets it with `set_cfg_condition`
before each query, so every later query sees PoB's state.

## 3. The framework (`tc_core::calc::ailment`, pure)

- `DamagingAilment` (`Bleed`, `Poison`, `Ignite`, in PoB's order). Its damage type and the
  types it scales from are PoB's `data.defaultAilmentDamageTypes`, which the data dump carries
  in `constants.json` and the engine reads through `Tables::damage_types`.
- `InflictChance { on_hit, on_crit }`: `per_hit(crit)` (`ChancePerHit`), `application(crit)`
  (the fraction stacks use; PoB divides in another order, so it is its own function),
  `inflict(crit, SourceDamage)`, which is `calcAilmentDamage`'s weighting of non-crit and crit
  sources and gives `Inflicted { chance, base }`, `with_flammability(crit, hits_per_second,
  duration)` (the ignite chance from other hits within `BaseFlammabilityDuration`) and `capped()`.
- `SourceRange` (non-crit and crit min and max): `rolled(roll)`, `midpoint()` (one application)
  and `halfway()` (the threshold chance; `min + (max − min) / 2` is not `(min + max) / 2` in
  floats).
- `ChanceMods { base, increased, more }::threshold_chance(damage, threshold, multiplier)`.
- `StackInputs::stacking` gives `Stacking { stacks, max, single }`: the `HitRate` by cooldown or
  speed, totems and the configured stacks, skipped for `triggeredOnDeath`. `Stacking` answers
  `potential`, `roll_average`, `crit_chance` (PoB's `m_pow`, through `pob_math::lua::pow`) and
  `active`.
- `duration(base, modifier, rate, debuff)`; `AilmentDps { base, effect, rate, effective }` gives
  the capped DPS of the active stacks and the ground DPS.
- `hands::chance_weighted` and `hands::ailment_weighted`: the two-hand forms of `CHANCE` and
  `CHANCE_AILMENT`. `CHANCE_AILMENT` reads `globalOutput[<ailment>Stacks]`, which PoB never
  writes, so the larger hand's share is `min(1, 1 / StacksMax)`.

The engine (`stages/offence/ailments.rs` and its children) queries in PoB's order and hands the
sums to these blocks. `DamagingAilments` runs one routine for each `DamagingAilment`; the dot cfg
is built once per ailment and pass as PoB builds `activeSkill.<ailment>Cfg`: the skill cfg's name,
part, types, summon name, slot and distance; `Dot | Ailment`, the pass cfg's weapon flags
(`WeaponMask` holds `Weapon1H`, so PoB's `checkWeapon1HFlags` adds nothing more) and `MeleeHit`
for a melee pass; the pass keyword flags without `Hit`, with the
ailment's, `Ailment` and the damage type's DoT keyword; and `CriticalStrike = true` over the skill
cfg's true conditions over the pass cfg's (PoB's `critMetatable`). Enemy resistance is PoB's
`calcResistForType`, now shared by hit damage and ailments (`stages/offence/resist.rs`).

## 4. Order-sensitive arithmetic and coupling

`Condition:Single<Ailment>` is added between the stack count and the rest of the ailment, so the
magnitude, the source damage, the effect and the ground queries see it and the duration does not;
the stage queries in that order. Bleed's and poison's conditions precede ignite. Each damaging
ailment is one coupled block: its globals, then its pass stats, in PoB's write order.

## 5. Unsupported until their task

M5-10 reported `offence.bleed` and `offence.poison` whenever bleed or poison would be
calculated (the skill can deal the ailment's type and its chance is above 0); M5-11 and M5-12
lifted them (§8, §9), so the damaging ailments report nothing of their own.

Non-damaging ailments, knockback, stun and impale write only their own keys (M5-13); skipping
them changes no key M5-10 writes, so they report nothing. `WithIgniteDPS`, `TotalDotDPS` and
`CombinedDPS` are written by M5-14. `ailmentMode` joins `OFFENCE_INPUTS` as a read input.

## 6. Tests

- Unit (`tc_core::calc::ailment`, `hands`): each block on hand-checked values, the float orders
  above, the `CHANCE_AILMENT` share, NaN where PoB divides 0 by 0.
- Stage: the dot cfg's flags and conditions; `CriticalStrike` left on the pass cfg; the
  `Condition:SingleIgnite` mod seen by the magnitude query; bleed's and poison's sources,
  stacking, resistances and caustic ground; `ailmentMode = CRIT`; combine C on two hands.
- Production (`crates/engine/tests/offence_ailments.rs`): every damaging ailment key on the
  trace.v2 fixtures whose hit damage matches, bit for bit, over the golden's keys and ours.
  Five fixtures deal bleed or poison on Boneshatter (`offence-bleed-*`, `offence-poison-*`,
  controlled by `offence-boneshatter-club-warrior-l50`); the test pins them by name.
- Crosscheck: slice `M5-10`, the threshold and the ignite keys PoB writes on every igniting
  fixture, in parser mode like M3-16. The production test above compares the same goldens in
  oracle mode. Line points for injected slices are added with M5-27.

## 7. Rejected

- One stage for all of loop C: hides the order of chances, damaging and non-damaging sections and
  leaves M5-11 to M5-13 editing one function.
- A stage per damaging ailment: the three share every query and differ only in data; a routine
  over `DamagingAilment` keeps one implementation, and M5-11 and M5-12 only lift a diagnostic.
- Copying the pass cfg for the flat chances: PoB's copy shares its conditions, and a deep copy
  would drop the `CriticalStrike` that later ignite queries read.

## 8. Bleed (M5-11)

Bleed runs the routine of §3 unchanged: PoB's `calcDamagingAilmentOutputs` has no bleed-only
branch at the pin, so M5-11 lifts the `offence.bleed` diagnostic and adds the outputs the
routine already computes but had nowhere to write, `Bleed<Type>Min` and `Max` on the pass and
the actor (every type that can inflict bleed, by default physical, or another type a
`<Type>CanBleed` mod lets when the skill deals no physical damage).

- Stacking needs nothing new: `BleedCanStack`, `BleedStacks` (`BASE`, `MORE`, `OVERRIDE`) and
  `Multiplier:BleedStacks` go through the shared stack count; with one active bleed the
  over-applied stacks shift the average roll and the crit chance of the strongest, as for ignite.
- Aggravation and a moving enemy are not offence code at the pin: setup's base mod (`100%` more
  `AilmentMagnitude` for bleed while the enemy is `Moving` or `BleedAggravated`, unless
  `NoExtraBleedDamageToMovingEnemy`) reaches the routine through `BleedMagnitudeEffect`. The
  config conditions that set them arrive with M5-23; until then `config.options` is reported.
- Effective mode meets the enemy's physical resistance and `PhysicalDamageTaken…` without
  `ElementalDamageTaken`; `BleedToChaos` and `BleedToFire` take the shared branches.

## 9. Poison (M5-12)

Poison also runs the routine of §3; M5-12 lifts `offence.poison` and adds `Poison<Type>Min` and
`Max` (physical and chaos by default). Two reshapes of the framework, both small:

- **The ground an ailment leaves is data.** PoB's routine has one branch for ignite's burning
  ground and one for poison's caustic ground, identical but for their names. Each ailment's
  names now carry an optional `Ground` (the percent mod, the DPS stat and the flag), and one
  `ground` step writes either; bleed has none. `PoisonDpsAsCausticGround` has no producer at the
  pin (no mod line or skill stat gives it), so `CausticGroundDPS` is reachable only through a
  mod a later pin adds; it is written as PoB would.
- **An ailment's source ranges come from the outputs.** The source writes `<Ailment><Type>Min`
  and `Max` for every stat `outputs.toml` declares, looked up once by name when the stage is
  built, instead of a hand-kept table per ailment.

`ChaosPoisonChance`, which loop C sets to 0 on every pass and the damaging routine adds to the
chances it gates on, is written once, by `offence.secondary_chances` (§10). Poison stacking needs a
`PoisonCanStack` mod at the pin (none is a base mod); `PoisonStacks` and `Multiplier:PoisonStacks`
take the shared stack count. The poison keys of the combined DPS (`WithPoisonDPS`) are M5-14's.

## 10. Non-damaging ailments, poise and stun (M5-13)

Behaviour reference: `:5332-5338` (legacy chances), `:5875-5881` (knockback chance), `:5903-5963`
(chill and freeze chances, poise buildup), `:5966-6009` (shock chance, exposure), `:6012-6017`
(`ailmentMode`), `:6033-6303` (effects, knockback, stun, impale) and combine C `:6305-6327`.

Four stages join offence; loop C now runs five per pass:

| # | Stage | Runs | Writes |
|---|---|---|---|
| 1 | `offence.secondary_chances` | per pass, before `offence.ailment_chances` | the legacy chances at 0 and the knockback chances |
| 2 | `offence.nondamaging_chances` | per pass, after `offence.ailment_chances` | chill and freeze chances, `chillMinimumThreshold`, `<Buildup><Type>Min`/`Max` and `<Buildup>BuildupAvg` for freeze, electrocute, heavy stun and pin, shock chances, exposure flags, `ailmentMode = CRIT` |
| 3 | `offence.nondamaging_ailments` | per pass, after `offence.damaging_ailments` | chilling area, `FreezeDurationMod`, chill and shock chance, duration and effect, knockback chance and distance, stun threshold and duration |
| 4 | `offence.combine_nondamaging` | once, attacks only, after `offence.combine_ailments` | the averaged hand stats |

The knockback chance is read in stage 1 because PoB reads it before the flat chances set the pass
cfg's `CriticalStrike` (§2); reading it later would count crit-only knockback mods on every hit.
The shock and `ailmentMode` writes follow ignite's in PoB, but no key reads another between them,
so stage 2 after `offence.ailment_chances` keeps every value.

Data: `nonDamagingAilment` (associated type, default, duration, min and max per ailment) joins
the dump's `constants.json`; the engine reads it with `Tables::member` and `member_type`, the
`gameConstants` (`ChillEffectMultiplier`, `ShockChanceMultiplier`, `<Buildup>DamageScale`) with
`Tables::constant` and the poise threshold from `monsterPoiseThresholdTable` by enemy level.

Pure blocks in `tc_core::calc::ailment::non_damaging`: `NonDamagingAilment`, `Buildup`,
`BuildupRate::per_damage`, `ailment_duration`, `chill_source_effect`, `stun_threshold_mod`,
`StunDuration::average` and `SourceDamage::crit_weighted`. `AilmentSource` gains the
after-mitigation range shock uses (`EffMult` times the stored range), the average source damage
and the poise source.

Unreachable at the pin, so not modelled and not reported: the freeze effect (`FreezeChanceOnHit`
and `OnCrit` are always 0, so its body never runs) and impale (`ImpaleChance` is forced to 0).
Combine C's `ImpaleModifier` uses `CHANCE`, which no hand writes, so it writes nothing.

Tests: unit tests of each block and stage (`non_damaging/tests.rs`); the production comparison
`crates/engine/tests/offence_nondamaging.rs` compares every key the four stages write, omission
sensitive, on the trace.v2 fixtures whose inputs match. Two L4 fixtures give the keys no port
reaches a value other than 0 or 1: `offence-chill-warrior-l50` (a certain chill, its duration and
effect, the freeze duration modifier) and `offence-knockback-pin-warrior-l50` (knockback, the stun
threshold modifier, the pin and electrocute buildups).
