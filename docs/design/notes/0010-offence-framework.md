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

Every line belongs to one stage of §3, or to a later task that inserts its stage (§3):

| Lines | Section | Scope | Stage | Owner |
|---|---|---|---|---|
| 670–1562 | prelude: armour break, skill data, stat bonuses, Gemling efficiency, thorns, random gain-as mods, crossbow ammo, the dual-wield DPS multiplier | skill | `offence.skill_data` | M3-09 |
| 1563–2343 | skill type stats (area, projectiles), duration, cooldown, uptime | skill | `offence.skill_data` | M3-09 |
| 2344–2582 | costs, Eldritch Battery, corpse explosions, the `DealNo*` flags (`canDeal`, `:2576–2582`) | skill | `offence.costs` | M3-10 |
| 2583–2665 | the conversion table; the gain table is only wiped (`:2585`) | skill | `offence.conversion` | M3-11 |
| 2666–2750 | the pass list and each hand's source (below): `PreciseTechnique`, the `WeaponBaseCritChance` override, the unarmed and Facebreaker sources, `skillData.CritChance`, `setOffHand*`, `AttackRate` | skill | `offence.pass_list` | M3-14 |
| 2752–2839 | `combineStat`, a function the combining stages call | — | `calc::hands` | M3-08 |
| 2840–3312 | loop A's cross-hand state (`storedMainHandAccuracy`, `storedMainHandAccuracyVsEnemy`, `storedSustainedTraumaBreakdown`, `:2841–2843`), then **loop A** per pass: hit chance, accuracy, speed | pass | `offence.hit_chance_speed` | M3-14 |
| 3313–3492 | other DPS multipliers (repeat mode, Snipe), Trauma and `BuffOnSelf` multipliers, combine A (`:3327–3462`), quantity, movement while using | skill | `offence.combine_speed` | M3-14 |
| 3494–3579 | local functions only (`calcAncestralBoost`, `calcCombinedAncestralBoost`, `useThisResist`), run by loop B's stages | — | their callers | — |
| 3581–3961 | **loop B** per pass, first: the exert and warcry members and their defaults (`:3590–3600`), warcry and exert uptimes and Infernal Cry (`env.mode_buffs`), Ruthless and the Ancestral Boost effects (`env.mode_combat`, `:3815–3868`), Empowered and Boosted uptime (`:3869–3955`), Explosive Arrow fuses | pass | `offence.hand_buffs` | M3-15; M5-19 the warcry, exert, Ruthless and Ancestral Boost branches |
| 3962–4198 | crit chance, multiplier and effect | pass | `offence.crit` | M3-13 |
| 4199–4269 | double and triple damage, `DpsMultiplier` and trigger overlaps, culling | pass | `offence.damage_effects` | M3-15 |
| 4270–4295 | `ReservationDpsMultiplier`, the gain table (§5) | pass | `offence.hit_damage` | M3-12 |
| 4297–4619 | base damage with its converted and gained parts, hit damage with its crit and non-crit inner passes (`:4362`), damage type shares | pass | `offence.hit_damage` | M3-12 |
| 4620–4799 | per-hand leech, gain on hit and on kill, enemy regeneration | pass | `offence.leech` | M5-09 |
| 4800–4962 | average damage, DPS, PvP values | pass | `offence.average_dps` | M3-15 |
| 4963–5132 | combine B: crit, average damage, DPS, crossbow ammo | skill | `offence.combine_dps` | M3-15 |
| 5133–5316 | combined leech | skill | `offence.combine_leech` | M5-09 |
| 5317–… | ailment thresholds; **loop C** per pass: ailments, then DoT and combined DPS | pass | their M5 stages | M5-13, M5-14 |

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
`summed = base * mult + converted + gained` (`:4336–4340`).

**Gain table** (`:4272–4295`, `calcGainedDamage` `:162–180`). Each loop B pass rebuilds
`activeSkill.gainTable` after culling, so a mod added earlier in the pass counts (Infernal Cry's
`DamageGainAsFire`, `:3653`). Per source, then per destination in list order, it sums with the
skill cfg the global gains (`DamageAs*`, `DamageGainAs*`, `<Type>DamageAs*`,
`<Type>DamageGainAs*`, the `Elemental…` forms for an elemental source, the `NonChaos…` forms
for a non-chaos one) and the skill gains (`SkillDamageGainAs*` and its typed, elemental and non-chaos
forms), each clamped at 0, and stores `(global + skill) / 100` with no rounding. With
`DamageGainIsOnlyCold`, every destination's gain is added into Cold, in list order. The gained
damage of a type is the sum over sources in list order of
`(base * mult + converted) * gain` for each positive gain, where `converted` is what converts
into the source. `calcDamage` (`:182`) rounds once, at
the end: `round(summed * inc * more * moreMin + added)`.

