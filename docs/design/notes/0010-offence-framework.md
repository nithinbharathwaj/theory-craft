# 0010 · Offence family framework (M3-08)

- Status: proposed; implemented by M3-08 (`m3-08b` onwards; §7 by `m3-08f` to `m3-08i`).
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

At 60e8e7c4b the main hand of a `replaceUnarmed` skill takes `1000 / skillData.attackTime` as its
`AttackRate` and no other weapon value. Loop A adds `skillData.additionalAttackTime` (seconds) to
the weapon's time, caps a pass with `PlagueBearerStored` at one use per charge time, and, for a
skill limited by detonation, raises the hit time to at least
`DetonationTime / ActiveEarthquakeLimit`. Without that limit's value the engine reports
`offence.detonation_limit`.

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

The framework's only output family is `Offence`, the actor-level twin of `HandOffence` (§7.5);
each owner stage declares the families it writes.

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
state (note 0011 §2: flags, cfg, data, ModList and weapons) holds neither table. So:

- M3-11 delivers the `offence.conversion` stage, the matrix unit tests and an entry-injected
  comparison. It has no slice of its own: it writes no output, and `offence.pass_list` closes the
  costs slice.
- The M3-12 slice (`offence.hit_damage` → `offence.leech`) needs the conversion and gain tables.
  Until M3-24 captures them, the slice runs `offence.conversion` on the captured skill mod list as
  a coupled prefix. This is valid only if no mod added between `CalcOffence.lua:2583` and the gain
  table (`:4272`) matches a conversion name. The prelude's random conversion and gain mods
  (`:1483–1540`) come before `:2583`; Infernal Cry's `DamageGainAsFire` (`:3653`) changes the gain
  table, not the matrix.
- Entry states with weapon mods need the mod model to read `sourceSlot` first.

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

## 7. Offence state

§2 and §3 fix the order of the stages. This section fixes what they share: where the skill's cfgs,
data, flags and mod list, the weapons, the pass list and each pass's output live, and how a stage
reads and changes them.

### 7.1 Behaviour reference (PoB @ 868135ae)

| State | Built | Changed by offence |
|---|---|---|
| `activeSkill.skillModList` | per perform: an empty ModList over `baseSkillModList` (`CalcPerform.lua:1415`; the base list from `CalcActiveSkill.lua:517-519`) | `NewMod`/`AddMod`/`ReplaceMod` throughout (`:393`, `:405`, `:597`, `:891–1164`, §3 rule 2); `skillModList.conditions` (`:2998`) |
| `activeSkill.skillCfg`, `weapon1Cfg`, `weapon2Cfg` | once, in `initEnv` (`CalcActiveSkill.lua:704–725`); a weapon cfg's `skillCond` inherits the skill cfg's through `__index` (`:719`, `:724`) | `skillCfg.skillCond` (`:871`, `:875`); `weaponNCfg.skillStats = output.<Hand>` (`:2677`, `:2707`); `cfg.skillCond.CriticalStrike` (`:4368`, `:4629`) |
| `activeSkill.skillData` | once (`CalcActiveSkill.lua:852–869`, `SkillData` mods `:934–937`): numbers, booleans and strings by name | `:721`, `:1423–1465`, `:1890–2026`, `:3023`, `:3289`, `:5130` |
| `skillFlags` (`statSet.skillFlags`) | once (note 0013) | `:688–690`, `:724`, `:873`, `:877`, `:1484`, `:1626`, `:1650`, `:1888` |
| `actor.weaponData1`, `weaponData2` | once (`CalcSetup.lua:2187–2219`) | never; read by the prelude (`:940–958`), the pass list and crit |
| pass list and sources | per call (`:2666–2750`): a hand's source is a **copy** of its weapon data with the overrides; the `Skill` pass's source **is** `skillData` (`:2742`) | — |
| `activeSkill.conversionTable` | per call (`:2583–2664`) | — |
| loop A's cross-hand locals | per call (`:2841–2843`) | main hand writes, off hand reads (`:2904–2909`) |
| pass output | `output` for the `Skill` pass, `output.MainHand`/`OffHand` for a hand | every loop stage |

