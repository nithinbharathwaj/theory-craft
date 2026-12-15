# 0011 · Trace v2: state capture (M3-23)

- Status: proposed; implemented by M3-23 (`m3-23b` onwards).
- Task: PLAN M3-23; consumed by M3-02 (injected `StageCtx` testkit) and M3-24 (offence slices)
- Requires: M3-01 (line capture points); gated by M3-17 (offence and pass-validation fixtures)
- Binding: ADR-0001 §5, `docs/design/crosscheck.md` §3, §7.1, §7.2 and §7.4, design notes 0001
  §3 and §8 (Q5), 0002 and 0010, `docs/standards/architecture.md`

## 1. Behaviour reference (PoB @ 868135ae)

| What | Where |
|---|---|
| A ModDb: `mods` by name in insertion order, `conditions`, `multipliers`, `parent`, `actor` | `Classes/ModStore.lua:65-71`, `Classes/ModDB.lua:25-37` |
| A ModList: its mods as the array part, then the ModStore fields | `Classes/ModList.lua:24-33` |
| The state `calcs.offence` reads: `actor.modDB`, `actor.enemy.modDB`, the skill's `skillModList` (a ModList over `actor.modDB`), `skillData`, `skillFlags` (`statSet` or `statSetCalcs` by `env.mode`), `skillCfg`, `weapon1Cfg`/`weapon2Cfg` and `actor.weaponData1`/`weaponData2` | `Modules/CalcOffence.lua:670-686`, `:2666-2750`; `Modules/CalcActiveSkill.lua:704-725`; `Modules/CalcSetup.lua:2187-2219` |
| A weapon cfg's `skillCond` inherits the skill cfg's through `__index` | `Modules/CalcActiveSkill.lua:719`, `:724` |
| A skill cfg holds game data by reference: `skillGem` (gem data), `skillGrantedEffect` | `Modules/CalcActiveSkill.lua:709-710` |
| Tags are `mod[1..n]`; `createMod` puts them after the fixed fields with `select`, so a `nil` argument before them leaves a gap (`[1] = nil, [2] = tag`) | `Modules/ModTools.lua:56-90`; gapped calls: `CalcActiveSkill.lua:928-929`, `CalcPerform.lua:1580`, `:1588`, `ModParser.lua:3749-3751`, `:4963-4965` |
| Tag evaluation walks `ipairs(mod)`, which stops at the first gap; the global-limit pass walks `1..#mod`, whose border with a gap depends on how the table was built | `Classes/ModStore.lua:495`, `:1072`; `Modules/CalcSetup.lua:342` |

Fixtures: the 48 M3-17 fixtures (43 ports, four `pass-` fixtures and
`offence-conversion-skill-global-ranger-l50`), whose instance files pin the keys each injection
point must capture.

## 2. What a v2 trace adds

`trace.json` becomes schema `trace.v2`: trace.v1 (crosscheck.md §7.2) plus a `state` member on
the captures of **injection points** and one top-level `objects` pool. An injection point is a
capture point whose `state` lists more than `output` (capture-points.v1 already allows `modDB`,
`conditions`, `multipliers`, `stats` and `skill`). A point may also list `locals`, which a line
point already reads. Every other capture is unchanged, so attribution, writers and dispatch read
v2 as they read v1.

A capture's `state` holds, per requested kind:

| Kind | Captured |
|---|---|
| `modDB` | for each env actor (`player`, `enemy`, `minion`), its ModDb layers from its own DB to the root: each layer's `mods` |
| `conditions`, `multipliers` | the same layers' `conditions` and `multipliers` |
| `stats` | the outputs of the env actors other than the capture's, flattened as `output` is; what `PerStat`, `ActorCondition` and actor-linked tags read across actors |
| `skill` | the instance's skill (the call's active skill): `flags`, `cfg`, `data`, the skill ModList layers down to the actor's ModDb, and per weapon hand its weapon data and cfg |
| locals | the point's named locals |

## 3. Encoding

`harness/lua/lib/state.lua` encodes a capture's state; `lib/trace.lua` builds the root table of
each capture (`layers`, `skill`, `locals`) and adds `stats`.

- **State.** A capture's `state` is `{"data", "refs", "stats"?}`: `data` is the root table
  without its reference-valued fields, in canon nested form (§3.3); `refs` maps the typed path
  (§3.4, flattened form) of each field holding a reference to that reference, or is
  `{"$t":"empty"}`; `stats` maps each other actor to its flattened output.
