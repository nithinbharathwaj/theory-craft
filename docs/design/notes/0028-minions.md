# 0028 · Minions: the minion actor, its ModDB and skills, its perform, defence and offence (M5-15, M5-16)

- Status: proposed (revised after review, 2026-12-30); implemented by M5-15 (`m5-15a`
  onwards) and M5-16 (`m5-16a` onwards), after the bump to PoB 60e8e7c4b (release 0.28.1).
  Every citation is at 60e8e7c4b; §12 lists what changed from 868135ae.
- Task: PLAN M5-15, M5-16; consumed by M5-32 (minion Full DPS entries, design note 0030), M5-19
- Requires: M3-07 (skill mod lists), M3-16 (note 0015), M5-02 (note 0022), M5-06 to M5-08 (the
  defence and estimation stages, notes 0031 to 0033), M5-33 (the party, note 0036), M5-32's pass
  construct (note 0030 §5.1), the offence stages of note 0010, which are actor-generic (the
  `-minion` injected slices of M3-24 pass)
- Binding: ADR-0001 §4 and §5, `docs/standards/{architecture,rust}.md`, design notes 0002 (§1:
  one `minion` actor), 0010, 0015, 0022, 0030, 0036, `docs/design/crosscheck.md` §5.1

## 1. Behaviour reference (PoB @ 60e8e7c4b)

| What | Where |
|---|---|
| A skill's minion: list, type (`skillMinion`), level, hostility, base damage, weapon data, item set, `minionUses` | `Modules/CalcActiveSkill.lua:986-1114` |
| Damage fixup on a minion skill's mod list; the minion skill's actor level | `CalcActiveSkill.lua:767-774`, `:869` |
| The minion's skills (`createMinionSkills`): its data's skill list plus `ExtraMinionSkill`, built with the parent skill's supports, stat sets by `resolveStatSetIndex`, main skill by `skillMinionSkill` | `CalcActiveSkill.lua:1200-1268`, `:143-151` |
| Per perform: each player skill a fresh mod list; each skill's minion a new ModDB and new skills; the main skill's minion is `env.minion`, its output `output.Minion` | `Modules/CalcPerform.lua:1433-1458` |
| `initMinionModDB`: level, life, energy shield, armour, evasion, accuracy or `CannotBeEvaded`, crit multiplier, resistances, data mods, extra skill mods, attributes from the player | `CalcPerform.lua:1278-1385` |
| Enemy modifiers: player, then minion, then enemy | `CalcPerform.lua:1487-1491` |
| Minion counts on the player: limits, `SummonedMinion`, `MinionPresenceCount`, Umbral Well, `PersistentMinionTypes`, `PersistentUndeadMinionTypes`, `OnlyMinion` | `CalcPerform.lua:1507-1675` (inside the skill loop) |
| The player's attributes, then the minion's `MinionModifier` mods and keystones (a hostile minion: the player's `EnemyModifier` mods), then its attributes and conditions | `CalcPerform.lua:2121-2140`, `:1390-1396` |
| Player skills' buffs, warcries, auras and links reaching the minion | `CalcPerform.lua:2426-2436`, `:2522-2540`, `:2597-2606`, `:2805-2852` |
| The minion skills' buffs, auras, curses and debuffs (every skill's minion), with the allies' aura reads | `CalcPerform.lua:2888-3100` |
| The allies' (party) other effects, auras, Vaal auras and warcries reaching the minion; allies' extra auras | `CalcPerform.lua:3101-3205`, `:3512-3522` |
| Merged buffs: `MinionModifier` of the player's buffs, `minionBuffs` added; slot and extra-aura buffs | `CalcPerform.lua:3424-3437`, `:3461`, `:3485-3522` |
| Charges and misc for the minion, after the player's (`YourFortifyEqualToParent`) | `CalcPerform.lua:3548-3552`, `:803` |
| Defence, estimations (not with `skipEHP`), triggers and offence of the minion, after the player's | `CalcPerform.lua:3815-3822` |
| Parent reads in the minion's defence: block, maximum block, allied energy shield (soul link) | `Modules/CalcDefence.lua:1039-1058`, `:3264-3273` |
| Data: `data.minions` with the spectres; monster tables | `Modules/Data.lua:1174-1190`, `Data/Minions.lua`, `Data/Spectres.lua`; `constants.json` |

