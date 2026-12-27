# 0025 · Leech, gain on hit and gain on kill (M5-09)

- Status: implemented by M5-09 (`m5-09a` to `m5-09e`); the leech fixtures of §7 are committed.
- Task: PLAN M5-09; gated by its injected tests and fixtures (§7) until M5-27 adds its slice
- Requires: M3-16 (offence in production, design note 0015), M3-12 (hit damage), M3-15 (average
  DPS and combine B)
- Binding: ADR-0001 §4 and §5, `docs/standards/{architecture,rust}.md`, design notes 0002, 0004
  §6 and 0010 (§1 owners, §3 positions, §7 state), `docs/design/crosscheck.md` §6 and §7.4

## 1. Behaviour reference (PoB @ 868135ae, `Modules/CalcOffence.lua`)

| What | Where |
|---|---|
| The effective roll of the strongest of several leech instances | `getEffectiveRoll` (`:492-503`), `calcEffectiveInstanceRoll` (`:518-561`) |
| A type's leech percent; the "leech based on" copy of physical leech mods | `getDmgTypeLeechPercent` (`:572-615`) |
| A hand's effective instance; two hands' pooled roll | `calcHandEffectiveLeech` (`:624-643`), `calcPooledDualWieldLeech` (`:653-665`) |
| Per pass: crit and non-crit leech per type and resource under `LeechDmgCap`, instant share, duration, instances, the base range; gain on hit and on kill; enemy regeneration | `:4620-4798` |
| Once: both hands combined, `LeechAmount`, enemy leech resistance by `monsterLeechResistanceTable[enemyLevel]`, the recovery rate, instant and over-time rates, Immortal Ambition, `UnaffectedByNonInstantLifeLeech`, the `leech*` skill flags, `LeechGainRate` or `LeechGainPerHit` | `:5133-5316` |
| `<Res>RecoveryRateMod`, read by the combination | `Modules/CalcDefence.lua:1669-1675` |

"Done" is every injected run of §7 matching, on the M3-15 instances and the leech fixtures.

## 2. Stages, outputs and state

Two stages fill the slots note 0010 §1 gives M5-09, in `stages/offence/leech.rs` and
`leech/combine.rs`:

- **`offence.leech`**, per pass (loop B). Writes `HandOffence` (the `Skill` pass its `Offence`
  twin): `<Res>LeechFrom<Type>`, `<Res>LeechAmount{Hit,Crit}{Avg,Min,Max}`,
  `<Res>LeechInstantProportion`, `Duration`, `Instances`, `AmountAvg`, `ActiveInstances`,
  `CritActiveChance`, `BaseEffective`, `BaseMin`, `BaseMax`, `<Res>OnHit`, `OnHitRate`,
  `OnKill` and `Enemy<Res>Regen`. Mutates the pass cfg's `CriticalStrike` (crit, then non-crit,
  left `false`, as hit damage leaves it).
- **`offence.combine_leech`**, once, after `offence.combine_dps`. Writes `Offence` (the combined
  instant share, `AmountAvg`, `Duration`, `Instances`) and a new actor family `OffenceLeech`:
  `<Res>LeechAmountInstant`, `RateInstant`, `RateOverTime`, `AmountTotal`, `RateTotal`,
  `AmountPerHit`, `GainRate`, `GainPerHit`. Sets the skill flags `leechLife`, `leechES`,
  `leechMana`.

The combined gain on hit and on kill is already combine B's (`offence.combine_dps`, `:4963-5014`).

## 3. Schedule

Loop B per pass: hand buffs, crit, damage effects, hit damage, **leech**, average DPS. Then
combine DPS, **combine leech**, per-second costs, `AfterOffence`. Ids are note 0010 §3's,
`offence.leech|<actor>|<skill>|<hand>|<pass>|n` and `offence.combine_leech|…|-|…`. The line
points `offence.leech` (`:4621`) and `offence.combine_leech` (`:5135`) open them. No checkpoint or
pass boundary changes; nothing is reset between hands (note 0010 §3 rule 2).

