# 0027 · Skill damage over time and the combined DPS (M5-14)

- Status: proposed; implemented by M5-14 (`m5-14a` onwards).
- Task: PLAN M5-14
- Requires: the offence stages of note 0010, the ailment stages of note 0024 (M5-10)
- Binding: ADR-0001 §4 and §5, `docs/standards/{architecture,rust}.md`, design notes 0002, 0010
  (§3) and 0024

## 1. Behaviour reference (PoB @ 868135ae, `Modules/CalcOffence.lua`)

| What | Where |
|---|---|
| `canDealDamageOverTime`, `canDeal` | `:2576-2581` |
| Decay, burning ground dropped while moving | `:6334-6406` |
| The skill dot cfg, `dotTakenCfg`, `preDotFunc` | `:6408-6445` |
| Each damage type's DoT: base, enemy multiplier, scaling, aura effect, `TotalDotInstance` | `:6447-6513` |
| `TotalDot`: stacking, ground and Corrupting Blood variants | `:6515-6567` |
| The combined DPS: `CombinedDPS`, `CombinedAvg`, `WithDotDPS`, `With<Ailment>DPS` | `:6650-6675` |
| `TotalDotDPS` with the DoT cap, culling and reservation DPS | `:6802-6819` |
| `DotDpsCap`, `EnemyPhysicalDamageReductionCap` | `Data/Misc.lua` through `constants.json` |

Done means: `TotalDot`, `TotalDotInstance`, `TotalDotCalcSection`, `<Type>Dot`, `<Type>DotEffMult`,
`TotalDotDPS`, `CombinedDPS`, `CombinedAvg`, `WithDotDPS`, `WithBleedDPS`, `WithPoisonDPS`,
`WithIgniteDPS`, `CullingDPS` and `ReservationDPS` match, bit for bit, on the trace.v2 fixtures
whose hit damage and ailments already match (slice `M5-14`, §6).

## 2. Stages and families

| # | Stage | Runs | Writes | State it mutates |
|---|---|---|---|---|
| 1 | `offence.skill_dot` | once | `OffenceDot` | skill flag `dot` |
| 2 | `offence.combined_dps` | once | `CombinedDps` | none |

`OffenceDot` is a new actor family: `<Type>Dot`, `<Type>DotEffMult`, `TotalDotInstance`,
`TotalDot`, `TotalDotCalcSection`, `CorruptingBloodDPS` and `DecayDPS`, which stays unwritten
while decay is reported (§5). `CombinedDps` gains `CombinedAvg`,
`WithDotDPS`, `With<Ailment>DPS`, `TotalDotDPS`, `CullingDPS`, `ReservationDPS` and the flag
`showTotalDotDPS`.

**The dot cfg** is PoB's table, not a copy of the skill cfg: the skill cfg's name, part, types,
summon name and slot, with no distance and no conditions; `Dot` over the skill cfg's flags, less
`Area`, `Projectile`, `Spell`, `Attack` and `Hit` unless `skillData.dotIs<Flag>` keeps them; the
skill cfg's keywords less `Hit`. Each type adds its DoT keyword (`dotTypeCfg`); the enemy's damage
taken is queried without `Spell` when `dotIsSpell` set it (`dotTakenCfg`).

**A type's DoT** is calculated when the skill can deal damage over time and the type, and
`skillData.<Type>Dot` is above 0. Its enemy multiplier, in effective mode, is the physical damage
reduction (`max(0, min(sum, cap))`) or `EnemyResist` with the type cfg, times the damage taken
over time with the taken cfg; the elemental names are a second sum and product, as PoB queries
them. Its total is `base × (1 + inc/100) × more × (1 + mult/100) × aura × effective`, in that
order, where `mult` is the `DotMultiplier` override or the two `BASE` sums, and `aura` is
`AuraEffect` with the type cfg times `Magnitude` with the skill cfg for an `Aura` that is not
`RemoteMined`. `TotalDotInstance` adds each total and caps at `DotDpsCap` after each type.
`preDotFunc` is run by PoB, but no skill at the pin defines one, and nothing else writes
`<Type>Dot`, so PoB's branch for a type that already has a value is never taken.

**The combination** reads the flags and stats the ailment stages write (M5-10 to M5-12) by
`DamagingAilment`. `TotalDotDPS` sums, in PoB's order (`:6802-6810`) and with `or 0` for each
missing value, `TotalDot`, `TotalPoisonDPS` or `PoisonDPS`, `CausticGroundDPS`, `TotalIgniteDPS`
or `IgniteDPS`, `BurningGroundDPS`, `TotalBleedDPS` or `BleedDPS`, `CorruptingBloodDPS` and
`DecayDPS`, then caps it. A missing `TotalDPS`, `AverageDamage`,
`CullMultiplier`, `ReservationDpsMultiplier` or ailment stat whose flag is set is PoB's Lua error,
`CalcError::NotANumber`.

## 3. Schedule

`offence.skill_dot` runs after `offence.combine_ailments` and before `offence.per_second_costs`;
`offence.combined_dps` runs after `offence.per_second_costs`, before `AfterOffence`: PoB's order.
Neither reads what the per-second costs write, so the split costs nothing and keeps each stage's
line range contiguous for its M5-27 line points. A disabled skill runs neither (`push_disabled`).

## 4. Shared blocks

`EnemyResist` (`stages/offence/resist.rs`), `Mods`, `Tables::constant`, `skill_type`/`has_type`
and `lua::{min, max}`. No new pure block: the arithmetic is one product per type and one sum,
each owned by its stage in PoB's evaluation order.

## 5. Unsupported until their task

| Mechanic | Reported when | Owner |
|---|---|---|
| `offence.decay` | `skillData.decay`, or `skillData.<Type>DotIfDecay` for a type the skill deals | a follow-up task |
| `offence.drops_burning_ground` | the player's `DropsBurningGround` is above 0 and the skill can deal fire over time | a follow-up task |
| `offence.skill_dot_variant` | a `DotCanStack`, `DotCanStackAsTotems`, `dotIsBurningGround`, `dotIsCausticGround` or `dotIsHeraldOfAsh` flag | none at the pin |

No source at the pin produces the last five flags (neither the skill data nor the parser), so
reporting them costs one query each and implementing them would be untested code. Caustic ground
from poison is written by M5-12's poison stage and summed here. Impale's DPS is not added:
PoB resets `ImpaleChance` and `ImpaleChanceOnCrit` to 0 at `:5333` and nothing raises them, so
`skillFlags.impale` is never set. `CombinedAvgToMonsterLife` needs `monsterExplode`, already
reported as `offence.corpse_explosion`. Parry and self-hit keys are not DPS and stay out.

## 6. Tests

- Unit (`stages/offence/skill_dot/tests.rs`, `combined_dps/tests.rs`): the dot cfg's flags and
  keywords; each type's product on hand-checked values with and without effective mode; the
  physical reduction cap; the aura factor; the DoT cap; Corrupting Blood; each diagnostic;
  `showAverage` with a stacking and a non-stacking ailment; culling and reservation.
- Production (`crates/engine/tests/offence_dot.rs`): every key of §1 on the 48 trace.v2
  fixtures against its golden, both where PoB writes it and where it does not.
- Crosscheck: slice `M5-14`, the keys of §1 PoB writes on every listed fixture, in parser mode
  like M5-10.
