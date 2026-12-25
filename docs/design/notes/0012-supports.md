# 0012 · Supports and gem properties (M3-05)

- Status: proposed; implemented by M3-05.
- Task: PLAN M3-05; consumed by M3-06 (active skill construction)
- Requires: M3-04 (skill setup, design note 0009)
- Binding: ADR-0001 §1 and §8, ADR-0002, design notes 0003, 0008 and 0009,
  `docs/design/crosscheck.md` §5.1 and §5.2, `docs/standards/{architecture,rust}.md`

## 1. Behaviour reference (PoB @ 868135ae)

| What | Where |
|---|---|
| Support lists per processed group: each enabled gem's support effects, from its gem's effect list, else its own skill | `Modules/CalcSetup.lua:2232-2311`, `:627-662` (`processGrantedEffect`) |
| Gem properties: `GemProperty` LIST mods add to an effect's `level` or `quality` when every keyword matches and every gem requirement is exceeded | `:540-572` (`getGemModList`, `applyGemMods`), `Modules/CalcTools.lua:136-149` (`gemIsType`), `:255-283` (`isGemIdSame`), `Modules/Data.lua:1035-1054` (`gemForBaseName`) |
| The best support per skill: the same skill at a higher level, or the same level and higher quality, replaces; a shared `gemFamily` supersedes the earlier one | `:583-625` (`addBestSupport`) |
| The supports an active skill takes: its types and those its supports add, `requireSkillTypes` and `excludeSkillTypes` | `Modules/CalcActiveSkill.lua:184-234` (`createActiveSkill`), `CalcTools.lua:80-133` |
| Support contexts: a support with attack and spell versions keeps the versions matching the active skills it supports, else the first | `CalcSetup.lua:2436-2485` |
| A support's level validated like a gem's | `:657`, `CalcTools.lua:60-77` |
| Item-only paths: `ExtraSupport`, `SocketProperty`, `LinkedSupport`, `GroupProperty`, socket colours | `:2224-2227`, `:2267-2290`, `:574-581`, `:2499-2502` |

## 2. Scope

M3-05 attaches supports to the active effects of note 0009 and applies gem properties to both,
for builds without items. The item-only paths of §1 stay `skills.item_granted`; an `ExtraSupport`
or `LinkedSupport` mod in the player's ModDb is reported so too. No skill in the data has
`plusVersionOf` (tc-data does not read it), so that branch of `addBestSupport` is left out until
a data refresh adds one.

## 3. Where it runs

The gem properties come from the player's ModDb: allocated tree nodes carry `GemProperty` mods
(8 node records at the pin, among them 34882 and 55582 of
`tree-variant-option-stats-mercenary-l50`), and custom mod lines can too. Skill setup's
resolution (note 0009 §4) runs before the schedule and cannot see the ModDb, so M3-05 splits it:

- **Before the schedule** (`SkillSetup`, unchanged in kind): groups, main group, weapon set, the
  active effects and the main skill's identity, and for each processed group its support
  effects in gem order (`SupportEffect { group, gem, skill, level, quality }`). PoB picks the
  main skill after filtering the support contexts, so the contexts are filtered here too, with
  each group's best supports chosen at the levels and qualities without gem properties. Which
  supports an active skill takes depends only on the skills, so the contexts are exact unless
  gem properties change which gem wins a best-support choice; the stage checks that.
- **In `setup.skills`** (stage 10): the stage reads `GemProperty` from the player's ModDb with a
  nil cfg (no slot without items), applies it to every active and support effect, validates
  each support's level, picks each group's best supports again, and stores one record per
  active effect in the `State`, in `activeSkillList` order: the effect's final level, quality
  and stat set, and its group's applied supports with their final level and quality. M3-06
  builds the active skills from these records (only the main skill has a `SkillState` until
  then). When the best supports of a group with a context effect come from other gems than the
  resolution chose, the stage reports `skills.support_contexts`.

## 4. Types

- `GemProperty { key: GemKey, keywords: Vec<Keyword>, requirements: Vec<(Attribute, f64)>,
  value: f64 }`, read from the LIST payload; `GemKey` is `Level` or `Quality`, and an unknown key
  or payload shape is a diagnostic, never a silent skip. A missing `keyword` matches nothing, as
  `gemIsType` with a nil type.
- `Keyword` matches as `gemIsType` with transfigured names: `all`, `corrupted`, `elemental`, `aoe`,
  `trap or mine`, the active-skill names, `non-vaal`, the gem name with or without `vaal `, a gem
  base name of the same game id, and a gem tag. PoB applies gem properties only to effects with
  gem data, so matching reads the effect's gem; a support effect is never `corrupted`. A base
  name that several gems share is a `pairs`-order lookup in PoB, so a match that depends on
  which of them wins is a `skills.gem_property` diagnostic.
- `AppliedSupport`: a group's supports after `addBestSupport`, in PoB's list order, each with
  its final level and quality.
- tc-data reads a skill's `minionSkillTypes`, which `requireSkillTypes` matches against.

## 5. Diagnostics

`skills.supports` (note 0009 §5) is removed. New:

| Mechanic | When |
|---|---|
| `skills.gem_property` | a `GemProperty` mod whose key is not `level` or `quality`, or whose payload does not read, or whose base-name match depends on `pairs` order |
| `skills.support_contexts` | §3: gem properties change the gems a context group's best supports come from |
| `skills.support_effects` | until M3-07, an active effect that takes a support (its stats and mods are needed); M3-05 only decides which supports apply |

## 6. Tests

- Unit tests per `gemIsType` keyword, `applyGemMods` (keyword list, requirements, both keys),
  `addBestSupport` (level, quality, equal, family), and support contexts with an attack, a
  spell, both and neither.
- The Mercenary fixture: Virtuous Barrier's final quality is its saved quality plus 4 from
  34882 and 55582, checked against trace v2 state once M3-23 captures it.
- Slice `M3-05` (M3-24) at 100% when it lands.

## 7. Branches

`m3-05a` this note; `m3-05b` gem properties and the stage-time split; `m3-05c` support lists,
`addBestSupport` and contexts.