### 7.2 Decision: one home per PoB lifetime

| PoB state | Home | Type |
|---|---|---|
| skill cfg, hand cfgs, `skillData`, `skillFlags` | `State`, beside each `SkillState`, set by setup | `SkillCalc` |
| `skillModList` | the existing `SkillState::mod_list()` store | a World ModList |
| `weaponData1`/`weaponData2` | `State`, on the actor | `[Option<WeaponSource>; 2]` |
| `actor.weaponRange1`/`weaponRange2` (set by the skill data stage, `CalcOffence.lua:1662`, `:1665`; read by `calcAreaOfEffect` from later stages) | `State`, on the actor | `[Option<f64>; 2]` |
| pass list, hand sources, conversion table, loop A's carry | `State`, on the actor | `OffenceCall` |
| pass output | the actor's `StatStore` (existing) | `HandStat`; the `Skill` pass writes its twin `OutStat` (§7.5) |

`OffenceCall` also records the skill whose pass list attached the hands. `offence.pass_list` sets
it with the passes, and every hand stat write (`set_hand_stat`, which `set_pass_stat` uses) is
mirrored into that skill's hand cfg, as PoB's `weaponNCfg.skillStats` is `output.<Hand>` itself
(`:2677`, `:2707`); no writer can skip the mirror.

Stages share nothing but the `State` (ADR-0001 §5), and §3 rule 2 forbids copies, so every piece
of shared offence state is one mutable record in the `State` with the lifetime PoB gives it: what
persists across performs in PoB persists here, and what PoB rebuilds per call is overwritten at the
same point. Nothing is reset by the framework.

`SkillState` keeps `Eq`; `SkillCalc` (holding `QueryCfg`) and `OffenceCall` (holding
`ConversionMatrix`) are stored apart from it.

### 7.3 Types

In `tc-engine`:

