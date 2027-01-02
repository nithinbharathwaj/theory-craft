# 0004 · Attribute stage (M1-18)

- Status: proposed with the implementation (first commit of M1-18).
- Task: PLAN M1-18 (consumed by M1-19, M1-20, M3-04)
- Binding: ADR-0001 §4 and §5, `docs/standards/{rust,architecture}.md`, design notes 0002 and
  0003

## 1. Behaviour reference (PoB @ 0ed218c5)

`calcs.perform` calls `doActorAttribsConditions(env, env.player)` (`CalcPerform.lua:1863`) after
the keystones, the minion setup and the flasks and charms. M1 sets up neither minions nor flasks
and charms (setup reports `items` and `skills`); keystones are design note 0018. The function (`:264-530`) sets loadout and main-skill
conditions, then `calculateAttributes` (`:233-262`), `TotalAttr`, `Devotion` and `Tribute`, the
attribute bonuses, `calcBuffRadius` (`:203-232`) for Presence and Surrounded, and the
`EnemyInPresence` and `Surrounded` conditions. No later code writes the attribute outputs. Done
is slice `M1-18`: `Str`, `Dex`, `Int`, `LowestAttribute`, `TotalAttr` and both radii exact,
`Devotion`, `Tribute` and the radii in metres present, `PresenceMod`, `SurroundedMod` and
`Minion` absent, on its 46 fixtures.

## 2. Stage

One stage, `perform.attributes` (`perform::Attributes`), in `PerformStages`' attributes slot:
`perform.attributes|player|MeleeUnarmedPlayer|-|main|1`, the perform step after
`perform.keystones` (design note 0018). It
declares `OutFamily::Attributes` and `OutFamily::Charms` and writes, in PoB's order:

0. `WarcryPower` (note 0021), then `EmptyCharms`, which `calcs.perform` writes just before (§6);
1. conditions `OffHandIsEmpty`, `Unarmed` and `Unencumbered` (§3);
2. **two evaluations** of the attributes (`ATTRIBUTE_EVALUATIONS`): each writes `Str`, `Dex` and
   `Int` (`max(round(calcLib.val), 0)`), each before the next is read, so `PerStat` tags see it;
   then `LowestAttribute` and the twelve attribute conditions, true or false. Mods tagged with a
   condition count from the second evaluation, whose values are the results;
3. `TotalAttr`, `Devotion`, `Tribute`;
4. mods `Life`, `Accuracy` and `Mana` `BASE` with sources `Strength`, `Dexterity` and
   `Intelligence`, unless their flags turn them off; Accuracy per Dex is `DexAccBonusOverride`
   or `data.misc.AccuracyPerDexBase` from `tc-data`;
5. `PresenceRadius`, `PresenceRadiusMetres`, the `Surrounded` pair, and each `…Mod` ratio only
   when it is not exactly 1 (NaN for a base of 0, as in PoB);
6. conditions `EnemyInPresence` and `Surrounded`.

The double evaluation is a repeated step inside the one invocation, not a repeated invocation:
PoB repeats only `calculateAttributes`, and the checkpoint map row's stage list is
`perform.attributes` once. Its attribution stays `coupled` (design note 0002 §9): the trace
captures no call between the attributes and `calcs.defence`, although `perform` runs more in
that window: attribute requirements (`:1884`), heralds, auras, buffs and curses (`:1988` on),
`doActorCharges` (`:2946`, `:3260`, `:3376`), guard buffs (`:3111`), `doActorMisc` (`:3261`,
`:3377`) and the non-damaging ailments (`:3267`). M1 models none of them; M5-04 adds
`doActorCharges` and `doActorMisc` for the player (note 0021). They write no attribute key, and
the later stages that read what the others would add carry the diagnostics for them.

## 3. Conditions the stage cannot decide yet

- **Loadout.** M1 equips nothing (setup reports `items`), so the main hand is PoB's unarmed data
  (`type = "None"`) and there is no off hand or gloves: exactly the three conditions of §2.1.
- **Main skill (`mode_combat`, read from the `Combat` condition).** `AttackedRecently`,
  `HitRecently` and 17 more (`UsedGlorySkillInPast20Sec` among them) come from the main skill's flags and types, which skill setup (M3-04)
  models. The ailment conditions (`CanInflictScorch`, `…Brittle`, `…Sap`) and the exposure
  conditions (`mode_effective`, `CanApply…Exposure` with their `FLAG` mods) are set when the
  actor's own mods decide them; otherwise they depend on the main skill's cfg or mod lists.