## 2. What the framework adds

Pure blocks in `tc_core::calc` (the crate table of `docs/standards/architecture.md`):

- **`DamageType`** (`Physical, Lightning, Cold, Fire, Chaos`, in `dmgTypeList` order, with
  `is_elemental`) and **`DamageTypeMap<T>`**, one `T` per type, iterated in PoB's list order.
  Every per-type loop in offence iterates this map; nothing iterates a hash map, so no result
  depends on `pairs` order.
- **`ConversionMatrix`**, built from ordered inputs: the skill and global conversion sums per
  `(from, to)` (each the ModDb sum PoB takes, so the queries stay in the stage). Building it is a
  pure function with PoB's steps in order: clamp, scale to 100%, skill `mult`, global on the
  unconverted part, global on skill-converted destinations, simultaneous application, whole-percent
  rounding, final `mult`. It answers `mult(from)`, `share(from, to)`, `converted(bases, to)` and
  `summed(bases, gains, to)`. M3-11 fills its inputs; M3-12 applies it.
- **`GainTable`**, the pass's gain table, built from the global and skill gain sums per
  `(from, to)` and whether gains go only to Cold. It is a separate input from the matrix: the
  matrix is built once per skill, the gain table once per pass, after the pass's own mods.
  `ConversionMatrix::gained(bases, gains, to)` and `summed` read it.
- **Combining hands.** `combine(mode, main, off, wielding)` implements `combineStat`
  (`:2752–2839`) for the modes M3 uses: `Or`, `Add`, `Average`, `Crit`, `HarmonicMean` and `Dps`;
  `Wielding` is one hand, both hands, or both with `combinesHitsWhenDualWielding`. `Chance` and
  `ChanceAilment` arrive with ailments.

The family in the engine, `stages/offence.rs`:

- **Pass list.** `PassList` is `NonAttack` or `Attack(AttackHands)`; it yields the passes
  (`OffencePass::Skill` or `OffencePass::Hand(hand)`) in PoB's order and the hand tables to create.
- **Schedule entries.** `OffenceStages` holds the stage slots in the order of §3 and pushes them
  into an open pass, as `PerformStages` does for M1 (note 0002 §9), then `AfterOffence`. Loop
  stages are pushed once per pass with `Scope::with_hand`; the `Skill` pass has no hand.

The framework writes no output family of its own; each owner stage declares its families.

## 3. Schedule position, ids and pass rules

Offence runs after `triggers` in each perform, inside the current pass (`main`, `fulldps` or
`skill`), for the player and then the minion (`CalcPerform.lua:3743–3752`). Stage ids, in order:

| # | Stage | Runs | Owner |
|---|---|---|---|
| 1 | `offence.skill_data` | once | M3-09 |
| 2 | `offence.costs` | once | M3-10 |
| 3 | `offence.conversion` | once | M3-11 |
| 4 | `offence.pass_list` | once | M3-14 |
| 5 | `offence.hit_chance_speed` | per pass (loop A) | M3-14 |
| 6 | `offence.combine_speed` | once | M3-14 |
| 7 | `offence.hand_buffs` | per pass (loop B) | M3-15 |
| 8 | `offence.crit` | per pass (loop B) | M3-13 |
| 9 | `offence.damage_effects` | per pass (loop B) | M3-15 |
| 10 | `offence.hit_damage` | per pass (loop B) | M3-12 |
| 11 | `offence.average_dps` | per pass (loop B) | M3-15 |
| 12 | `offence.combine_dps` | once | M3-15 |

M5-09 inserts `offence.leech` between `offence.hit_damage` and `offence.average_dps`, and
`offence.combine_leech` after `offence.combine_dps`; loop C's stages follow with M5-13 and
M5-14. Until M5-19, `offence.hand_buffs` writes the defaults and uptimes and diagnoses a warcry,
exert, Ruthless or Ancestral Boost source as `Unsupported`.