## 4. Building blocks

`tc_core::calc::leech` is the pure block: `Resource` (PoB's `baseResourceList` order),
`LeechRange` (one type's leechable damage in one inner pass), `HandLeech` (a hand's amounts,
duration, instances and crit chance) with `effective` (`calcHandEffectiveLeech`), `pooled`,
`Wield` (how two hands' instances combine) and `Recovery` (the per-hit and per-second totals).
The stages reuse `Combine` (`combineStat`), `DamageTypeMap`, `lua::{min, max, pow}`, the offence
`Mods` queries and `OffenceCall::hit_averages` (hit damage's `totalHitAvg` and `totalCritAvg`).
Game constants (`LeechDmgCap`, `LeechBaseDuration`) and the enemy's leech resistance (from the
env's enemy level) are constructor inputs.

## 5. Order and coupling

- Per resource, amounts add over types in `dmgTypeList` order; each formula keeps PoB's operand
  order (`critChance * crit + (1 - critChance) * hit`, the three-way `m_max` folding left).
  Lua's `^` is `lua::pow`; `m_min`/`m_max` are `lua::min`/`max`.
- The pass stage reads hit damage's totals and per-type hits: it is coupled to `offence.hit_damage`.
  `offence.leech` captures no state, but `offence.average_dps` captures the state and the totals
  (`totalHitAvg`, `totalCritAvg`) right after the leech section, which reads nothing that section
  writes; the stage's injected run enters there.
- `<Res>RecoveryRateMod` is written by `calcs.defence`'s recovery and regeneration section, which
  the engine does not run yet and no PLAN task covered until M5-34 was added for it. Until it
  runs, the combination takes PoB's value from the actor's
  ModDB as `calcs.defence` computes it (`calcLib.mod(modDB, nil, "<Res>RecoveryRate")`, Life 1
  under `CannotRecoverLifeOutsideLeech`); once the stat exists it reads the stat.

## 6. Diagnostics

`offence.leech_conversion` (`Unsupported`): a `<Res>LeechBasedOn<Type>Damage` or
`<Res>LeechBasedOnElementalDamage` flag, where PoB copies the physical leech mods to the type
(`:582-607`). The sum then counts the type's own mods only. The `Condition:No<Res>LeechFrom<Type>Damage`
branch gives 0, as PoB does; its tag insertion (`:608-614`) is read only by that copy, so it is
not diagnosed. Reads of unmodelled perform variables report `perform.charges_misc_buffs` through
the offence query helper (note 0015 §5).

## 7. Tests

- **Unit:** the pure block: each roll and share formula bit for bit against PoB's expression,
  the zero, cap, crit-only and instant-only edges, every `Wield` mode; each stage's branches on a
  hand-built state.
- **Injected:** every `offence.average_dps` entry instance of the M3-15 slices and of the leech
  fixtures runs `offence.leech` on the captured state with the stage's outputs removed, and
  compares them with the same capture; every last pass runs average DPS, combine DPS and combine
  leech and compares the combined outputs with `offence.exit`. No slice file is added.
- **Fixtures:** four L4 fixtures under the mechanic `offence.leech`, each with the fixture it
  extends as control: `offence-leech-alternating-warrior-l50` (life and mana leech, faster life
  leech, increased life leech amount, instant mana leech, alternating hands),
  `offence-leech-double-warrior-l50` (life and energy shield leech, both hands hitting),
  `offence-leech-crit-bow-ranger-l50` (crits, slower mana leech) and
  `offence-leech-spell-sorceress-l50` (a spell's leech by damage type, mana leech recovering
  energy shield). Their keys join the end-to-end slice with M5-27, once the parser covers the
  leech lines.

## 8. Rejected

- Recomputing hit damage's totals in the leech stage: a second copy of coupled arithmetic. The
  totals stay in `OffenceCall`.
- A trait for "effective roll" shared with ailments: at the pin only leech calls it (rule of
  three).