**State of the code (2026-12-30, `main` and the queued M5 lanes).** `ActorRef::Minion` exists
(`ids.rs`) and the testkit links it to the player as `Parent`; the offence stages already resolve
parent reads for it (`offence/crit.rs` `parent`). `data/` carries `minions.*.jsonl` and
`GameData::minion(id)`; the monster tables are in `constants.json` and read through `Tables`.
`tc-build` has no minion fields. Setup creates no minion and reports
`skills.minion_buff_name`; offence reports `offence.minion_data`; reservation
`defence.minion_reservation`; `perform.buffs` reports `party.minion` when an ally's buff would
reach the main skill's minion; `defence.block` reports `defence.ally_block`; `defence.ehp_pools`
writes `AlliedEnergyShield = 0` and reports `party` for a party soul link. The perform and defence
stages take their actor from the invocation (`perform/db.rs` `Db::of`), but
`PerformStages::push` pushes them for the player only, with the defence estimations inside.

## 2. Data

- **Minions** (`data/`, merged): regenerated at 60e8e7c4b with the bump's data; a new field
  fails the read and so is caught.
- **Skills.** `minionList`, `minionUses`, `minionHasItemSet`, `minionSkillTypes` and the minion
  skills themselves (`MinionMeleeStep`, …) are in `skills.jsonl`.
- **Build model** (`tc-build`, additive), saved values only; the engine resolves them:
  - per gem `skill_minion`, `skill_minion_skill`, `skill_minion_item_set`, and the stat-set
    lookup `skill_minion_skill_stat_set_index_lookup`, keyed by the gem's **granted effect id,
    then by minion skill index** (the `MinionSkillIndexLookup` children, `Classes/SkillsTab.lua:392-402`;
    read for the active effect's granted effect at `Modules/CalcActiveSkill.lua:1221`);
  - per build `spectre_list` and `beast_list`: every saved `Spectre` and `BeastCompanion` id.
    PoB keeps only ids present in `data.minions` (`Modules/Build.lua:1155-1162`); `tc-build` keeps
    the saved ids and `m5-15c` applies that filter against `GameData::minion`;
  - the `*Calcs` attributes (`skillMinionCalcs`, `skillMinionItemSetCalcs`,
    `skillMinionSkillCalcs`, `MinionSkillIndexLookupCalcs`, `SkillsTab.lua:377-387`, `:398-402`)
    serve only PoB's Calcs tab (`env.mode == "CALCS"`), which the engine does not model; they are
    not read.
  `tc-build` has no build-XML writer, so its tests read XML that PoB saved back into the model.

## 3. Ownership and lifetime

| PoB state | Built by | Home |
|---|---|---|
| `activeSkill.minion` (type, data, level, hostile, weapon data, uses, damage fixup) | setup, `buildActiveSkillModList` | `ActiveSkill::minion: Option<MinionSpec>` (`minion.rs`), set by `setup.skills`; `m5-15d` reads the main skill's from `State::effects()` (its `EffectState::skill`) |
| the minion's skills and main skill | each perform | `SkillState`s of actor `Minion`; `State::main_skill(Minion)` |
| the minion's ModDB, conditions, multipliers, output | each perform | actor `ActorRef::Minion` |

There is **one** minion actor, the main skill's (note 0002 §1, Q3). Other skills' minions are not
actors: PoB builds their skills each perform only for their buffs (from `:2888`) and for the
ally life pools, which feed the EHP estimations only (`:3678-3736`).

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

## 4. Stages and schedule

| Stage | Actor | Position | Does |
|---|---|---|---|
| `perform.minion_skills` | player | after `perform.keystones` (and after `perform.skill_lists`, note 0030 §4) | `reset_minion` (§3); for the main skill's minion, its skills through the setup skill builder (the parent's supports, level by `levelRequirement`, stat set by `resolveStatSetIndex`, `damageEffectiveness` from `minionDamageEffectiveness`, flags `minion`, `minionSkill`, `haveMinion`), its main skill, the parent skill's `skillPartName` |
| `perform.minion_mod_db` | minion | right after | `initMinionModDB` (`:1278-1385`) |
| `perform.attributes` | player | existing | gains two steps before its attribute step: enemy modifiers for player, **then minion, then enemy** (`:1487-1491`), then the minion counts with Umbral Well and `OnlyMinion` (§4.1, `attributes/minion_counts.rs`) |
| `perform.minion_attributes` | minion | right after `perform.attributes` | `MinionModifier` mods of the main skill and keystones, or for a hostile minion copies of the player's `EnemyModifier` mods (`:2122-2138`), then **only** the attribute and condition step of `doActorAttribsConditions` (`:2139`), without enemy modifiers, counts, warcry power or charms |
| `perform.buffs` | player | existing | the minion targets of §5 |
| `perform.charges`, `perform.misc_buffs` | minion | after the player's | the existing stages; `misc_buffs` reads `YourFortifyEqualToParent` as the parent's `FortificationStacks` (`:803`) |
| defence stages, `AfterDefence` | minion | after the player's offence | the defence slice (§4.2) on the minion |
| estimation stages, `AfterDefenceEstimations` | minion | then, unless `skip_ehp` | the estimation slice on the minion |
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
and `OnlyMinion` leave `unmodelled.rs`.