Loop B's stages run hand by hand: hand buffs, crit, damage effects, hit damage and average DPS
for the main hand, then the same five for the off hand. A loop never interleaves with the next.

**Hand-pass rules**, from the code and the pass-validation trace of
`pass-dual-wield-maces-warrior-l50`:

1. **Entry.** Each hand starts with an empty table, its weapon config and its weapon source; at
   `offence.entry` neither table exists (the dual-wield trace's entry capture has no
   `/MainHand`).
2. **No reset between hands.** PoB mutates shared skill state inside the loops and never restores
   it: `skillModList:NewMod` adds mods during a hand (`:2929`, `:3899–3939`, `:4082`, `:4168`,
   `:4607`, `:4617`), `skillData` fields change (`:3023`, `:3289`), the enemy ModDb gains an
   armour override (`:4457`), and loop-A locals carry from the main hand to the off hand
   (`OffHandAccuracyIsMainHandAccuracy` stores the main hand's accuracy and gives it to the off
   hand, `:2904–2909`). The off hand sees everything the main hand added. So the stages run
   on one skill state, in order, and a hand pass never gets a copy.
3. **Last hand wins.** Actor-level keys written inside a loop (`globalOutput.*`, for example the
   warcry effects reset at `:3594–3600`) hold the value of the last hand to write them.
4. **Crit toggle.** Hit damage flips `cfg.skillCond.CriticalStrike` per inner pass and leaves it
   `false` (`:4368`, `:4629`); later sections read the config in that state.
5. **Between passes** (note 0002 Q1), from `Modules/Calcs.lua` and the `pass-fulldps-` and
   `pass-minion-fulldps-` traces. Every `calcs.perform` starts each skill's mod list afresh
   from its base list, gives each minion a new ModDb and makes new player and enemy outputs
   (`CalcPerform.lua:1414-1425`), so nothing offence adds to a skill or an output crosses a
   perform. The `fulldps` pass's first round and each `skill` pass run on a fresh `initEnv`
   (`Calcs.lua:272`, `:482`). Later Full DPS rounds in one weapon set rebuild that env in place,
   wiping its ModDbs but keeping its skill list (`:422`, `CalcSetup.lua:470-535`), which is why
   `initEnv.exit` has instances between rounds. The main env stays live and receives
   `SkillDPS`, `FullDPS` and the cost checks after them (`:513-540`). Whether `skillData`
   writes (rule 2) survive the in-place rebuild is not settled by a fixture; M3-16 decides it.

**Line points** (M3-01, `meta/capture_points.toml`). Each stage after `offence.skill_data` opens
at a `line` point of the same id, on the first line of the stage that can hold one (a one-line
statement, no loop header) and before the stage's first output write, so a slice's entry is its
stage's point and its exit the next stage's. `offence.skill_data` opens at the `offence.entry`
call point. M5-09's `offence.leech` (`:4621`) and `offence.combine_leech` (`:5135`) close hit
damage and combine B. Per-pass points take the hand from the pass; the two loop entries
(`:2853`, `:3591`) sit after the pass's locals, which they list (`pass`, `source`, `cfg`).

| Point | Line | Scope |
|---|---|---|
| `offence.costs` | 2366 | skill |
| `offence.pass_list` | 2667 | skill |
| `offence.hit_chance_speed` | 2853 | pass |
| `offence.combine_speed` | 3314 | skill |
| `offence.hand_buffs` | 3591 | pass |
| `offence.crit` | 3963 | pass |
| `offence.damage_effects` | 4200 | pass |
| `offence.hit_damage` | 4270 | pass |
| `offence.leech` | 4621 | pass |
| `offence.average_dps` | 4801 | pass |
| `offence.combine_dps` | 4962 | skill |
| `offence.combine_leech` | 5135 | skill |

No line between `:4270` and the base damage loop can hold a point, so `ReservationDpsMultiplier`,
which reads only the enemy ModDb, belongs to `offence.hit_damage`. `offence.conversion` writes
no output, so it has no point: `offence.pass_list` closes costs.

## 4. Coupled blocks

