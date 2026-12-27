# 0020 · Config options to conditions and mods (M5-23)

- Status: accepted. Replaces design note 0003 §5.3 and Q1's snapshot lists.
- Code: `crates/engine/src/stages/setup/config.rs` and `config/{tab,rules,options,shapes,corpus}.rs`.
- Behaviour reference (PoB @ 868135ae): `ConfigTab.lua` (`CreateConfigSet`, `Load`, `UpdateLevel`,
  `BuildModList`), `ConfigOptions.lua`, `CalcSetup.lua` `calcs.initEnv`.

`setup.config` walks the options of `data/`'s `config_options.jsonl` in PoB's `varList` order and
adds the mods of each option that applies. `ConfigTab` works out the inputs, `rules.rs` holds the
rule types, and `options.rs` holds the data.

## Effective inputs

- **Defaults.** A list takes its item at `defaultIndex`, any other control its `defaultState`.
  Numeric `defaultPlaceholder`s fill the placeholders. A later option with the same `var` sets
  both again, even to nothing.
- **Saved values.** Saved inputs and numeric placeholders override the defaults by `var`.
- **Applying.** An option needs an `apply`. A check box applies when set. A list or text applies
  its input. A number applies its input, else its placeholder; `count` skips a zero in either,
  while `countAllowZero`, `integer` and `float` apply it. A `false` input counts as unset.
- **`enemyIsBoss`.** When the walk reaches it, any value sets `enemySpeed` 700,
  `enemyCritChance` 5 and `enemyCritDamage` (`monsterConstants`), and `None`, `Boss`, `Pinnacle`
  and `Uber` overwrite the placeholders of the four enemy resists, `enemyLevel`, the five enemy
  damages, the penetrations, `enemyArmour` and `enemyEvasion`, saved ones included. Saved inputs
  still win. The level placeholder is 82 for Pinnacle and Uber, else the character level; the
  damages and defences are read at the enemy level, at least 82 for Pinnacle and Uber, so a
  fractional enemy level leaves them unknown only for `None` and `Boss`. Only the resists, armour
  and evasion have an `apply`; the others are direct reads, and the config state reports them
  (design note 0005 §3).
- **`presetBossSkills`.** A boss skill other than `None` sets the enemy's damages, penetrations,
  speed and critical chance from `data.bossSkills`, and the `enemyDamageType` input, which the
  data lacks: the config state reports them as unknown, and the calculation reports
  `config.options`.
- **Enemy level.** A positive input, else a positive placeholder (after the preset), else the
  character level; capped at `misc.MaxEnemyLevel`. A result that is not a whole number is
  reported, and the engine uses 82.

## Rules

A modelled `var` has one `Rule`, in `RULES` or built from `shapes.rs`: mods always added, then groups added when the value
is, is one of, or is below something. Each `Spec` names the side, mod name, type, value (constant,
or the input clamped, offset and scaled), source and tags. A rule's mods keep PoB's `NewMod`
order. `Values::Only` limits a rule to the values it can model; any other rule that reads a number
accepts only numbers. `Values::OrBoolean` (`conditionStationary`) also reads a saved `true` as 1 and
`false` as 0.

`shapes.rs` holds the options whose mods differ only by name: 9 tables, one `Spec` shape each, of
(option, mod names) rows. `Effect::of` searches `RULES` first, then the shapes; a unit test asserts
no option is in both.

| Variant | Meaning |
|---|---|
| `Always::Mods`, `Always::Each` | listed `Spec`s; one shape for each listed name |
| `When::Above` | the value is a number above a limit |
| `Val::Compare` | a flag: whether the input equals, is at least or is at most a number |
| `Val::SkillData(key, Datum)` | a skill data entry, with a fixed boolean or the scaled input |
| `Val::Nested` | a mod whose value is another mod |
| `T::NotCond`, `T::Conds`, `T::Multiplier` | tags: negated condition, list of conditions, multiplier |