### 4.2 The defence slice and the minion's tail (decision)

PoB runs `calcs.defence` and `calcs.buildDefenceEstimations` on any actor. Our stages already
take the actor from the invocation, so the minion reuses them unchanged; only the push changes:

- `PerformStages` gains `defence(): DefenceStages` (every `defence.*` stage of its `in_order`,
  which are contiguous after the merge of the perform lanes: armour items, pools, resistances,
  block, base defences, hit avoidance, mitigation, speed, in that order) and
  `estimations(): EstimationStages` (note 0033). Each has `push(schedule, scope, budget)`.
  `PerformStages::push` becomes the perform stages, then `defence().push` and `AfterDefence` for
  the player, then, unless `skip_ehp`, `estimations().push` and `AfterDefenceEstimations`. The
  player's schedule does not change.
- `PerformCall` (note 0030 §5.1) appends, after the player's offence and only when the state holds
  a minion after the perform group: the minion's defence slice and `AfterDefence`, its
  estimations unless `skip_ehp`, its triggers (note 0029), its offence and `AfterOffence`. The
  root reads the minion's main skill and pass list from the typed state the perform group left
  (the two-phase rule of note 0015 §4).
- `perform.pools` on the minion also runs the reservation step (`CalcDefence.lua:1028-1031`):
  the reservation stage reads the minion's skills; Spectre and Companion reservation stays
  `defence.minion_reservation`.

**Instance keys.** `perform.*` minion invocations carry the **player's** main skill
(`perform.exit|minion|RaiseZombiePlayer|-|…`). Defence, estimations, triggers and offence of the
minion carry the **minion's** main skill (`defence.entry|minion|MinionMeleeStep|-|…`), as the
trace keys a call by the skill it was passed, else its actor's main skill.

**Minion skill lists.** Minion skills get **no** per-perform mod list (note 0030 §4): they are
rebuilt each perform by `perform.minion_skills`. The setup skill builder becomes callable from a
perform stage for any actor (it already takes the actor's ModDB as the parent); it gains no
minion-only branch beyond PoB's (`:767-774`, `:869`, supports' `ignoreMinionTypes`).

### 4.3 Parent and party reads in the minion's defence (soul link, block)

`CalcDefence.lua:3264-3273`, in `defence.ehp_pools`, for any actor:

| Sum on the actor | Actor | `AlliedEnergyShield` |
|---|---|---|
| `TakenFromParentESBeforeYou` ≠ 0 | minion | the player's `EnergyShieldRecoveryCap` (the player's defence ran first in this perform), else 0 |
| `TakenFromParentESBeforeYou` ≠ 0 | player | PoB indexes a nil parent and the build fails: `Unsupported { "defence.soul_link_parent" }` |
| else `TakenFromPartyMemberESBeforeYou` ≠ 0 | player | `party::member_number(ctx, "EnergyShieldRecoveryCap")` from `state.party()` (note 0036), else 0; lifts that `party` report |
| else `TakenFromPartyMemberESBeforeYou` ≠ 0 | minion | PoB indexes the minion's nil `partyMembers`: `Unsupported { "defence.soul_link_party_minion" }` |