| Block | Stays together | Why |
|---|---|---|
| Conversion table | all of §1's conversion steps | the simultaneous application and the whole-percent rounding only give PoB's table as one computation |
| Base and hit damage | the pass's gain table, base damage, `summed` with its converted and gained parts in PoB's order, both inner crit passes per damage type, `allMult` | `summed` feeds `calcDamage`'s single rounding, and its gained part reads the gain table built in the same pass; splitting would move either |
| Combine | combine A with the DPS multipliers; combine B with average DPS of the last hand | both read every hand's finished table |

Conversion and gain have **no reliable trace boundary**: they write
`activeSkill.conversionTable` and `activeSkill.gainTable`, not output, and trace v2's skill
state (note 0011 §2: flags, cfg, data, ModList and weapons) holds neither table. M3-11
therefore delivers the matrix's unit tests, and M3-12 owns the coupled slice (conversion, the
gain table and hit damage).

## 5. Order-sensitive arithmetic

- **`pairs` order in the conversion.** PoB applies the temporary conversions of a source with
  `pairs` over string keys (`:2640–2652`), whose order changes between processes (crosscheck.md
  §15). An entry for a skill-converted destination sets that destination's share, overwriting
  what an earlier entry added to it, and float additions into one share can land in either
  order. The final `mult` is recomputed from the rounded shares, so only the shares matter. The
  matrix applies a source's entries (at most five) in every order; when the rounded shares
  differ between orders, it keeps PoB's list order and reports the source in
  `ConversionMatrix::order_dependent()`. M3-11 turns every reported source into the
  `offence.conversion_order` diagnostic (`Unsupported`); the stage never uses the list-order
  shares silently, so no result relies on an order PoB does not fix.
- **Gain-as.** The gain table (§1) is filled in every loop B pass, so "gain as extra" mods change
  hit damage: `port-itemparse-rune-effect-sorceress-l50` gains 36% of its physical damage as
  fire, and its golden's `FireSummedMinBase` is `0.72`, twice `0.36`. Gains are not rounded, the
  `DamageGainIsOnlyCold` sum runs in destination list order, and `summed` adds
  `base * mult`, then `converted`, then `gained`, as PoB does.
- **Rounding points.** Whole percent per destination (`round`, `Common.lua`); `mult` from the
  integer total over 100; one `round` per damage type per inner pass in `calcDamage`. The matrix
  uses `pob_math::round`, never `f64::round`.

## 6. Test plan

- **Unit, `ConversionMatrix`:** no conversion (`mult` 1); scaling over 100% (TestOffence: three
  40% conversions give 0.33 each, `mult` = `1 - 0.99`, bit for bit); fractional `summed`
  (`port-offence-conversion-fractional`: Physical 2 → `PhysicalSummed` 1.5, `ColdSummed` 0.5);
  skill then global conversion; negative sums clamped; the order-dependent shape reported.
- **Unit, gain:** the rune-effect golden's gained fire bit for bit;
  `offence-conversion-skill-global-ranger-l50`'s golden (a skill conversion, a global conversion
  out of its destination and a gain into it) for the shares, `mult` and every `summed` bit for
  bit; the gains redirected to Cold in list order.
- **Unit, combine:** each mode on both hands and on one hand, against the hand and combined values
  of `proj-dual-wield-warrior-l50`'s golden (`Speed` by harmonic mean, `AverageDamage` and
  `TotalDPS` by `Dps`).
- **Unit, pass list:** spell, one-hand attack, dual wield: passes, hands, tables created.
- **Schedule:** the pushed invocations on the dual-wield and spell cases equal §3's order and keys.
- **Hand-pass entry state:** on the dual-wield fixture, the state the pass list gives each hand
  equals the trace's: no hand table at `offence.entry`, both tables created by the pass list
  (writers `:2669` and `:2670`) before any hand runs, and a main-hand and an off-hand table at
  `offence.exit`. Trace v2 captures the skill at `offence.entry` (note 0011): the pass list
  built from its captured flags passes exactly the hands whose weapon data and cfg it holds, and
  no cfg has `skillStats` yet. Comparing each hand's source after the overrides needs the
  per-pass line point `offence.hit_chance_speed` (`:2853`, locals `pass`, `source` and `cfg`);
  the test is extended when M3-24 gives that point state, and lists it as the entry point of the
  loop slices.
- **Crosscheck:** no slice here (M3-24 builds them from §3 and §4).