- **Undecided conditions are not set.** After the stage, if a tag reads one on the actor, the
  stage reports `Unsupported { mechanic: "perform.main_skill_conditions" }` once. A tag reads the
  actor when it is a `Condition` tag, or an `ActorCondition` tag without an actor, on the actor's
  own mods, or an `ActorCondition` tag on its or its enemy's mods whose link reaches the actor. A
  mod nested in a value is applied to an actor its consumer chooses, so any such tag in it
  counts. No M1 fixture has such a tag,
  so the slice stays diagnostic-free. The scan charges a `ModEvals` per mod before reading it.
- **Abyssal Wasting** (`CalcPerform.lua:1493-1504` @ 60e8e7c4b). PoB sets the conditions named by
  the player's `AbyssalWastingImpliesCondition` mods when the enemy is `AbyssalWasted` under the
  main skill's cfg. That needs skill setup, so a player with such a mod whose enemy has any
  `AbyssalWasted` mod reports `perform.main_skill_conditions`, and no condition is set.
- **Shrines and `Gigantic`** add mods the stage does not model: any of their flags reports
  `perform.shrines`.

## 4. Arithmetic

`calcLib.val` is `tc_moddb::calc::calc_val`; `round` and `math.max` are `pob_math`'s. PoB writes
the radius and area scalings inline as `base * (1 + inc / 100) * more`, left to right, which
differs in the last bit from `calcLib`'s order: `Scaler::apply_left_to_right` is that rule's one
function. An `OVERRIDE` that is not a number or a numeral string is
`CalcError::NotANumber`, where PoB raises a Lua error.

## 5. Tests

- **Unit** (`crates/engine/tests/attributes.rs`): the second evaluation counts a mod tagged with
  a first-evaluation condition and a third would not; rounding and the floor at 0; each bonus
  flag; the radius ratio, override and NaN; the distance conditions; loadout, exposure, shrine
  and undecided-read diagnostics; `NotANumber`; the scan's budget.
- **Slice** (`crates/crosscheck/tests/m1_slices.rs`): setup, this stage, stubs for pools,
  resistances and base defences, and the projection at `AfterDefence`, on every `M1-18` fixture;
  every slice key compared exactly (0 ULP), every absent key absent, no diagnostic. M1-19 and
  M1-20 replace the stubs and add their slices.
- **Instances:** the `checkpoint_map.toml` instance test is unchanged: the stage keeps the id
  and slot its row names.

## 6. Amendment: M1-19 (pool stage)

Behaviour reference (PoB @ 0ed218c5): `CalcDefence.lua` `calcs.doActorLifeManaSpirit`
(`:74-125`) and `calcs.doActorLifeManaSpiritReservation` (`:177-345`); `CalcPerform.lua`
`calcs.perform` § `charmLimit` and `mergeCharms` (`:1775-1857`).

**One evaluation.** PoB evaluates the pools four times (`CalcPerform.lua:3314`,
`CalcDefence.lua:1000`, `:1203`, `:1648`) and the reservations twice; the outputs are the last
call's. The stage evaluates once, after the attributes, which gives the same values only while
the inputs of the last call equal the stage's. Three things break that, and each is reported:

- a pool mod's tag reads a condition the stage sets (`FullLife`, `Low<pool>`) or an output no
  step before it writes (a later pool's maximum, a reservation output, a resistance or defence),
  which the last call sees from an earlier call or a later stage: `defence.pool_feedback`. A
  pool reading an earlier pool's maximum (Mana from Life) is exact, as within each PoB call;
- `calcs.defence`'s resource conversion (`CalcDefence.lua:1356-1461`) adds `<pool>Total` again,
  so the last call counts `LifeTotal` and `ManaTotal` twice, and adds what armour, evasion,
  energy shield, ward or the other pool convert to or gain as life or mana as `Extra<pool>`:
  any such `BASE` mod reports `defence.pool_conversion`;
- the steps between the attributes and the defences set conditions, multipliers and outputs the
  stage's mods may read: `perform.charges_misc_buffs`, below.

When a later stage adds pool mods inside `calcs.defence`, the schedule runs the pool block again
at that point (decided in review) rather than this stage growing a special case.

**Empty charm slots.** Just before the attributes, in combat (`mode_combat`, the `Combat`
condition), PoB writes `EmptyCharms`: the `CharmLimit` override or `BASE` sum, at most 3, less
one per charm equipped. M1 equips none (setup reports `items`), so it is the limit;
`perform::charms` writes it (family `Charms`) as the attribute stage's first step, because no
PoB call separates it from the attributes and the `AfterDefence` row lists the stages. A Shaman
with Hunter's Talisman and Sacred Flow (`+40 Spirit per empty Charm slot`) has Spirit 140, as
PoB computes in a one-off golden run of that tree.

- **Stage.** `defence.pools` (`perform::Pools`) fills `PerformStages`' pools slot and declares
  `OutFamily::Pools`. It writes `LowLifePercentage` and `FullLifePercentage`, then each pool in
  the order Life, Mana, Spirit, each written before the next is read (a `PerStat` tag of Mana can
  read Life); then Chaos Inoculation (`Life` 1, condition `FullLife`, flag `ChaosInoculation`,
  which is absent without it) and `LowestOfMaximumLifeAndMaximumMana`; then the reservation
  outputs and the `Low<pool>` conditions, which PoB only ever sets true.
- **Shared block.** `tc_core::calc::pool` holds the arithmetic, pure: `PoolMods::maximum`
  (conversion capped at 100, the scaling multiplied left to right as PoB writes it inline,
  `+ total`, `round`, at least 1) and `Reservation::of`, whose `ReservedPool` gives each
  reservation output. Minions (M3) query their own ModDb and reuse it.
- **ModDb queries.** The perform stages share `perform::db::Db` (moved out of the attribute
  stage). An override is written as PoB writes it, so one that is not a number is
  `CalcError::NotANumber`: the typed output cannot hold it.
- **Reservation without skills.** `ExtraLifeReserved` is the percentage of life reserved and,
  like `ExtraManaReserved` and `ExtraSpiritReserved`, the uncancellable percentage. Reported
  `Unsupported`, never skipped: `defence.skill_reservation` when the actor has a skill other than
  the default unarmed attack (whose data has no reservation; the others need skill setup, M3-04),
  and `defence.reserved_pool_aura` for a `GrantReserved<pool>AsAura` mod, read with `HasMod`, so
  its tags are not checked. The skill scan charges an iteration per skill first.
- **Steps before the defences.** PoB runs banners, warcry power, brands, totems, minions, loot,
  flasks and charms (`CalcPerform.lua:1193-1862`), then `doActorCharges`, `doActorMisc`, the
  buffs, auras and curses, and the enemy's ailments (`:2946-3377`); they set conditions and
  multipliers such as `UsingFlask`, `Fortified`, the charge counts and `AffectedBy<buff>`.
  M5-04 models warcry power, `doActorCharges` and `doActorMisc` (note 0021). Modelling the rest
  needs skills, items and config M1 does not have, so the stage scans instead, as
  §3 does: when a mod named as one the stage reads has a `Condition`, `ActorCondition`,
  `Multiplier` or `MultiplierThreshold` tag (nested mods included) that reads one of those
  variables, or a `PerStat`, `PercentStat` or `StatThreshold` tag that reads (through
  `GetStat`) an output those steps write (the charge counts, `Rage`, the chill and shock values,
  the attribute requirements, every `…Limit`), it reports `perform.charges_misc_buffs` once. Tags
  read multipliers also as `divVar`, `limitVar`, `thresholdVar`, `percentVar` and
  `thresholdPercentVar`. The list, with prefix and suffix rules for the names PoB builds from a
  buff's or a flask's name, is `perform::unmodelled`, shared with the attribute stage (which
  scans the names it reads, its conditions' included, the same way) and the resistance and
  base-defence stages; its `Reads` and `any_read` are the scan the feedback check reuses. Each name and mod
  scanned charges a `ModEvals`.
- **Tests.** Unit tests of the block (`pool.rs`), the stage (`crates/engine/tests/pools.rs`)
  and the charm slots (`crates/engine/tests/charms.rs`);
  slice `M1-19` through `m1_slices.rs` with the attribute and pool stages, every key exact, no
  diagnostic.

## 7. Amendment: M1-20 (resistance and base-defence stages)

Behaviour reference (PoB @ 0ed218c5): `CalcDefence.lua` `calcs.defence`, the resistances
(`:859-994`), the recharge conversions (`:1112-1136`), the resistance-scaled increases
(`:1137-1200`) and the primary defences (`:1201-1476`). Done is slice `M1-20` (41 resistance
outputs, the defences, `Gear:*`, `ArmourDefense`, the recovery cap and the evasion ratings exact;
`CappingES` and `…ResistMax` absent) and slice `M1-20-armour-defense` (`RawArmourDefense`, which
PoB writes only under an `ArmourDefense` mod, and which slice `M1-20-no-armour-defense` keeps
absent for the other fixtures) with no diagnostic, and the `AfterDefence` capture equal to
PoB's `defence.exit` on the keys of those slices and of `M1-18` and `M1-19`.

- **Stages.** `defence.resists` (`perform::Resistances`, writes `Resistances`) and
  `defence.base_defences` (`perform::BaseDefences`, writes `Defences`) fill their slots after the
  pools; `defence.hit_avoidance` and `defence.mitigation` (note 0031) follow the base defences,
  and `defence.damage_taken` (note 0032) scans its reads too, skipping Glorious Madness (note 0032 §5).
  Both scan their read names with `unmodelled::report_reads` (§6) first, and charge an
  iteration per fixed loop step before any work. Mutated state: Melding's `OVERRIDE` maxima, the
  resistance-scaled `INC` mods (sourced from the flag's first mod), and life's and mana's `Extra…`
  and `…Total` `BASE` mods from `Conversion`, which PoB adds even when 0.
- **Resistances,** per element in `resistTypeList` order: the total is an override, else the
  `BASE` sum of the element's and (for an element) the `Elemental…` names times their modifier
  floored at 0; it is truncated (`lua::modf`) and written **before** the maximum is read, since a
  maximum may read it. The maximum is an override or `min(MaxResistCap, BASE sum)`, plus the
  block maximum under `MaxBlockChanceModsApplyMaxResist`; the resistance lies between
  `ResistFloor` and it. Damage over time sums with `ModFlag.Dot` and the same modifier; totems
  read the `Totem…` names. `ElementalResistMaxIsHighestResistMax` (Melding) is modelled; any
  resistance conversion reports `defence.resist_conversion`.
- **Base defences.** `conversion::convert` owns PoB's `resourceList` pass, which is coupled and
  order-sensitive. Pass 1 per resource: a defence's output starts at 0; each rate is
  `min(BASE sum, 100)`, 0 under `…CannotBeConverted`; a total above 100 is capped but **the rates
  are not rescaled**, since PoB rescales with `ipairs` over a name-keyed table, which visits
  nothing. Pass 2 per resource: the global base is its override, else its `BASE` sum plus what
  earlier resources gave it; each other resource gets `base × (rate + gain) / 100`, rounded when
  the giver is life or mana; a defence then keeps `base × (100 − total) / 100`, so a later
  resource's gift to an earlier defence lands on top. A defence is its base times
  `calcLib.mods` left to right (`Scaler::apply_left_to_right`) plus its `…Total` base, rounded and
  at least 0; an evasion rating is `Evasion × calcLib.mod` (`Scaler::apply`). M1 equips nothing,
  so every per-slot term and `Gear:*` is 0.
- **Reported, not modelled:** `defence.recharge_conversion` (the four `…AppliesTo…` flags),
  `defence.energy_shield_to_ward` (it changes the ward increase sum), and
  `defence.pool_conversion` when a life or mana share is not 0: PoB recomputes the pools after the
  defences (`CalcDefence.lua:1648`), while the pool stage runs before them.
- **Before M2 gear.** A conversion rate may read a resistance: "Convert 1% of maximum Life to
  twice as much Armour per 1% Chaos Resistance above 0%" is `LifeConvertToArmour` and
  `LifeGainAsArmour` with a `PerStat` tag of `ChaosResist`. Its rate is right only because the
  resistances run first; when gear brings it, a guard (a test, or a declared read of
  `ChaosResist` by the base-defence stage) must keep that order.
- **Tests.** `crates/engine/tests/{resistances,base_defences}.rs` on hand-built ModDbs, through
  the shared runner `tests/common/stage.rs`; `m1_slices.rs` runs slices `M1-20`,
  `M1-20-armour-defense` and `M1-20-no-armour-defense` with the four real stages, and compares
  the `AfterDefence` capture with the `defence.exit` capture of the trace on every key of those
  slices and of `M1-18` and `M1-19`. Two tree fixtures reach the branches the other goldens leave at 0: a Tactician with
  Evasion Rating gained as Armour, Defend with 200% of Armour and totem resistances, and an
  Acolyte of Chayula with doubled Chaos Resistance (a `MORE` mod under a multiplier with a
  global limit), its raised maximum and Life converted to Energy Shield, at a level where
  rounding the converted share changes the Energy Shield. Keystones (Iron Reflexes, Scarred
  Faith's `CappingES`, Eldritch Battery) are merged in `perform` (design note 0018). PoB
  finds no path to the totems' maximum resistance nodes (they carry the Oracle's frame), so
  those paths, resistance conversion (Smith of Kitava) and a pool conversion are covered by the
  unit tests only.