`SoulLinkMitigation` is the non-zero sum as today; the hit pools and hits to die already read
the pair (`defender.rs` `ALLIES`). Block (`:1039-1058`): on the minion,
`MaximumBlockAttackChanceIsEqualToParent` and `BlockAttackChanceIsEqualToParent` read the
player's `BlockChanceMax` and `BlockChance`; the `PartyMember` pair reads the party member's
output on the player; the parent pair on the player and the party pair on the minion keep
`defence.ally_block`. The party member reads are the ones note 0036 §4 left to the defence lane.
Spectre and companion ally life pools (`:3715-3736`) stay `minion.ally_life_pool`.

## 5. Buffs to the minion (M5-16)

`perform.buffs` (note 0022) gains the minion as a target, in PoB's loop order, with the existing
`mergeBuff` into a `minionBuffs` table by name and the `AffectedBy<name>` conditions set on the
minion:

1. **Player skills' buffs** (`:2426-2436`: the minion is not hostile and the buff has
   `applyMinions`, or `applyAllies`, or `remnantsAffectAllies` while the minion can receive
   remnant buffs (`canReceiveRemnantBuffs`, `:66-69`: not hostile and not `HiddenMonster` or
   `CanReceiveRemnantBuffs`), or the skill has `BuffAppliesToAllies` and the minion is not
   `HiddenMonster`; scaled with the skill's `BuffEffect` and the minion's
   `BuffEffectOnSelf`), **warcries** (`:2522-2540`), **auras** (`:2597-2606`: not hostile or
   `AurasAffectEnemies`, not `HiddenMonster`; the minion's `BuffEffectOnSelf`/`AuraEffectOnSelf`),
   **links** (`:2805-2852`: `linksApplyToMinions`; `LinkEffectOnSelf`).
2. **Minion skills' buffs** (`:2888-3100`), for the skills of every skill's minion in
   `activeSkillList` order. A minion skill takes the parent skill's supports
   (`CalcActiveSkill.lua:1243`), so its buff list holds its own `GlobalEffect` stats and those of
   every support that supports it. The branches are gated differently:
   - `Buff`, `Aura` and `Curse` (`:2895`, `:2937`, `:3038`) need `skillData.enable`, which only
     the Spectre and Companion config options set (`Modules/ConfigOptions.lua:479-582`). Spectre
     and Companion builds report `minion.spectre`/`minion.companion` (§7), so no supported build
     reaches these branches, the `:2958` and `:2976` reads inside them included. They are not
     built.
   - `Debuff` and `AuraDebuff` (`:3049-3095`) have no `enable` gate and are reachable: for
     example Blinding Potency (`blind_effect_+%`, `Data/Skills/sup_dex.lua:511`, a `BlindEffect`
     INC with a `GlobalEffect` `Debuff` tag, `Data/SkillStatMap.lua:711`) supporting Raise
     Zombie's minion skills. For the main skill's minion they are built: the stack count, the
     effect (`DebuffEffect`, or for an aura debuff `AuraEffect`/`BuffEffect`/`DebuffEffect` and
     `SelfAurasOnlyAffectYou`), the `:3073` read, `AffectedBy<name>` on the enemy and the minion,
     the `<name>Stack` multiplier, merged into the debuffs, in effective mode only.
   - Only the main skill's minion is an actor. PoB also builds every other skill's minion's
     skills (`:1435-1439`), on an empty actor ModDB; those are not built here.
     `minion.other_minion_buffs` (§7) is reported when another skill's minion has a minion skill
     whose buff list would not be empty: the skill's own `GlobalEffect` stats plus those of each
     parent support whose skill-type rules (`requireSkillTypes`, `excludeSkillTypes`,
     `ignoreMinionTypes`) admit the minion skill. Over-reporting is allowed; missing one is not.
3. **Allies' buffs** (party, note 0036) reaching the minion (`:3101-3205`, `:3512-3522`): other
   effects (remnant rule), auras and Vaal auras, warcries, extra auras, each unless the minion is
   `HiddenMonster` or already `AffectedBy<name>`. Allies' links do not reach the minion. This
   lifts `party.minion`.
4. **Apply** (`:3424-3437`, `:3461`, `:3485-3522`): each merged player buff list also adds its
   `MinionModifier` mods to the minion (the main skill's cfg), then the `minionBuffs` lists are
   added to the minion's ModDB, then slot minion buffs and extra auras, scaled by the minion's
   self effect. Order caveat as note 0022 §3: merged buffs are added in first-appearance order.

**The allies' aura reads** (`allyBuffs`, the party's `Aura` group). The existing
`buffs/allies.rs` helpers take the target actor:

| Line | Buff | Target | Applies when |
|---|---|---|---|
| `:2583` | player aura | player | `AlliesAurasCannotAffectSelf`, or no ally aura of the name, or `ally.effect / 100 <= mult` (exists, note 0036) |
| `:2601` | player aura | minion | no ally aura of the name, or `ally.effect / 100 <= mult` (no flag test) |
| `:2958` | minion-skill aura | player | outer gate: not `AlliesAurasCannotAffectSelf` and not `AffectedBy<name>`; then the `:2601` test |
| `:2976` | minion-skill aura | minion | outer gate: not `HiddenMonster`, minion not `AffectedBy<name>`, and the caster is another minion or the skill lacks `auraCannotAffectSelf`; then the `:2601` test |
| `:3073` | minion-skill aura debuff | enemy | its effect is 0 when the ally's `AuraDebuff` of the name has `effect / 100 > mult` (as `:2690`) |

An ally effect that is not a number reports `party.unreadable`, as today. **Reachability at
60e8e7c4b:** rows `:2958` and `:2976` sit in the `enable`-gated `Aura` branch and are not built
(above). Row `:3073` is built with the debuff branch and covered by a stage test with hand-built
party data. A data test enumerates every `GlobalEffect` stat a minion skill can get (its own
stats, `ExtraMinionSkill` targets, and every support whose skill-type rules can admit a minion
skill) and fails unless each is a `Debuff` or `AuraDebuff`, or is gated by `enable`, whose only
sources are the Spectre and Companion options (checked against the config option dump). Rows
`:2583` and `:2601`, step 3 and the debuff branch get fixtures (§11).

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
| `minion.curses` | the minion has `ExtraCurse` (`minionCurses`, `:3237`); a minion skill's curse needs `enable` (above) |
| `minion.skill_debuffs` | only if `m5-16e` finds no debuff-granting support whose fixture differs in PoB: then the debuff branch is not shipped and a minion skill with a `Debuff`/`AuraDebuff` buff reports this |
| `minion.level` | a `minionLevelIsPlayerLevel` cap or `minionLevel` that is not a number, or a fractional level: PoB indexes the monster tables with it and fails; no minion is created |
| `minion.ally_life_pool` | `TakenFromSpectresBeforeYou` or a companion redirect (`:3715-3736`) |
| `defence.soul_link_parent`, `defence.soul_link_party_minion` | §4.3 |

Lifted: `offence.minion_data`, `skills.minion_buff_name`, `party.minion`, the `party` report of `defence.ehp_pools`, `defence.ally_block`
for the cases of §4.3. Each change joins `MECHANIC_MESSAGES`.

## 8. Checkpoint map

Rows `defence.exit|minion` → `AfterDefence|minion`, `buildDefenceEstimations.exit|minion`
→ `AfterDefenceEstimations|minion`, `offence.exit|minion` → `AfterOffence|minion`,
`perform.exit|minion` → the minion's last perform step, all `reliable`.

## 9. Tests

- **Unit:** `MinionSpec` (level rules and clamp, damage with and without attack time, spread
  floors, hostile tables); `initMinionModDB` mods in PoB's order; `reset_minion(Some)` leaves no
  store or field of the previous minion reachable; `reset_minion(None)` removes the actor; minion
  skills' levels, stat sets and flags; a minion skill's mod list after a second perform holds no
  mod of the first.
- **Stage:** enemy modifiers in the order player, minion, enemy; the minion counts before the
  player's attribute step; `perform.minion_attributes` applies no enemy modifier; the counts'
  writes in PoB's order; each Umbral Well variant; `OnlyMinion` with one and two limit names;
  each row of the §5 table and §4.3 table with hand-built party data and minion skill buffs.
- **Schedule:** our minion instances equal PoB's on `pass-minion-enemy-witch-l50`, skill fields
  included; with `skip_ehp` no estimation instance of either actor.
- **Production:** every key of `actors.minion` on `pass-minion-enemy-witch-l50` and the new
  fixtures, omission sensitive; the player's minion counts; no `actors.minion` on a build whose
  main skill has no minion; a build with Raise Zombie supported by Blinding Potency
  beside a main player skill reports `minion.other_minion_buffs`.
- **Crosscheck:** slices `M5-15` (actor `minion`: life, defences, resistances, attributes) and
  `M5-16` (actor `minion`: hit, speed, crit, DPS, ailments, the EHP keys) in oracle and parser
  modes.

## 10. Rejected

- A minion actor per minion skill: PoB's trace and output hold one; others only need their buffs.
- Building minion skills in setup: PoB rebuilds them each perform.
- Running the whole `perform.attributes` stage on the minion: it would apply enemy modifiers and
  the player-only steps a second time.
- A separate minion defence or offence family: the stages are per actor already; only the push
  is new.
- A second push path for the minion's tail: it lives in `PerformCall`, so every pass (main,
  Full DPS round, `skill` pass) runs it the same way.

