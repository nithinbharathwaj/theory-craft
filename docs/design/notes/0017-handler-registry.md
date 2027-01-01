# 0017 · Special-handler registry, coverage report and domain combinators (M2-08)

- Status: proposed; implemented by M2-08.
- Task: PLAN M2-08; consumed by M2-10, the handler groups M2-11 to M2-23 and M2-24
- Requires: design note 0007 (§7, the handler framework this note completes), M2-07
- Binding: ADR-0001 §6 and §7, ADR-0003 §10, design note 0007 §7.2–§7.5,
  `docs/design/crosscheck.md` §10, `docs/standards/{architecture,rust}.md`

Note 0007 §7 designs the registry: `SpecialHandler` and `FragmentHandler`, `Binding`s keyed by
`parser:<list>/<escaped pattern>[/<path>]` with a fingerprint, one `BINDINGS` list per group
module, `GROUPS` and the `BindingReport`. All of that has landed. This note records what M2-08
adds on top, and where it departs from §7.5.

## 1. Coverage

`Rules::handler_coverage(sections)` lists every function a handler may bind:

- every function of `specialModList`, placed in its group by the `parser_sections.toml`
  section that holds its site. `special_group(site, sections)` does this, and the L1 runner and
  the todo report use it too; a site outside every section is `M2-23 remaining`;
- every function of `preFlagList` and `modTagList`, in `FRAGMENTS` (`M2-10 fragments`);
- every `jewelFuncList` function whose pattern captures, in `M5-20 radius_jewels`. PoB calls only
  those. It hands the other entries over uncalled, so they need no binding.
  `tc_luapat::Analysis::captures` counts a pattern's captures. `Registry::jewel` applies the same
  rule, so a binding on an entry that does not capture is stale both when the rules compile and
  in the coverage.

Each function has a `BindingState`: `Bound`, `Changed` (bound, but written against another
fingerprint) or `Unbound`. Each also has the fingerprint a binding of it must state, and
`stale` lists the handlers whose function the tables do not have. The registry computes the
state once (`Registry::state`), so the coverage and the compiled rules can never disagree.

At the pin, 407 of 1,577 functions are bound and none are changed or stale.

## 2. The report

`cargo xtask parser-handlers` writes `tests/crosscheck/meta/parser_handlers/<module>.toml`
(schema `parser-handlers.v1`), one file per group. Each file holds the sections the group claims,
its `functions`, `bound`, `changed` and `unbound` counts, and its changed keys. A stale handler
fails the command.

- `--check` compares the files with the committed ones without writing them.
- `--list` prints every unbound or changed function with its group and fingerprint, which is
  what a group author copies into a new `Binding`.
- The committed-data test `crates/crosscheck/tests/parser_coverage.rs` regenerates the files and
  fails when one differs or is missing. CI therefore keeps the report current without the PoB
  checkout.

The command is a host producer in `harness/producers.toml`.

**Departure from 0007 §7.5.** The files carry counts, not the bound and unbound key lists. The
lists would come to about 1,600 lines in a protected directory that counts towards every PR's
size limit, and `--list` gives the same keys on demand. Since each group has its own file,
parallel group PRs still never touch the same file.

## 3. Combinators

Note 0007 §7.2 lists the planned combinators. M2-08 adds the following, each with a first user
and each replacing a group-local helper:

- `convert(from, to, pct)` builds `mod(firstToUpper(from) .. "DamageConvertTo" ..
  firstToUpper(to), "BASE", pct)`, a `Stat` that takes tags and wrappers like any other. It
  replaces the `Converts` helper of `explode_keystones`.
- `per(var)` with `.actor(name)`, `.div(field)`, `.limit(field)` and `.limit_total()` builds
  `{ type = "Multiplier", var = var, … }`, leaving a `nil` field out. `.tag()` makes it a
  `TagLit`. It replaces the hand-written Multiplier tag tables of the specials in
  `ascendancy_a`, `ascendancy_b`, `ascendancy_c`, `buffs`, `remaining` and `traps_minions`.
  Unbound specials use `limitTotal` too (`:2559`, `:2961`, `:3227`, `:3277-3278`, `:4303`,
  `:6127`, `:6215`); the `modTagList` tag tables keep their `Tags` form.
- `extra_skill(name, level)` is PoB's `grantedExtraSkill`: the name less " skill", looked up in
  `gemIdLookup`, at `tonumber(level)`. It replaces the local function of
  `extra_skill_conversion_crit`.

`while_` and `flag` landed earlier.

**Deferred to its first user**, as 0007 §10 already did for `flag` and `per`: `gain_as`. No
bound function builds a gain-as name. The unbound ones use fixed names (M2-17) or a computed
value (`DamageGainAs..firstToUpper(t)` at `:3480`).

## 4. Tests

- **Unit tests:**
  - `cover` on hand records: each state, the fingerprint, a missing record, stale handlers;
  - `Registry::jewel`: a binding on an entry that does not capture is stale;
  - `special_group` at section bounds;
  - `render` and `listing` on hand coverage;
  - `convert` (name, empty and `nil` or number parameters);
  - `per` (`actor`, `div`, `limit`, `limitTotal`, a `nil` field left out);
  - `extra_skill` (literal, numeral, non-numeral and `nil` levels; a name that is not a string).
- **Committed data:**
  - the function count per kind (1,385 specials, 168 fragments, 24 called jewel functions);
  - the report is current.
- **Existing tests:**
  - the oracle-answer pin `(3759, 1)` in `driver.rs` is unchanged;
  - every bound handler is still reached by an oracle line.