- **`SkillCalc`** (`skill_calc.rs`): `flags: SkillFlags`, `data: SkillData`, the skill cfg and
  one optional cfg per hand. A hand cfg is stored materialised: its own skill conditions, the skill
  cfg's conditions it does not shadow, and its skill stats. The set of its own entries is a
  `Vec<VarId>` (`VarId` has no `Ord`). A skill-cfg condition write is copied
  into every hand cfg that has no own entry for it, which is `__index` evaluated at write time; a
  hand-cfg write sets the hand's own entry. A hand's skill stats are its output table: once the pass
  list **attaches** the hand (PoB's `skillStats = output.<Hand>`), every write to that table is
  mirrored into the cfg; attaching clears earlier mirrors, as PoB points the cfg at a new table on
  each call.
- **`SkillData`**: PoB's open `skillData`, a map from name to `ModValue` restricted to numbers,
  booleans and strings (a table or function value fails closed with
  `CalcError::SkillDataValue { stage, key }`). `number`, `truthy`, `get`, `set`, `remove`.
  Keys are `&str` constants in the owner stage's module. No PoB reader iterates it, so key order is
  free.
- **`WeaponSource`** (`weapon.rs`): typed `weapon_type`, `attack_rate`, `attack_speed_inc`,
  `crit_chance: Option<ModValue>` (an override keeps its Lua type: `"100"` is not `100`),
  `damage: DamageTypeMap<HitRange>` (`min`, `max`, each optional), `reload_time`, `range`, and
  `extra` holding every other key, so a captured weapon reads back losslessly.
  `WeaponSource::unarmed(&UnarmedWeapon)` builds `data.unarmedWeaponData[class]`.
- **`PassSource<'a>`**: `Skill(&SkillData)` or `Hand(&WeaponSource)`, with one accessor per
  source key offence reads (`crit_chance`, `attack_rate`, `attack_speed_inc`, `reload_time`,
  `damage(type)`, `weapon_type`) and `get(key)`. The `Skill` variant borrows the skill's data
  itself, so a `skillData` write during a loop is seen through the source, as in PoB.
- **`OffenceCall`**: `passes: PassList`, `sources: [Option<WeaponSource>; 2]`,
  `conversion: Option<ConversionMatrix>`, `main_hand_accuracy: Option<StoredAccuracy>`. Its
  writers are the PoB points that rebuild it: `offence.conversion` replaces the matrix;
  `offence.pass_list` replaces passes and sources, attaches the hands and clears loop A's carry.
- **`CfgSel<'a>`**: `Nil` (PoB's `nil` cfg), `Skill(&SkillRef)`, `Hand(&SkillRef, Hand)`,
  `Given(&QueryCfg)` (a stage's own modified copy, such as a cfg with an extra condition).
- **`OffenceAt`**: actor, skill and hand of an offence invocation, from its `InvocationId`;
  `pass()` gives the `OffencePass`, `cfg()` the pass's `CfgSel` (`Skill` pass → skill cfg).

### 7.4 Reading and writing

`StageCtx` gains the offence methods in a child module of `stage`, so every write still reserves
budget and checks families:

- reads: `skill_calc`, `weapon`, `weapon_range`, `offence_call`, `pass_source`, `pass_stat`;
- queries: `query_skill(skill, cfg, |world, store, cfg, budget| …)` and
  `query_store(store, cfg, …)`, which lend the selected cfg from the state for the closure, so a
  query never clones a cfg;
- skill writes: `add_skill_mod`, `replace_skill_mod` (PoB's `ReplaceMod`), `set_skill_list_condition`,
  `set_skill_data`, `remove_skill_data`, `set_skill_flag`, `set_cfg_condition(skill, sel, var, value)`;
- call writes: `set_conversion`, `set_passes`, `set_main_hand_accuracy`;
- actor writes: `set_weapon_range`;
- setup writes: `set_skill_calc`, `set_weapon`;
- output: `set_pass_stat(at, stat, value)`.

A stage interleaves its mod additions and queries in PoB's order, and each addition lands at the end
of the skill's list immediately: the inevitable-crit `CritMultiplier` MORE is added before the
`More` query and the bifurcation MORE after it, as at `:4082` and `:4168`.

### 7.5 Pass output

A loop stage writes a pass stat with `set_pass_stat`: a hand pass writes the hand's table (and its
cfg's mirror); the `Skill` pass writes the actor's `OutStat` of the same PoB name. Those actor stats
form the `Offence` family, the twin of `HandOffence`, which the combining stages also write with
`set_stat` (combine A and B write `output.<stat>` of the same names). A test checks that every
`HandOffence` stat has its twin. A skill-level stat outside the twin list (for example
`AreaOfEffectMod`) goes in its owner's family.

### 7.6 What is not state

Game data and constants (`data.misc`, `unarmedWeaponData`, the granted effect's `castTime`, found by
the skill's id), config inputs (`env.configInput`), the calc mode (`env.mode_effective`) and the
class are stage constructor arguments, as for `Resistances`; they never enter the `State`. A config
input offence reads joins `setup.config`'s read inputs, so reading it is not reported as an
unsupported option.

### 7.7 Fit with M3-07 and M3-16

M3-07 (`buildActiveSkillModList`) fills the skill's existing mod list store as the base list and
calls `set_skill_calc` once per skill with the flags, the data and the cfgs (note 0013 §4); it keeps
no other copy of them. The builder of `actor.weaponData` calls `set_weapon` (the unarmed weapon
now, items with M4). M3-16 adds the per-perform list of §3 rule 5: at each perform the skill's
`mod_list()` becomes a fresh child ModList of the base list, so offence code does not change.

### 7.8 Injected testkit

`SkillCheckpoint` gains `calc: Option<SkillCalcCheckpoint>` and `ActorCheckpoint` gains
`weapons: [Option<WeaponSource>; 2]`. Because `QueryCfg` has no equality, the checkpoint holds a
cfg as `CfgCheckpoint { flags, keyword_flags, skill: SkillCfg, conditions }`.
`tc_crosscheck::injected::checkpoint_with(bytes, key, &GameData)` reads trace v2's skill state
(note 0011 §2): `flags`; `data`; `cfg` with `flags`, `keywordFlags`, `skillName`,
`summonSkillName`, `skillTypes`, `skillDist`, `slotName` and `skillCond`, and the `gem:` and `skill:`
references resolved through the game data by the builder setup uses; per hand, `weapons.<Hand>.data`
as the actor's weapon (it is `actor.weaponDataN`) and `weapons.<Hand>.cfg` as the hand cfg, whose
`skillCond` object must inherit (`index`) the skill cfg's. Any other cfg field fails the decode.
`ctx_from_checkpoint` installs them, fills each actor's `StatStore` with the checkpoint's output
numbers that have an `OutStat`, and `Injected::checkpoint` reads the state back.

Trace v2 captures each hand's weapon data whenever the actor has it, with or without a hand cfg,
so a spell's `weaponData1` (read by the prelude, by crit and by Battlemage) is in its entry state,
and decodes as the actor's weapon without a hand cfg. Each hand also holds the actor's
`weaponRangeN` once the prelude has set it (`:1662`, `:1665`), which loop B's area calculations
read (`:716`, `:719`); `ActorCheckpoint::weapon_ranges` carries it. The skill's `supportList`
is captured as each support's granted effect, gem, level and quality, and decodes as
`SkillCalc::supports`, with each gem's colour from its first granted effect, which Integrated
Efficiency counts (`:978–994`) (M3-24).

A stage inside the pass loops starts from per-pass state, which the checkpoint carries without
re-running the pass list (M3-24):

- A hand cfg whose `skillStats` refers to `output:<actor>/<Hand>` (the minion's output is the
  player's `output.Minion`, so its tables are `output:minion/Minion/<Hand>`) is attached
  (`SkillCalcCheckpoint::attached`, `SkillCalc::attached`), as `:2677` and `:2707` leave it.
  `ctx_from_checkpoint` attaches it and mirrors the hand table into it.
- `ActorCheckpoint::hands` holds `output.MainHand` and `output.OffHand`, empty or not, and
  `ActorCheckpoint::flags` the top-level flags (`ShowBurst`, the `HasCost` flags).
- `ActorCheckpoint::offence` rebuilds the actor's `OffenceCall` from the `passList` local: the
  pass list from its labels and the skill's `attack` flag, and each hand's `pass.source` as
  PoB left it after its overrides (`:2678–2695`, `:2708–2733`). The current `pass` local must
  name the capture's hand.
- `SkillCalcCheckpoint::level` holds `activeEffect.level`.
- `Checkpoint::env` holds the env inputs offence reads, which a stage takes when it is built,
  among them the item ModDB's multipliers the flask scaling copies (`:911–915`), and
  `Checkpoint::locals` the number locals, such as the hit damage totals average DPS reads
  (`:4363–4364`, `:4801`, `:4903`).
- The party members are excluded: `calcResistForType` reads `env.partyMembers.modDB` and its
  output (`:835–836`, called at `:4480` and `:4491`), and the engine has no party model. Trace v2
  captures only the party ModDB's mod count, and `checkpoint_with` refuses a capture whose count
  is not 0, so no injected slice runs on a party.

### 7.9 Stage files

Each owner writes only its stage module, its own output family and its tests; the shared files are
done by four branches: `m3-08f` (types), `m3-08g` (`StageCtx`), `m3-08h` (the mods helper and
weapon ranges; the base of the stage tasks) and `m3-08i` (checkpoints).

| Owner | Module under `stages/offence/` | Output family |
|---|---|---|
| M3-09 | `skill_data.rs` | `OffenceSkill` |
| M3-10 | `costs.rs` | `OffenceCosts` |
| M3-11 | `conversion.rs` | none |
| M3-13 | `crit.rs` | `Offence`, `HandOffence` |
| M3-14 | `pass_list.rs`, `speed.rs` | `OffenceSpeed`, `Offence`, `HandOffence` |