## 11. Implementation brief

Each branch at most 1,000 changed non-generated lines, on `main` after the pin bump (or on the
bump's catch-up stack while it drains). Sizes are estimates of changed lines. Every fixture is an
M5-27 pair whose named key differs in PoB between fixture and control; the fixture names its
mechanic and `meta/mechanics.toml` records the case.

| Branch | Content | After | Size | Verify |
|---|---|---|---|---|
| `m5-15a-minion-fixtures` | the fixtures below, goldens and traces (harness, via `heavy.sh`), `mechanics.toml` cases | the bump | ~450 + generated | `cargo test -p xtask --test fixture_slices` |
| `m5-15b-minion-build` | `tc-build` fields of §2 (no `*Calcs` attributes), read from PoB-saved XML | — | ~300 | `cargo test -p tc-build` |
| `m5-15c-minion-spec` | `MinionSpec` in `setup.skills`, damage fixup, actor level; the `data.minions` filter on `spectre_list` and `beast_list` (`Build.lua:1155-1162`); the stat-set lookup by granted effect then minion skill index; reports `minion.spectre`, `minion.companion`, `minion.item_set`, `minion.player_weapon`, `minion.level` | b | ~800 | units of §9; a saved spectre id absent from the data is dropped |
| `m5-15d-minion-actor` | `reset_minion`, `perform.minion_skills`, the builder callable per actor | c | ~800 | skill-list test on `pass-minion-enemy-witch-l50`; reset tests |
| `m5-15e-minion-mod-db` | `perform.minion_mod_db`, enemy-modifier order | d | ~600 | minion life and resistances against the golden |
| `m5-15f-minion-counts` | `attributes/minion_counts.rs` (§4.1), `unmodelled` update | d | ~650 | count, Umbral Well and `OnlyMinion` fixtures; write-order units |
| `m5-16a-minion-perform` | `perform.minion_attributes`, minion charges and misc (`YourFortifyEqualToParent`) | e | ~600 | minion attributes against the golden |
| `m5-16b-minion-defence` | `DefenceStages`/`EstimationStages` push, the minion's tail in `PerformCall` up to `AfterDefenceEstimations`, §4.3 reads, checkpoint rows | m5-16a (so 15c, 15d, 15e), m5-32c, the defence and party lanes on `main` | ~800 | instance test; soul-link fixtures |
| `m5-16c-minion-offence` | the minion's offence and `AfterOffence` in `PerformCall`, its pass list; lifts `offence.minion_data` | b (16) | ~600 | production test of the offence keys |
| `m5-16d-minion-buffs` | §5 steps 1 and 4 (player buffs to the minion, `MinionModifier` of buffs, slot and extra auras) | a (16) | ~800 | buff-to-minion fixtures |
| `m5-16e-minion-skill-buffs` | §5 step 2 (the debuff branch with the `:3073` read, the `minion.other_minion_buffs` check over built buff lists with supports) and step 3; lifts `party.minion`, `skills.minion_buff_name`; the data test | d (16) | ~850 | party-to-minion and blind-support fixtures; stage tests of §5 |
| `m5-16f-minion-output` | `Calculation::minion_output`, `l4-oracle` answer, judge (protected), wasm | c (16) | ~450 | judge unit; answer schema |
| `m5-16g-minion-slices` | slices `M5-15`, `M5-16` | a, e (16), f (16) | ~250 | slice check; crosscheck in CI |

`m5-15b` runs in parallel with `m5-15a`; `m5-15e` and `m5-15f` run in parallel; `m5-16c` and
`m5-16d` run in parallel. The minion's `triggers` invocation is wired by whichever of `m5-16c`
and `m5-17a` (note 0029) lands second.

**Fixtures** (`tests/crosscheck/fixtures/L4/`):

| Fixture | Control | Key that differs in PoB |
|---|---|---|
| `minion-zombie-l20-witch-l50` (Raise Zombie 20, one limit name: `OnlyMinion`) | `pass-minion-enemy-witch-l50` | `actors.minion` `/Life`, player `/ActiveZombieLimit` |
| `minion-zombie-supported-witch-l50` (Minion Mastery on the zombie) | `minion-zombie-l20-witch-l50` | `actors.minion` `/TotalDPS` |
| `minion-player-str-witch-l90` (an ascendancy with `StrengthAddedToMinions`) | the same without the node | `actors.minion` `/Str` |
| `minion-two-skills-witch-l50` (Raise Zombie and Skeletal Warrior: two limit names) | `minion-zombie-l20-witch-l50` | player limit output of the second skill (absent in the control) |
| `minion-undead-types-witch-l50` (two persistent undead minion skills) | one of them | a player output scaled by a per-undead-minion-type mod from the pin's data (the task names it) |
| `minion-umbral-well-skeletons-witch-l50` (Umbral Well, main Skeletal Warrior, Skeletal Sniper beside it) | the same without Umbral Well | `actors.minion` `/TotalDPS` (`DealNoDamage`), player `ProjectileSpeed` |
| `minion-umbral-well-spell-main-witch-l50` (Storm Mage skeletons, main a player spell) | without Umbral Well | player `/TotalDPS` |
| `minion-aura-witch-l50` (a player aura reaching the zombie) | `minion-zombie-l20-witch-l50` | `actors.minion` resistance of the aura |
| `minion-party-aura-witch-l50` (the player aura of `minion-aura` plus a stronger party aura of the same name) | `minion-aura-witch-l50` | `actors.minion` resistance (row `:2601` and step 3) |
| `minion-blind-support-witch-l50` (Raise Zombie main, supported by Blinding Potency; config `conditionEnemyBlinded`) | the same without the support | `/BlindEffectMod`, else the player output the enemy's blind scales (the task names the key that differs) |
| `party-soul-link-sorceress-l50` (party member stats with `EnergyShieldRecoveryCap`, a party link with `TakenFromParentESBeforeYou`) | the same without the link | `/AlliedEnergyShield`, `/SoulLinkMitigation`, a `TotalHitPool` key |
| `minion-soul-link-witch-l50` (a party aura line `TakenFromParentESBeforeYou` with a tag that holds on the minion only, player with energy shield) | the same without the line | `actors.minion` `/AlliedEnergyShield` |

For `minion-soul-link-witch-l50` the task picks a tag that the player's ModDB does not satisfy, so
the player's sum stays 0 (else PoB fails, §4.3). If no such input exists at the pin, the minion
row of §4.3 keeps its stage test only, the pair is dropped and the task says so. Supports and
ascendancy nodes are named from the 60e8e7c4b data; a control whose PoB value equals the
fixture's is rejected and replaced, never kept.

## 12. Changes from 868135ae

- `PersistentUndeadMinionTypes` is new beside `PersistentMinionTypes` (`CalcPerform.lua:1626-1637`).
- `UsedMinionSkillRecently` now needs a minion skill **with** a duration (`CalcPerform.lua:587`);
  the conditions stage changes in the bump's catch-up, not here.
- Minion skills pick their stat set through `resolveStatSetIndex` (an invalid saved index falls
  back to 1), and only the current mode's stat set is created (`CalcActiveSkill.lua:1229-1233`).
- The companion life pool is limited to loyalty-redirect companions (`CalcPerform.lua:3724-3736`);
  it stays `minion.ally_life_pool`.
- Minion creation, `initMinionModDB`, the buff loop's minion branches and the minion's perform
  order are otherwise unchanged.
