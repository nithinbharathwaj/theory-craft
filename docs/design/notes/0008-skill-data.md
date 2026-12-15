# 0008 · Skill data, stat-map templates and embedded functions (M3-03)

- Status: proposed; implemented by M3-03.
- Task: PLAN M3-03; consumed by M3-04 to M3-07 (setup, supports, active skill) and M3-09 (the
  first embedded functions)
- Requires: M2-26 (the skills, gems, skill stat map and functions files of `data/`)
- Binding: ADR-0001 §1, ADR-0002 §1 and §4, design note 0001 §2 and §3, design note 0007 §7.5,
  `docs/standards/{architecture,rust}.md`

## 1. Behaviour reference (PoB @ 868135ae)

| What | Where |
|---|---|
| Stat-map constructors: `mod(name, type, value, flags, keywordFlags, tags…)` with `value` (and, five times, `type`) nil; `flag`; `skill(key, value)` as a `SkillData` `LIST` mod | `Modules/Data.lua:58-73` |
| Load: each stat set's own `statMap` mods get `source` and the global-effect check (`processMod`); a stat the set lacks is copied from `data.skillStatMap` on first lookup and its `ipairs` items processed then | `Modules/Data.lua:74-99`, `:961-1020` |
| Gems: `grantedEffectList` from `grantedEffectId`, `additionalGrantedEffectId<n>` and the Barbs rule | `Modules/Data.lua:1035-1116` |
| A stat map entry is a list of mods or groups (a group is a list of mods with its own scaling), plus `value`, `mult`, `div`, `base` and `skillFlag`; a mod gets `value or stat × mult × scalar / div + base` from its entry, a group's mods from the group | `CalcActiveSkill.lua:80-113` (`mergeStatSet`), `:586-591` (`skillFlag`) |
| Filling a template: a table value with `mod` sets the nested mod's value, another table sets its `value` field, anything else is replaced (so a `FLAG` template's `true` becomes the stat's number) | `CalcActiveSkill.lua:21-49` (`mergeLevelMod`) |
| Levels, interpolation (codes 2 and 3; any other code is the level's value), constant and quality stats | `CalcTools.lua:60-77` (`validateGemLevel`), `:161-231` (`buildSkillInstanceStats`) |
| Embedded functions: 15 `preDamageFunc`s, each `function(activeSkill, output)` | `Data/Skills/*.lua` (sites in the functions file) |

## 2. Data types

**`tc_core::model::ModTemplate`.** A stat-map mod is not a `Modifier`: its value (and in five
mods its type) is filled from the stat when the skill is built. `ModTemplate` has `Modifier`'s
fields with `kind: Option<ModKind>` and `value: Option<TemplateValue>`, where `TemplateValue` is
`Value(ModValue)` or `Nested { table, template }` for a table whose `mod` is itself a template
(`MinionModifier`, `TriggeredSkillMod`, `ExtraEmpowerMod`). It lives in `tc-core` because it
shares the mod-table decoder (one reader for both, no second copy in `tc-data`) and decodes with
the same `Error::InvalidMod` paths. A `Modifier` is never built with a placeholder value.
Turning a template into a `Modifier` (`mergeLevelMod`) is M3-07's, next to its caller.

**`tc-data`**, all read from the canon records with typed paths in errors:

- `StatMap`: stat → `StatMapping { parts, scale, skill_flag }`, ascending by stat, with
  `get(stat)`. A part is `Mod(ModTemplate)`, `Group { mods, scale }` or `Invalid { path,
  problem }`. `Scale { value, mult, div, base }` holds the entry's or group's numbers as `Option`s,
  unapplied. Two stats at the pin pass arguments in the wrong place:
  `cannot_be_stunned_while_leeching` gives its tag as `flags`, and `spell_damage_+%_per_10_int`
  its flags as tags (`skill("Damage", nil, ModFlag.Spell, 0, tag)`); PoB's mod code can use
  neither. Such a part is `Invalid`, and M3-07 reports it `Unsupported` if a skill reaches it. Any
  other unknown key in an entry or group rejects the record.
- `Skill`: id, name, `support`, `hidden`, `from_item`, `from_tree`, `is_trigger`,
  `cannot_be_supported`, `support_context` (`Attack` or `Spell`, which Data.lua takes from the
  name), `gem_family`, `add_flags`, `has_global_effect`, `grants_thorns_damage`,
  `ignore_minion_types`, `colour`, `base_type_name`, `skill_totem_id`, `cast_time`, the skill types (a set of
  `SkillTypeId`), `add`/`require`/`exclude` skill types (the raw postfix lists PoB evaluates),
  weapon types, `quality_stats` and `alt_quality_stats` (`{ stat, per_quality }`; the third item is
  not read at the pin), `levels`, `stat_sets`, its own `stat_map` and `pre_damage: Option<FnRef>`.
  `has_global_effect` is the value PoB's calculation sees, which the dump does not hold. PoB sets
  it at load from the skill's own mods, and again when `skillStatMapMeta` first copies a stat
  set's missing stat from the skill stat map and one of the entry's own mods (not a group's) has
  a `GlobalEffect` tag (`Data.lua:74-99`, `:964-977`); `mergeStatSet` looks up every stat and
  constant stat of a stat set, and `CalcSetup.lua:2337` reads the flag. So the decoder ORs the
  dumped flag with that check over every stat set's stats and constant stats that the set does
  not map itself. 30 skills at the pin, such as `SupportRagePlayer`, have it only so; also
  counting quality stats, or the skill's own stat map that `CalcActiveSkill.lua:587` looks up,
  adds none.
- `SkillLevels`: the levels a skill has, ascending (five skills have one level, 8 or 20, not 1),
  with `get(level)`; each `SkillLevel` names its fields (`level_requirement`, `cost` by resource,
  `crit_chance`, `base_multiplier`, `cooldown`, …).
- `StatSet`: label, effectiveness numbers, base flags, `base_mods` (full `Modifier`s), stats,
  constant stats, `not_minion_stats`, levels (`StatSetLevel { values, interpolation,
  actor_level, … }`, `Interpolation::{Fixed, Linear, Effectiveness}`) and its `stat_map`.
- `Gem`: id, name, game and variant ids, `base_type_name`, `gem_type`, tags, attribute
  requirements, `natural_max_level`, `unique_triggered` and the ids of its skills in PoB's order.

Each record type lists the fields it reads and the fields it knowingly ignores: a skill's
description, flavour text and icon, `isLineage` and `legacy` (read only by the gem selector and
tooltip), and its minion data (`minionList`, `minionSkillTypes`, `minionUses`,
`minionHasItemSet`), read with minion skills in M5. Every field PoB's calculation reads is read.
Any other field rejects the record, so a pin bump that adds a field
fails instead of being silently dropped. The data files and manifest do not change.

**Loading.** Decoding all 1,842 skills (7 MB) at load takes the committed data's load from 151 ms
to 378 ms natively, over M1-10's 200 ms. So the load reads only each skill's id (ascending, as
before) and keeps its record's bytes; `GameData::skill(id)` decodes that one skill when asked
(about 0.1 ms) and returns `Result<Option<Skill>, Error>`, with `skill_ids()` for listing. A test
over the committed data reads every skill. Gems and the skill stat map are small and load typed.

## 3. Embedded-function registry

`tc_engine::embedded_hook(key)` looks up the engine's implementation of a function by its
stable key (ADR-0002 §4) in a sorted static table of `EmbeddedHook`s. `EmbeddedHook` has no
variants at M3-03: every hook needs the active skill's state, which M3-06 creates, so M3-09 adds
the `PreDamage` variant with the first implementations. A key that is not implemented is reported, when a skill reaches it, as
`Unsupported { mechanic: "skill.embedded_function" }`.

`crates/engine/known-unported.toml` (schema `known-unported.v1`) lists each `skill:` key that has
no hook, with its site. A unit test over the committed data fails if a
`skill:` key is neither implemented nor listed, if a listed key is implemented or not in the
data, or if a key has another prefix than `skill:` and `parser:`. `parser:` keys are accounted for
by the parser's unbound-key reports (note 0007 §7.5).

## 4. Tests

- `tc-core`: template decoding (missing value and type, nested template, every error path shared
  with `Modifier`, which keeps its own tests unchanged).
- `tc-data`: unit tests per record type (each field, each rejection), and over the committed
  data: every stat map, skill and gem loads, no part of the skill stat map is `Invalid` but the
  two known ones and no part of a skill's or stat set's stat map is, 144 skills have a global
  effect (114 dumped, 30 inherited), every gem's
  skills exist, and the load bench stays under M1-10's 200 ms.
- `tc-engine`: the registry coverage test above.

## 5. Branches

`m3-03a` this note; `m3-03b` `ModTemplate`; `m3-03c` stat maps; `m3-03d` skills; `m3-03e`
gems; `m3-03f` the registry and `known-unported.toml`; `m3-03g` the calculation fields and
the inherited global effect.
