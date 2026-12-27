# 0023 · Skill reservation in the pool stage (M5-05)

- Status: proposed; implemented by M5-05.
- Task: PLAN M5-05; extends the pool stage of design note 0004 §6
- Requires: M3-07 (the skill mod list, design note 0014)
- Binding: ADR-0001 §4 and §5, design notes 0002, 0004, 0013 and 0014,
  `docs/standards/{architecture,rust}.md`

## 1. Behaviour reference (PoB @ 868135ae)

| What | Where |
|---|---|
| Each active skill's reservation per pool, the totals and the per-pool outputs | `Modules/CalcDefence.lua:176-360` (`doActorLifeManaSpiritReservation`), called after each pool evaluation in `calcs.defence` (`:999-1000`, `:1647-1650`) |
| What setup leaves for it: the active level (`spiritReservationFlat`, `cost`), a support's `ExtraSpirit` and `ReservationMultiplier`, the skill cfg, `skillData` from `SkillData` mods | `Modules/CalcActiveSkill.lua:702-716`, `:743-754`, `:765-777`, `:833-850`, `:936-942` |
| The stat-map mods it reads: `BloodMagicReserved`, `LifeReservePercentPerSpirit`, `ManaCostGainAsReservation`, `LifeCostGainAsReservation`, `MinionFreeSpiritCount`, `reservesInAllWeaponSets` | `Data/SkillStatMap.lua:198-206`, `:2541-2544`, `:2813-2815` |

Done is slice `M5-05`: the 20 reservation keys of slice `M1-19` exact on fixtures with
reserving skills, no diagnostic but the expected ones.

## 2. Where it runs

No stage is added: the reservation is coupled with the pools (it reads each pool's maximum and
sets `Low<pool>`, as one PoB function after the maxima), so `defence.pools` computes it where it
wrote the skill-less reservation (note 0004 §6). The schedule, `PerformStages` and
`checkpoint_map.toml` are unchanged.

**Setup records the inputs.** `setup.skills` already builds the skill cfg and the active level,
but drops them. Right after building each active skill (the default skill too) it records a
`ReservationInputs` for the skill in the state: the final skill cfg, the active level's
`spiritReservationFlat` and its `Mana` and `Life` costs, and the reservation keys of `skillData`
(`<pool>ReservationFlat`, `<pool>ReservationPercent`, `<Pool>ReservationFlatForced`,
`<Pool>ReservationPercentForced`, `SupportedByAutoexertion`), read from the `SkillData` values
of the skill mod list and then the actor's ModDb, the last value of a key winning and a missing
`value` clearing it, as PoB's extraction does at that point. A disabled skill keeps an empty
`skillData` (PoB returns before the extraction) but still reserves its level's spirit. When the
skill calc state of M3-16 lands, its cfg and `skillData` replace this record.

## 3. Arithmetic (`tc_core::calc::reservation`)

Per skill in `activeSkillList` order (the effects, then the default skill), when it has
`HasReservation` or `SupportedByAutoexertion` and not `ReservationBecomesCost`, or summons a
totem under `AncestralBond` (PoB's `activeInWeaponSet` holds for every skill of the player's own
list in the main env, so it is not checked):

1. bases per pool: `skillData` overrides, else the level's value, else 0; spirit adds the
   `ExtraSpirit` sum; a `<pool>CostGainAsReservation` flag with a level cost replaces spirit's
   or life's flat base with `<pool>CostBase` plus the cost; `BloodMagicReserved` moves mana's
   bases and forced values to life; `LifeReservePercentPerSpirit` above 0 moves spirit's bases,
   scaled by it, onto life's percentage. PoB moves the forced values inside `skillData` itself,
   and `calcs.defence` runs the function twice for the player (`:1000`, `:1650`): the second run
   finds no forced mana value and reserves life from the bases, while `LowLife` may stay set
   from the first. The engine evaluates once, so it reports a forced mana value under
   `BloodMagicReserved` instead;
2. `mult = floor(More(ReservationMultiplier), 4)`; per pool the `Reserved` more and increased
   sums, the efficiency increased sum (at least −100) and more;
3. a forced value replaces the result; else, when more is above 0, increased above −100 and the
   base times `mult` is not 0, `max(round(base·mult·(100+inc)/100·more/(1+eff/100)/effMore,
   d), 0)`, `d` 0 for flat and 2 for percent, evaluated left to right; else 0;
4. the flat and percentage sums per pool, in list order, and the percentage added to the
   uncancellable sum under `HasUncancellableReservation`, feed `pool::Reservation` as before.

The block is pure; `defence.pools` queries the skill mod list with the recorded cfg in PoB's
order and hands the sums over.

## 4. Reported, not modelled

| Mechanic | When (the skill reserves) |
|---|---|
| `defence.minion_reservation` | a `Companion:` or `Spectre:` skill, whose base is its minion's |
| `defence.multiple_reservation` | a `MultipleReservation` skill, or a totem under `AncestralBond`: the gem count |
| `defence.blasphemy_reservation` | an `IsBlasphemy` skill, per supported curse |
| `defence.blood_magic_forced_reservation` | a forced mana value meets `BloodMagicReserved` (§3) |
| `defence.mine_reservation` | a mine skill: its active mine count |
| `defence.reservation_data` | a reservation `skillData` key holds no number |
| `defence.reservation_cfg` | a reservation mod has a `SlotName` or `DistanceRamp` tag, which the recorded cfg does not carry |
| `defence.skill_reservation` | a skill without recorded inputs (no setup ran for it) |

The skill's mods named as the reservation reads (and the actor's, through the existing scan)
are scanned for unmodelled conditions, multipliers and outputs (`perform.charges_misc_buffs`)
and for feedback (`defence.pool_feedback`); a reservation read of a pool's maximum is not
feedback, since all three are written first. PoB's `actor.<pool>Efficiency` (Arcane Cloak's
`GetStat`) and the `<pool>ReservedBase` and `<pool>ReservedPercent` skill data are not written:
their readers stay reported (`tc_moddb`'s `SkillStateStat`). PoB scales a skill named Blood
Sacrament by its stage count; no skill has that name at the pin, so nothing is reported.

## 5. Tests

- Unit: the block (rounding per pool, the guards, forced values, Blood Magic, life per spirit,
  `floor(mult, 4)`) and the `skillData` reading (`crates/engine/src/skill_reservation.rs`).
- The stage on builds through `calculate` (`crates/engine/tests/reservation.rs`): level spirit,
  efficiency and less reservation, supports adding spirit and a multiplier, a disabled skill,
  life per spirit, `skillData` keys, several skills past the pool, the budget.
- Slice `M5-05` (`crates/crosscheck/tests/m1_slices.rs`): setup and the four perform stages on
  three fixtures with reserving skills, every reservation key exact against the golden and
  PoB's `defence.exit`; the only diagnostics are skill setup's for their supports, listed
  there. The fixtures whose skills reserve nothing (the tree-granted skills) lose their
  `defence.skill_reservation` diagnostic.
