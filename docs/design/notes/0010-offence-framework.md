# 0010 · Offence family framework (M3-08)

- Status: proposed; implemented by M3-08 (`m3-08b` onwards).
- Task: PLAN M3-08; consumed by M3-09 to M3-16 and M3-24
- Requires: M1-14 (schedule, design note 0002), M1-09; gated by M3-01 (line capture points) and
  M3-17 (offence and pass-validation fixtures)
- Binding: ADR-0001 §4 and §5, `docs/standards/{architecture,rust}.md`, design notes 0001 and
  0002, `docs/design/crosscheck.md` §7.1 and §7.5

## 1. Behaviour reference (PoB @ 868135ae, `Modules/CalcOffence.lua`)

`calcs.offence(env, actor, activeSkill)` (`:670`) runs once per `calcs.perform` for the player,
and once more for the main minion. It has a skill-level prelude, one conversion step, then three
loops over a **pass list**, each followed by a step that combines the hands:

| Lines | Section | Scope | Owner |
|---|---|---|---|
| 670–1562 | prelude: armour break, skill data, stat bonuses, Gemling efficiency, thorns, random gain-as mods, crossbow ammo, the dual-wield DPS multiplier | skill | M3-09 |
| 1563–2343 | skill type stats (area, projectiles), duration, cooldown, uptime | skill | M3-09 |
| 2344–2575 | costs, Eldritch Battery, corpse explosions, `DealNo*` flags | skill | M3-10 |
| 2583–2665 | the conversion table | skill | M3-11 |
| 2666–2843 | the pass list and `combineStat` (below) | skill | this note |
| 2845–3312 | **loop A** per pass: hit chance, accuracy, speed | pass | M3-14 |
| 3313–3580 | combine A (`:3328–3335`), DPS multipliers, quantity, Ancestral Boost | skill | M3-14, M3-15 |
| 3581–4962 | **loop B** per pass: warcry and exert defaults, crit (3962), double and triple damage (4199), culling, base damage and conversion (4297), hit damage with its crit and non-crit inner passes (4362), damage shares, leech, on-hit gains, average damage and DPS (4800) | pass | M3-12, M3-13, M3-15 |
| 4963–5310 | combine B, combined leech | skill | M3-15 |
| 5323–… | **loop C** per pass: ailments, then DoT and combined DPS | pass | M4/M5 |

**Pass list** (`:2666–2750`). A spell has one pass, labelled `Skill`, whose output is the actor's
output itself. An attack creates `output.MainHand = {}` and `output.OffHand = {}` **both**, then
adds a pass per hand it uses: main hand if `skillFlags.weapon1Attack`, off hand if
`weapon2Attack`. A hand's entry state is a fresh empty table, its weapon config
(`activeSkill.weapon1Cfg` / `weapon2Cfg`, whose `skillStats` is pointed at the table) and its
source, a copy of `actor.weaponData1` / `weaponData2` with the overrides at `:2680–2747`. So a
one-hand attack writes an empty `/OffHand` (every bow and staff port of M3-17), and a spell writes
no hand table.

**Conversion** (`:2583–2665`, `processDamageConversion` `:74–107`). For each source type in
`dmgTypeList` order (Physical, Lightning, Cold, Fire, Chaos): skill conversions
(`SkillDamageConvertTo*`), each clamped at 0 and scaled down to 100% in total, leave
`mult = 1 - min(total/100, 1)`. Then global conversions (`DamageConvertTo*`, `<Type>…`,
`ElementalDamageConvertTo*`, `NonChaosDamageConvertTo*`) apply to the unconverted part and, one
level deep, to each skill-converted destination. Each destination is then stored as a **whole
percent**, `round(amount * 100) / 100`, and `mult` is recomputed from the rounded integer total.
`calcConvertedDamage` (`:145`) sums `base * table[other][type]` over sources in list order;
`summed = base * mult + converted + gained` (`:4336–4340`). `calcDamage` (`:182`) rounds once, at
the end: `round(summed * inc * more * moreMin + added)`.

## 2. What the framework adds (`crates/engine/src/stages/offence/`)

- **`DamageType`** (`Physical, Lightning, Cold, Fire, Chaos`, in `dmgTypeList` order, with
  `is_elemental`) and **`DamageTypeMap<T>`**, a `[T; 5]` indexed by it whose iteration order is
  PoB's list order. Every per-type loop in offence iterates this map; nothing iterates a hash map,
  so no result depends on `pairs` order.
- **`ConversionMatrix`**, built from ordered inputs: the skill and global conversion sums per
  `(from, to)` (each the ModDb sum PoB takes, so the queries stay in the stage). Building it is a
  pure function with PoB's steps in order: clamp, scale to 100%, skill `mult`, global on the
  unconverted part, global on skill-converted destinations, simultaneous application, whole-percent
  rounding, final `mult`. It answers `mult(from)`, `share(from, to)`, `converted(bases, to)` and
  `summed(bases, to)`. M3-11 fills its inputs; M3-12 applies it.
- **Pass list.** `OffencePass` is `Skill` or `Hand(Hand)`. `OffencePasses::new(kind)` returns the
  list from the skill's attack and per-hand flags in PoB's order, plus the hand tables to create.
- **Combining hands.** `combine(mode, main, off, both)` implements `combineStat` (`:2752–2839`)
  for the modes M3 uses: `Or`, `Add`, `Average`, `Crit` (with `combinesHitsWhenDualWielding`),
  `HarmonicMean` and `Dps`. `Chance` and `ChanceAilment` arrive with ailments.
- **Schedule entries.** `OffenceStages` holds the stage slots in the order of §3 and pushes them
  into an open pass, as `PerformStages` does for M1 (note 0002 §9). Loop stages are pushed once
  per pass with `Scope::with_hand`; the `Skill` pass has no hand.