Quest options have no rule. They are recognised by their `apply` site: a choice list parses the
chosen lines through `ModSource` (source `Quest:<label>`, `None` adds nothing), and a fixed reward
copies the snapshot's mods with that source.

## What `config.options` reports

`setup.config` reports it once, on the player, when any of these holds:

- an applying option has no rule, or its rule does not cover the value;
- a quest reward has no snapshot mods, or a chosen line is unknown to the mod source;
- a saved input triggers a calc module's direct read (below);
- a saved input that no option applies differs from its default, an unknown `var` included;
- the enemy level is not a whole number;
- the preset is `Uber`, or `Pinnacle` with an enemy level above 82.

The two checks on saved inputs ignore saved placeholders.

## Direct reads

PoB's calc modules also read some inputs straight from `configInput`. `DIRECT_READS` lists each
with its PoB site. A listed `var` follows its `Reacts` case, whether or not an option applies it.

| `Reacts` | Reported when the saved input | Variables |
|---|---|---|
| `Set` | is set and the default is not, or the reverse | `conditionLowEnergyShield`, `conditionLowLife`, `DisableEHPGainOnBlock`, `EEIgnoreHitDamage`, `ignoreItemDisablers`, `ignoreJewelLimits` |
| `Differs` | differs from the default | `ailmentMode`, `ChanceToIgnoreEnemyPhysicalDamageReductionMode`, `cooldownMode`, `EHPUnluckyWorstOf`, `enemyCritChance`, `enemyCritDamage`, `enemyDamageType`, `enemy{Physical,Lightning,Cold,Fire,Chaos}Damage`, `enemy{Lightning,Cold,Fire}Pen`, `enemyPhysicalOverwhelm`, `enemyMultiplierPvpDamage`, `enemySpeed`, `multiplierManaBurnStacks`, `multiplierPvpTvalueOverride`, `physMode`, `PvpScaling`, `repeatMode`, `ruthlessSupportMode`, `TotemsSummoned` |
| `Above` | is a number above `misc.EnemyMaxResist` | `enemy{Lightning,Cold,Fire,Chaos}Resist` |
| `Number` | is `true` or text | `enemyDistance` |
| `Engine` | never: a stage reads it | `resistancePenalty` |
| `Breakdown` | never: PoB only shows it in a breakdown | `enemyIsBoss`, `enemyLevel` |

`setup.skills` reads `enemyDistance` into `SkillCfg.distance`: the number input, or the placeholder
when the input is `false` or missing.

## What still comes from the default-config snapshot

- **Fixed quest rewards:** the option data holds their stat lines only as tooltip text.
- **Pinnacle armour and evasion:** they need `data.bossStats`, which is not dumped. The snapshot's
  placeholders serve `Pinnacle` at enemy level 82 or below. `None` and `Boss` use the monster
  tables.
- **The `resistancePenalty` default,** read by `setup.character`.

## Checks

`crates/engine/tests/config.rs` covers the inputs, rules and reports.
`crates/crosscheck/tests/setup_mods.rs` compares setup's ModDBs byte for byte on the six
`CONFIG_FIXTURES`, including `port-attacks-accuracy-long-distance-warrior-l50`, which saves
`enemyDistance` 1005 and does not report `config.options`.

`config/corpus.rs` checks each rule's mods against `tests/crosscheck/golden/config/applies.jsonl`,
which `gen_config_applies` records from PoB's own applies, quest rewards excluded:

- A check box is sampled with `true`, a list with each item's value.
- A number option is sampled with numbers its input box may refuse, among them -5, 0.5 and 1000
  (`count` has no 0). It is also sampled with the saved booleans `true` and `false`, kept when the
  apply does not fail.
- `presetBossSkills` lists are sorted, because PoB adds those mods in `pairs` order.

The test pins the tally: 1596 records matched, 284 with a value the rule does not cover, and 96
for the options with no rule (`STILL_REPORTED`).
