# 0028 · Minions: the minion actor, its ModDB and skills, its perform steps (M5-15, M5-16)

- Status: proposed; implemented by M5-15 (`m5-15a` onwards) and M5-16 (`m5-16a` onwards),
  possibly after the bump to PoB 60e8e7c4b (release 0.28.1). Every citation is at 60e8e7c4b;
  §12 lists what changed from 868135ae.
- Task: PLAN M5-15, M5-16; consumed by M5-32 (minion Full DPS entries, design note 0030), M5-19
- Requires: M3-07 (skill mod lists), M3-16 (note 0015), M5-02 (note 0022), the offence stages
  of note 0010, which are actor-generic (the `-minion` injected slices of M3-24 pass)
- Binding: ADR-0001 §4 and §5, `docs/standards/{architecture,rust}.md`, design notes 0002 (§1:
  one `minion` actor), 0010, 0015, 0022, `docs/design/crosscheck.md` §5.1

## 1. Behaviour reference (PoB @ 60e8e7c4b)

| What | Where |
|---|---|
| A skill's minion: list, type (`skillMinion`), level, hostility, base damage, weapon data, item set, `minionUses` | `Modules/CalcActiveSkill.lua:986-1114` |
| Damage fixup on a minion skill's mod list; the minion skill's actor level | `CalcActiveSkill.lua:767-774`, `:869` |
| The minion's skills (`createMinionSkills`): its data's skill list plus `ExtraMinionSkill`, built with the parent skill's supports, stat sets by `resolveStatSetIndex`, main skill by `skillMinionSkill` | `CalcActiveSkill.lua:1200-1268`, `:143-151` |
| Per perform: each player skill a fresh mod list; each skill's minion a new ModDB and new skills; the main skill's minion is `env.minion`, its output `output.Minion` | `Modules/CalcPerform.lua:1433-1458` |
| `initMinionModDB`: level, life, energy shield, armour, evasion, accuracy or `CannotBeEvaded`, crit multiplier, resistances, data mods, extra skill mods, attributes from the player | `CalcPerform.lua:1278-1385` |
| Enemy modifiers: player, then minion, then enemy | `CalcPerform.lua:1487-1491` |
| Minion counts on the player: limits, `SummonedMinion`, `MinionPresenceCount`, `PersistentMinionTypes`, `PersistentUndeadMinionTypes` | `CalcPerform.lua:1507-1675` (counted inside the skill loop) |
| The player's attributes, then the minion's `MinionModifier` mods and keystones (a hostile minion: the player's `EnemyModifier` mods), then its attributes and conditions | `CalcPerform.lua:2121-2140`, `:1390-1396` |
| Buffs, auras, links and warcries reaching the minion (the main buff loop, minions' own skills from `:2888`); merged minion buffs added; slot and extra-aura buffs | `CalcPerform.lua:2295-2306`, `:2396-3100`, `:3433-3437`, `:3460-3461`, `:3485-3522` |
| Charges and misc for the minion | `CalcPerform.lua:3551-3552` |
| Defence, estimations, triggers and offence of the minion, after the player's | `CalcPerform.lua:3815-3822` |
| Data: `data.minions` with the spectres; monster tables | `Modules/Data.lua:1174-1190`, `Data/Minions.lua`, `Data/Spectres.lua`; `constants.json` |

## 2. Data

- **Minions.** Branch `datagen-minions-costs` (pushed, not merged, built at 868135ae) dumps
  `minions.<hash>.jsonl` and reads it as `tc_data::Minion` (every field PoB reads; a record
  with another field fails the read). It must be regenerated at 60e8e7c4b with the bump's data;
  a new field fails the read and so is caught. `GameData::minion(id)` is the lookup. The monster
  tables (`minionLevelTable`, `monsterAllyLifeTable`, `monsterLifeTable`, `monsterArmourTable`,
  `monsterEvasionTable`, `monsterDamageTable`, `monsterAllyDamageTable`, `monsterConstants`,
  `playerMinionIntrinsicStats`, `mapLevelLifeMult`, `misc.SpectreBeastDamageFixup`) are in
  `constants.json` and read through `Tables`.
- **Skills.** `minionList`, `minionUses`, `minionHasItemSet`, `minionSkillTypes` and the minion
  skills themselves (`MinionMeleeStep`, …) are in `skills.jsonl`.
- **Build model** (`tc-build`, additive): per gem `skill_minion`, `skill_minion_skill`,
  `skill_minion_item_set` and the stat-set lookup `skill_minion_skill_stat_set_index_lookup`;
  per build `spectre_list` and `beast_list`. Saved values only; the engine resolves them.

## 3. Ownership and lifetime

| PoB state | Built by | Home |
|---|---|---|
| `activeSkill.minion` (type, data, level, hostile, weapon data, uses, damage fixup) | setup, `buildActiveSkillModList` | `SkillCalc::minion: Option<MinionSpec>` (`minion.rs`), set by `setup.skills` |
| the minion's skills and main skill | each perform | `SkillState`s of actor `Minion`; `State::main_skill(Minion)` |
| the minion's ModDB, conditions, multipliers, output | each perform | actor `ActorRef::Minion` |

There is **one** minion actor, the main skill's (note 0002 §1, Q3). Other skills' minions are not
actors: PoB builds their skills each perform only for their buffs (from `:2888`)
and for the ally life pools, which feed the EHP estimations only (`:3678-3736`).

**`State::reset_minion(Option<&MinionSpec>)`**, called once per perform by
`perform.minion_skills`:

- `Some(spec)`: the minion gets fresh stores (the old ones stay orphaned and counted in the
  budget), links `parent` to the player and `enemy` to the enemy (the reverse when `hostile`),
  and every non-store field is reset: stats and hand tables, weapons (set from the spec),
  loadout, applied enemy modifiers, offence call and main skill; its old skills are dropped.
- `None` (the perform's main skill has no minion): the minion actor is **removed**, so the state
  holds no minion and nothing projects `actors.minion`.

On the Full DPS env, reused across rounds (note 0030 §2), this keeps one round's minion from
leaking into the next, and a round without a minion leaves none.

## 4. Stages

| Stage | Actor | Position | Does |
|---|---|---|---|
| `perform.minion_skills` | player | after `perform.keystones`, before the per-perform skill lists' users | `reset_minion` (§3); for the main skill's minion, its skills through the setup skill builder (the parent's supports, level by `levelRequirement`, stat set by `resolveStatSetIndex`, `damageEffectiveness` from `minionDamageEffectiveness`, flags `minion`, `minionSkill`, `haveMinion`), its main skill |
| `perform.minion_mod_db` | minion | right after | `initMinionModDB` (`:1278-1385`) |
| `perform.attributes` | player | existing | gains two steps before its attribute step: enemy modifiers for player, **then minion, then enemy** (`:1487-1491`), then the minion counts with Umbral Well and `OnlyMinion` (§4.1, child module `attributes/minion_counts.rs`) |
| `perform.minion_attributes` | minion | right after `perform.attributes` | `MinionModifier` mods of the main skill and keystones, or for a hostile minion copies of the player's `EnemyModifier` mods (`:2122-2138`), then **only** the attribute and condition step of `doActorAttribsConditions` (`:2139`), the function `perform.attributes` already runs, without its enemy modifiers, counts, warcry power or charms |
| `perform.buffs` | player | existing | also merges the minion's buffs and adds them to the minion (§5) |
| `perform.charges`, `perform.misc_buffs` | minion | after the player's | the existing stages |
| defence stages, `AfterDefence` | minion | after the player's offence | the existing stages and checkpoint on the minion |
| `triggers` | minion | then | note 0029 |
| offence stages, `AfterOffence` | minion | then | the offence stages with the minion's own pass list (note 0015 §4) |

### 4.1 Minion counts and Umbral Well (`attributes/minion_counts.rs`)

PoB writes these inside its loop over the player's skills (`CalcPerform.lua:1507-1675`), so the
module walks `activeSkillList` in order and, per skill with a minion that has a `limit`, writes
in this order:

1. the limit output, twice as PoB does (`:1579-1586`: the summed limit, then the floored limit
   with `ActiveMinionLimit`, each `max` with the previous value);
2. once per limit name, `Multiplier:SummonedMinion` and `Multiplier:MinionPresenceCount` on the
   player (`Combat` condition), and the name joins the seen list;
3. **Umbral Well** (`:1592-1620`), when the player has the `UmbralWell` flag and the skill's
   `UmbralWellBuffValue` (its mod list, the player main skill's cfg) is above 0:
   `DealNoDamage` on that skill's minion ModDB, which is the minion actor when the skill is the
   main skill (other skills' minions are not actors, §3, and nothing we output reads their
   flag); the skill's info message "Disabled by Umbral Well" (display only); then, by the gem's
   `variantId`, the INC mods on the player with value `buffValue × count` (`count` from
   `getActiveSkillCount`), PoB's source string and the `GlobalEffect` `Buff` tag: Warrior attack
   `Damage`, Sniper `ProjectileSpeed`, Cleric `EnergyShieldRecharge`, Arsonist `AreaOfEffect`,
   Storm Mage spell `Damage`, Frost Mage `EnergyShield`, Brute `EnemyHeavyStunBuildup`, Reaver
   `Speed`, `WarcrySpeed`, `TotemPlacementSpeed`, `ReloadSpeed`. The variant table is code, as
   in PoB; `variantId` joins the gem data if the dump lacks it.

Then, for every skill, the persistent and undead type counts and their multipliers. After the
loop, `OnlyMinion` is set on the player when exactly one limit name was seen (`:1673-1675`).
`SummonedMinion`, `MinionPresenceCount`, `PersistentMinionTypes`, `PersistentUndeadMinionTypes`
and `OnlyMinion` leave (or never join) `unmodelled.rs`.

**Instance keys.** `perform.*` minion invocations carry the **player's** main skill
(`perform.exit|minion|RaiseZombiePlayer|-|…`). Defence, `buildDefenceEstimations`, triggers and
offence of the minion carry the **minion's** main skill
(`defence.entry|minion|MinionMeleeStep|-|…`, `triggers.entry|minion|MinionMeleeStep|-|…`,
`offence.entry|minion|MinionMeleeStep|-|…`), as the trace keys a call by the skill it was passed,
else its actor's main skill.

**Minion skill lists.** Minion skills get **no** per-perform mod list (note 0030 §4): they are
rebuilt each perform by `perform.minion_skills`, and their mod list is the one the builder makes.
The setup skill builder becomes callable from a perform stage for any actor (it already takes the
actor's ModDB as the parent); it gains no minion-only branch beyond PoB's (`:767-774`, `:869`,
supports' `ignoreMinionTypes`).

## 5. Buffs to the minion (M5-16)

`perform.buffs` (note 0022) gains the minion target: for each `Buff`, `Guard`, `Aura`, `Link`,
`Warcry` and extra aura, the minion branch of PoB (`applyMinions`, `applyAllies`,
`BuffAppliesToAllies`, `HiddenMonster`, `AurasAffectEnemies` for a hostile minion), scaled with
the minion's `BuffEffectOnSelf`/`AuraEffectOnSelf`, merged into `minionBuffs` by name with the
existing `mergeBuff`, the `AffectedBy<name>` conditions set on the minion, and the merged lists
added to the minion's ModDB at `:3433-3437`, after the player's. The minion's own skills' buffs
(from `:2888`) run in the same loop over the minion's skills. Order caveat as note 0022 §3: the
merged buffs are added in first-appearance order.

## 6. Output

The minion's `StatStore` projects as golden's `actors.minion.output` (crosscheck.md §5.1); the
player's `/Minion` stays absent. `Calculation::minion_output()`; the `l4-oracle` answer gains a
`minion` member (`null` without a minion), and the judge compares it for slices whose `actors`
list `minion` (`crates/judge/src/l4.rs:448`, a protected path). `tc-wasm` returns it beside the
player output; the stats sidebar shows nothing new until a UI task asks.

## 7. Diagnostics (`Unsupported`)

| Mechanic | When |
|---|---|
| `minion.spectre`, `minion.companion` | a Spectre or Companion skill, until a fixture covers the build's lists |
| `minion.item_set` | `minionHasItemSet` |
| `minion.player_weapon` | `minionUseBowAndQuiver`, The Iron Mass, or `minionUses` |
| `minion.talisman` | `env.talismanModList` |
| `minion.other_minion_buffs` | another skill's minion has a skill with a `GlobalEffect` buff |
| `minion.curses` | a minion skill curses (`minionCurses`, `:2300`, `:3237`) |
| `minion.ally_life_pool` | `TakenFromSpectresBeforeYou` or a companion redirect (`:3715-3736`; owner M5-07) |

Lifted: `offence.minion_data`, `skills.minion_buff_name`, `skills.minion_list`,
`defence.minion_reservation` once the reservation stage reads the spec. Each change joins
`MECHANIC_MESSAGES`.

## 8. Checkpoint map

Rows `defence.exit|minion` → `AfterDefence|minion`, `offence.exit|minion` →
`AfterOffence|minion`, `perform.exit|minion` → the minion's last perform step, all `reliable`.

## 9. Tests

- **Unit:** `MinionSpec` (level rules and clamp, damage with and without attack time, spread
  floors, hostile tables); `initMinionModDB` mods in PoB's order; `reset_minion(Some)` leaves no
  store or field of the previous minion reachable; `reset_minion(None)` removes the actor; minion
  skills' levels, stat sets and flags; a minion skill's mod list after a second perform holds no
  mod of the first.
- **Stage:** enemy modifiers in the order player, minion, enemy; the minion counts before the
  player's attribute step; `perform.minion_attributes` applies no enemy modifier; the counts'
  writes in PoB's order (limit, multipliers, Umbral Well per skill); each Umbral Well variant;
  `OnlyMinion` with one and two limit names.
- **Production:** every key of `actors.minion` on `pass-minion-enemy-witch-l50` and the new
  fixtures, omission sensitive; the player's minion counts; no `actors.minion` on a build whose
  main skill has no minion.
- **Schedule:** our minion instances equal PoB's on `pass-minion-enemy-witch-l50`, skill fields
  included.
- **Crosscheck:** slices `M5-15` (actor `minion`: life, defences, resistances, attributes) and
  `M5-16` (actor `minion`: hit, speed, crit, DPS, ailments) in oracle and parser modes.

## 10. Rejected

- A minion actor per minion skill: PoB's trace and output hold one; others only need their buffs.
- Building minion skills in setup: PoB rebuilds them each perform.
- Running the whole `perform.attributes` stage on the minion: it would apply enemy modifiers and
  the player-only steps a second time.
- A separate minion offence family: the offence families are per actor already.

## 11. Branches

Each at most 1,000 changed lines, on `main` after the pin bump (or on the bump's catch-up stack
while it drains).

| Branch | Content | After | Fixtures and tests |
|---|---|---|---|
| `datagen-minions-costs` (exists) | the minion data | the bump | regenerate at 60e8e7c4b, then merge (protected `data/`) |
| `m5-15a-minion-model` | `tc-build` fields of §2; `GameData::minion`; monster table accessors | `datagen-minions-costs` | build round trips |
| `m5-15b-minion-spec` | `MinionSpec` in `setup.skills`, damage fixup, actor level | `m5-15a` | units of §9 |
| `m5-15c-minion-actor` | `reset_minion`, `perform.minion_skills`, the builder callable per actor | `m5-15b` | skill-list test on `pass-minion-enemy-witch-l50`; reset tests |
| `m5-15d-minion-mod-db` | `perform.minion_mod_db`, enemy-modifier order, `attributes/minion_counts.rs` with Umbral Well and `OnlyMinion` (§4.1), `unmodelled` update | `m5-15c` | minion life and resistances against the golden; Umbral Well and `OnlyMinion` fixtures below; units for write order and each variant |
| `m5-16a-minion-perform` | `perform.minion_attributes`, minion charges and misc; §5 buffs | `m5-15d` | buff-to-minion fixture |
| `m5-16b-minion-passes` | minion defence, `triggers` and offence in the pipeline; checkpoint rows; lifts | `m5-16a` | instance test; production test |
| `m5-16c-minion-output` | `Calculation::minion_output`, `l4-oracle` answer, judge (protected), wasm | `m5-16b` | judge unit; answer schema |
| `m5-16d-minion-slices` | fixtures, slices `M5-15`, `M5-16` | `m5-16c` | — |

The minion's `triggers` invocation is wired by whichever of `m5-16b` and `m5-17a` (note 0029)
lands second.

New fixtures (M5-27, control variants generated): `minion-zombie-l20-witch-l50` (level from the
gem), `minion-zombie-supported-witch-l50` (a minion damage support), `minion-skeleton-aura-witch-l50`
(an aura affecting the minion), `minion-player-str-witch-l90` (`StrengthAddedToMinions` from an
ascendancy), `minion-two-skills-witch-l50` (a second minion skill: `minion.other_minion_buffs`
stays silent without buffs; two limit names, so no `OnlyMinion`), `minion-undead-types-witch-l50`
(two persistent undead minion skills: `PersistentUndeadMinionTypes`),
`minion-umbral-well-skeletons-witch-l50` (Umbral Well, main skill a Skeletal Warrior skill with a
Skeletal Sniper skill beside it: `DealNoDamage` on the minion actor and both INC buffs on the
player), `minion-umbral-well-spell-main-witch-l50` (Umbral Well with Storm Mage skeletons, main
skill a player spell: the spell `Damage` buff reaches it). `minion-zombie-l20-witch-l50` (one limit
name) covers `OnlyMinion`.

## 12. Changes from 868135ae

- `PersistentUndeadMinionTypes` is new beside `PersistentMinionTypes` (`CalcPerform.lua:1626-1637`).
- `UsedMinionSkillRecently` now needs a minion skill **with** a duration (`CalcPerform.lua:587`);
  the conditions stage changes in the bump's catch-up, not here.
- Minion skills pick their stat set through `resolveStatSetIndex` (an invalid saved index falls
  back to 1), and only the current mode's stat set is created (`CalcActiveSkill.lua:1229-1233`).
- The companion life pool is limited to loyalty-redirect companions (`CalcPerform.lua:3724-3736`);
  it stays `minion.ally_life_pool`.
- Minion creation, `initMinionModDB` and the minion's perform order are otherwise unchanged.