The framework writes no output family of its own; each owner stage declares its families.

## 3. Schedule position, ids and pass rules

Offence runs after `triggers` in each perform, inside the current pass (`main`, `fulldps` or
`skill`), for the player and then the minion (`CalcPerform.lua:3743–3752`). Stage ids, in order:

| # | Stage | Runs | Owner |
|---|---|---|---|
| 1 | `offence.skill_data` | once | M3-09 |
| 2 | `offence.costs` | once | M3-10 |
| 3 | `offence.conversion` | once | M3-11 |
| 4 | `offence.hit_chance_speed` | per pass (loop A) | M3-14 |
| 5 | `offence.combine_speed` | once | M3-14 |
| 6 | `offence.crit` | per pass (loop B) | M3-13 |
| 7 | `offence.hit_damage` | per pass (loop B) | M3-12 |
| 8 | `offence.average_dps` | per pass (loop B) | M3-15 |
| 9 | `offence.combine_dps` | once | M3-15 |

Loop B's stages run hand by hand: crit, hit damage and average DPS for the main hand, then the
same three for the off hand. A loop never interleaves with the next.

**Hand-pass rules**, from the code and the pass-validation trace of
`pass-dual-wield-maces-warrior-l50`:

1. **Entry.** Each hand starts with an empty table, its weapon config and its weapon source; at
   `offence.entry` neither table exists (the dual-wield trace's entry capture has no
   `/MainHand`).
2. **No reset between hands.** PoB mutates shared skill state inside the loops and never restores
   it: `skillModList:NewMod` adds mods during a hand (`:2929`, `:3899–3939`, `:4082`, `:4168`,
   `:4607`, `:4617`), `skillData` fields change (`:3023`, `:3289`), and the enemy ModDb gains an
   armour override (`:4457`). The off hand sees everything the main hand added. So the stages run
   on one skill state, in order, and a hand pass never gets a copy.
3. **Last hand wins.** Actor-level keys written inside a loop (`globalOutput.*`, for example the
   warcry effects reset at `:3594–3600`) hold the value of the last hand to write them.
4. **Crit toggle.** Hit damage flips `cfg.skillCond.CriticalStrike` per inner pass and leaves it
   `false` (`:4368`, `:4629`); later sections read the config in that state.
5. **Repeated passes.** Each `calcs.perform` builds a fresh output, so a `fulldps` or `skill` pass
   starts offence from the state its own `initEnv` and `perform` built. No hand state crosses a
   perform.

## 4. Coupled blocks

| Block | Stays together | Why |
|---|---|---|
| Conversion table | all of §1's conversion steps | the simultaneous application and the whole-percent rounding only give PoB's table as one computation |
| Base and hit damage | base damage, `summed`, both inner crit passes per damage type, `allMult` | `summed` feeds `calcDamage`'s single rounding; splitting would move it |
| Combine | combine A with the DPS multipliers; combine B with average DPS of the last hand | both read every hand's finished table |

Conversion has **no reliable trace v1 boundary**: it writes `activeSkill.conversionTable`, not
output. M3-11 therefore delivers the matrix's unit tests, and M3-12 owns the coupled slice
(conversion plus hit damage), unless M3-23 captures `conversionTable` as skill state.

## 5. Order-sensitive arithmetic

- **`pairs` order in the conversion.** PoB applies the temporary conversions with `pairs` over
  string keys (`:2640–2652`), whose order changes between processes (crosscheck.md §15). When a
  global conversion applies both to the unconverted part and to a skill-converted destination,
  the result depends on that order: the destination's `base` overwrites what the source's global
  conversion added, or the addition lands after it. The matrix applies the sources in list order
  and reports `offence.conversion_order` (an `Unsupported` diagnostic) for that shape, so no
  result relies on an order PoB does not fix. In every other shape the order changes nothing.
- **Gain-as.** `calcGainedDamage` (`:162`) reads `activeSkill.gainTable`, which PoB wipes and never
  fills (`:2585–2594`). At the pin, "gain as extra" mods do not change hit damage, so the matrix
  has no gain input and `summed` omits a term that is always `+ 0`.
- **Rounding points.** Whole percent per destination (`round`, `Common.lua`); `mult` from the
  integer total over 100; one `round` per damage type per inner pass in `calcDamage`. The matrix
  uses `pob_math::round`, never `f64::round`.

## 6. Test plan

- **Unit, `ConversionMatrix`:** no conversion (`mult` 1); scaling over 100% (TestOffence: three
  40% conversions give 0.33 each, `mult` = `1 - 0.99`, bit for bit); fractional `summed`
  (`port-offence-conversion-fractional`: Physical 2 → `PhysicalSummed` 1.5, `ColdSummed` 0.5);
  skill then global conversion; negative sums clamped; the order-dependent shape diagnosed.
- **Unit, combine:** each mode on both hands and on one hand, against the hand and combined values
  of `proj-dual-wield-warrior-l50`'s golden (`Speed` by harmonic mean, `AverageDamage` and
  `TotalDPS` by `Dps`).
- **Unit, pass list:** spell, one-hand attack, dual wield: passes, hands, tables created.
- **Schedule:** the pushed invocations on the dual-wield and spell cases equal §3's order and keys.
- **Hand-pass entry state:** on the dual-wield fixture, the offence entry capture holds no hand
  table and each hand starts empty. Comparing the weapon source and config at each hand's entry
  needs the per-pass line point of M3-01 (`:2846`, locals `source` and `cfg`); the test is
  extended when that point lands, and M3-24 lists it as the entry point of the loop slices.
- **Crosscheck:** no slice here (M3-24 builds them from §3 and §4).
