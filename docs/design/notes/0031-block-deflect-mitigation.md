# 0031 · Block, deflection, mitigation and damage-taken conversion (M5-06)

- Status: proposed; implemented by M5-06.
- Task: PLAN M5-06; extends the defence stages of design note 0004 §7 and the block stage of
  M2-31
- Requires: M2-31 (gear defences and block)
- Binding: ADR-0001 §4 and §5, design notes 0002 and 0004, `docs/standards/{architecture,rust}.md`

## 1. Behaviour reference (PoB @ 868135ae)

| What | Where |
|---|---|
| Effective block chances, their luck and the block effect | `Modules/CalcDefence.lua:1079-1103` |
| Evade chances, deflection rating, chance and effect | `Modules/CalcDefence.lua:1487-1578`, `calcs.monsterHitChance` and `calcs.deflectChance` (`:41-55`) |
| Spell suppression and dodge | `Modules/CalcDefence.lua:1580-1629` |
| Damage reduction per type and its maxima | `Modules/CalcDefence.lua:1875-1890` |
| Recovery on block and suppression, damage avoidance | `Modules/CalcDefence.lua:1915-1939` |
| Damage taken as another type, and the damage taken multipliers | `Modules/CalcDefence.lua:2355-2493` (`calcs.buildDefenceEstimations`) |

Done is slice `M5-06`: every key of §2 exact on the block, damage reduction and deflection
fixtures and their controls, and the `AfterDefence` capture equal to PoB's `defence.exit` on
those keys.

## 2. Stages

All run for the player in the `perform` steps, inside the `AfterDefence` checkpoint, which stays
`coupled` (`checkpoint_map.toml` lists them in order).

- **`defence.block`** (extended, writes `Block`) adds, after the chances and the
  `CannotBlock…` overrides, each `Effective<chance>` of the four block chances and their
  average, then `BlockEffect` (100 minus the `BlockEffect` `BASE` sum) and, when it is not 0,
  `ShowBlockEffect` and `DamageTakenOnBlock`. In effective mode (the `Effective` condition) a
  chance first loses the enemy's `reduceEnemyBlock`, floored at 0, and is then rolled once per
  step of luck: `<chance>IsLucky` adds one, `<chance>IsUnlucky` takes one away
  (`tc_core::calc::avoidance::with_luck`); outside it the effective chance is the chance.
- **`defence.hit_avoidance`** (new, writes `HitAvoidance`, after `defence.base_defences`)
  owns PoB's tail of the primary defences and the suppression and dodge block: the enemy's
  accuracy (`round(calcLib.val(enemy, "Accuracy"))`, with the distance penalty under
  `EnemyAccuracyDistancePenalty`), the evade chances from the evasion ratings (PoB's `splitEvade`
  / `noSplitEvade` choice included), the deflection rating, chance and effect, then spell
  suppression (adding Acrobatics' `SpellDodgeChance` mod under
  `ConvertSpellSuppressionToSpellDodge`) and dodge. PoB scales only the deflection *gained* from
  evasion and armour by the `DeflectionRating` modifiers, not the flat rating.
- **`defence.mitigation`** (new, writes `Mitigation`, last) owns damage reduction, recovery on
  block and suppression, and damage avoidance. It adds PoB's unsourced
  `ArmourAppliesToPhysicalDamageTaken` `BASE` 100 mod first. Per damage type in `dmgTypeList`
  order: the maximum is the type's `MAX` or the data cap, at most the global maximum; the base
  reduction is the type's (and for an element `ElementalDamageReduction`'s) `BASE` sum floored at
  0, at most the maximum; the reduction from hits adds the `…WhenHit` sum to it, at most the
  maximum but **not** floored. `specificTypeAvoidance` is whether a type's avoid chance is above 0.

PoB writes these after the pool and regeneration steps the engine runs earlier (note 0004 §6).
None of those steps reads what these stages write or the mods they add, so moving them is safe;
the stages that do read them (EHP, M5-07) run later still.

## 3. Damage taken as another type

PoB builds the damage shift tables and the damage taken multipliers only in
`calcs.buildDefenceEstimations`, after `defence.exit`, from the enemy's damage the EHP block
derives. The shift table itself is no output: PoB writes it only through `<type>TakenDamage`,
which needs the configured enemy damage. It is therefore a stage of the defence estimations
schedule step, with its own checkpoint mapped to `buildDefenceEstimations.exit`, built with EHP A
(M5-07, design note 0032): this task leaves it unwritten rather than modelling a table no output
checks.

## 4. Reported, not modelled

- `defence.ally_block` (M2-31): block taken from a parent or party member.
- `EHPUnluckyWorstOf` is read as 1: it is a config input, and a saved value already reports
  `config.options` until config options land (M5-23).
- `enemySkillTime` stays unwritten: it reads the enemy's configured speed and action speed, which
  the EHP step owns.

## 5. Tests

`crates/engine/tests/{block,mitigation,hit_avoidance}.rs` on hand-built ModDbs, each branch
of §2 with a value that tells it apart. `m1_slices.rs` runs slice `M5-06` with the real stages and
compares the `AfterDefence` capture with the trace's `defence.exit` capture on its keys. The
fixtures `custom-mitigation-warrior-l50` (damage reduction with a lowered maximum, block effect,
lucky block, recovery on block, a damage avoidance, on a shield) and
`custom-deflection-ranger-l50` (evasion, flat and gained deflection, increased deflection and a
larger deflect effect) give the keys values other than their defaults; the block fixtures of
M2-31 and the Tactician's lowered physical maximum cover the rest.