- **References** are names, not copies: `object:<id>` (a pooled object), `output:<actor>` and
  `output:<actor>/<record>` (an output or record proxy), `actor:<actor>`, `env`, `data`, and
  `skill:<granted effect id>` and `gem:<gem id>` (game data, found by identity in `data.skills`
  and `data.gems`).
- **Objects.** A ModDb or ModList (a PoB class object) and a table whose metatable only
  inherits through a table `__index` are pooled objects, `{"class"?, "data", "refs",
  "index"?}`: `class` is `ModDB` or `ModList`; `index` references the inherited table (a weapon
  cfg's `skillCond` inherits the skill cfg's), which is pooled as `{"data", "refs"}`. A layer
  keeps the fields of the point's kinds (`mods` and a ModList's mods with `modDB`, `conditions`,
  `multipliers`) and every other field; its `parent` and `actor` are references.
- Any other plain table is inlined, at each place it is reached. A table with any other
  metatable, a cycle, a function, or a value canon cannot encode **fails the trace**, naming
  the path: a state capture is never silently partial.
- **Pool.** `objects` maps an object id, the first 16 hex digits of the sha256 of its encoding,
  to the object. Identical layers (the setup ModDb under every pass) are stored once per trace.
- **Mods** are PoB's mod tables as they are, as in `mods.json` (§5.2), so gaps stay gaps: a tag
  after a gap encodes under its `#k` key.
- A trace whose points capture output only stays `trace.v1`.

## 4. Gapped tag lists (note 0001 §8, Q5)

The captured runtime mods do contain them: `createMod` leaves a gap whenever a caller passes
`nil` keyword flags before a tag, and the parser does so for its own mods (§1). The decision,
aligned with the item work on parsed mods:

- **Representation.** `tc_core::Modifier` keeps its tags in PoB's positions: the tags before
  the first gap as now, and any tag after it beside them, raw and positioned, so the canon round
  trip is lossless. Decoding no longer fails closed on a gap.
- **Evaluation.** `tc-moddb` evaluates only the tags before the first gap, as `ipairs` does: a
  gapped mod's later tags never restrict it.
- **Fail closed.** A tag after a gap that carries `globalLimit`, or a `WeaponSet` condition,
  is diagnosed `Unsupported`: PoB reads those through `#mod`, whose border with a gap depends on
  how LuaJIT built the table, so no engine order can promise PoB's answer.

## 5. Fallback recount

`cargo xtask trace mods` decodes every mod of every committed v2 trace's objects, with the
setup mods of `mods.json`, and counts by tag kind and field the tags that fall back to
`UnexpectedShape` because of a field their payload does not read. It writes nothing and fails
on any. If the recount finds such fields, M3-23 adds them beside the typed payload (lossless, and
ignored by evaluation as PoB ignores them), per kind, before the injection points land; it
reports zero otherwise, as M1-08 found for the dumped tree mods.

## 6. Points and fixtures

- `offence.entry` becomes an injection point with every kind. Its instances are already pinned
  by the M3-17 instance files, so the acceptance test checks that each pinned `offence.entry`
  key carries `state` with every kind, and that no capture of a non-injection point does.
- **State capture is opt-in per fixture.** State would add 10–25 MB to the goldens if every
  fixture captured it, and only the offence fixtures feed injected slices. The inventory's
  `trace_state = true` (crosscheck.md §4.1) opts a fixture in. The 48 M3-17 fixtures with
  instance files opt in. For any other fixture, the host stages each capture point with
  `state = ["output"]` (§7.1). Its staged bytes, and so its trace, stay those of trace.v1,
  byte for byte. Only the opted-in traces regenerate. `crosscheck install` checks each trace
  against the capture points' sha256 as staged for its fixture. The acceptance test
  (`xtask/tests/fixture_instances.rs`) checks that state appears at exactly the pinned
  injection keys of the opted-in fixtures, and that every other trace is trace.v1.
- Per-pass line points (M3-01) gain kinds when M3-24 declares the slices that use them.

## 7. Test plan

- `test_trace.lua`: state encoding (plain, inlined, layers filtered by kind, `__index`, each
  reference kind), refusal of an unknown metatable, a cycle and a value canon cannot encode; the
  pool deduplicates; state kinds filter layers; a v2 document validates against `trace.v2.json`.
- Rust: `parse_trace_captures` accepts v1 and v2; `Modifier` round-trips a gapped mod
  byte-identically, and `tc-moddb` ignores its later tags; the recount on a fixture with a
  gapped mod.
- Docker: on every M3-17 fixture the traced output equals the untraced (the `trace` script's
  validity check during regeneration). The committed traces: each pinned `offence.entry`
  instance of an opted-in fixture carries state, and nothing else does.
