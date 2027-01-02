# Crosscheck: schemas, protocols and trust model

This document gives the exact formats behind [ADR-0003](../adr/0003-crosscheck-differential-suite.md).

- Schema files live in `tests/crosscheck/schema/`, and each one carries a version number.
- **Normative examples.** A fenced block preceded by a marker line
  `<!-- example: id=<id> schema=<schema> owner=<task> -->` is a complete, machine-readable example.
  - The validator, `cargo xtask doc-examples` (PLAN M0-01), extracts every marked example. For
    each owner listed in `tests/crosscheck/schema/landed.toml`, the example's schema **must exist**
    and the example must validate; a missing schema is a failure, never a skip. Owners not yet
    listed are skipped. Each owning task adds itself to `landed.toml` with its schema, so its own
    acceptance fails if the schema is missing.
  - `landed.toml` has one field, `owners = ["M0-04", ...]`. Unknown fields are rejected.
  - Schema `<schema>` is the file `tests/crosscheck/schema/<schema>.json`.
  - A `toml` block is converted to JSON, then validated. A `json` block may hold several documents
    (JSON Lines); each one is validated.
  - A listed owner that owns no example is an error (it is usually a typo).
  - The marked examples must match the example index table below exactly (id, schema, owner). The
    validator finds the table by its header row `| Example id | Schema | Owner |`; keep it unchanged.
  - Any line starting with `<!--` followed by `example` (any case) must be a valid marker. A
    malformed one is an error and is never ignored.
  - JSON Schema `format` keywords are enforced.
  - The final gate (PLAN M3-22) makes the check strict: every owner must be listed.
  - Unmarked blocks (directory trees, argv listings, single illustrative lines) are illustrative.

| Example id | Schema | Owner |
|---|---|---|
| `pin` | `pob-lock.v1` | M0-04 |
| `fixture-l4` | `fixture-l4.v1` | M0-10 |
| `golden-build` | `golden-build.v1` | M0-10 |
| `slice` | `slice.v1` | M0-07 |
| `trace` | `trace.v1` | M0-12 |
| `capture-points` | `capture-points.v1` | M0-13 |
| `dispatch` | `dispatch.v1` | M0-13 |
| `checkpoint-map` | `checkpoint-map.v1` | M1-15 |
| `numerics` | `l0-numerics.v1` | M0-14 |
| `moddb` | `l0-moddb.v1` | M1-06 |
| `l1-parse` | `l1-parse.v1` | M1-12 |
| `l2-nodes` | `l2-nodes.v1` | M1-12 |
| `l3-items` | `l3-items.v1` | M2-27 |
| `tolerance` | `tolerance.v1` | M0-07 |
| `oracle-requests` | `oracle-request.v1` (one per line) | M2-33 |
| `l6-ops` | `l6-ops.v1` | M3-20 |
| `replay` | `replay.v1` | M3-21 |
| `dump-manifest` | `dump-data-manifest.v0` | M1-01 |

## 1. Directory layout

```
harness/
  pob.lock.toml                 # §2
  scripts.toml                  # allowlist: script name → argument schema, batch|live, meta inputs (§2)
  producers.toml                # every artefact producer and the files it writes (§10)
  lua/boot.lua                  # dofile HeadlessWrapper, assert no promptMsg, route print() to stderr
  lua/lib/canon.lua             # canonical encoding (§3)
  lua/lib/trace.lua             # output proxy, call recorder, capture points (§7.1)
  lua/lib/emit.lua              # framed output stream to stdout (§2)
  lua/lib/golden_build.lua      # a fixture's golden files (§5), shared by golden.lua and oracle.lua
  lua/oracle.lua                # live JSON-lines server (§11); client in xtask/src/harness/oracle.rs
  lua/golden.lua lua/scenario.lua lua/trace.lua
  lua/gen_numerics.lua gen_l0.lua gen_luapat.lua gen_l1.lua gen_l1_synth.lua gen_l2.lua gen_l3.lua
  lua/dump_data.lua dump_parser.lua dump_meta.lua
tests/crosscheck/
  fixtures/L4/<id>.toml                 # editable scenario inputs
  fixtures/L5/<id>.xml                  # sanitised, approved builds (§13)
  fixtures/replay/<id>.toml             # promoted L6 repros (§12)
  fixtures-inventory/fixtures.toml      # every fixture id, level, status (active|retired + reason)
  fixtures-inventory/slices/<name>.toml # pinned fixtures, keys, absent keys or L0 record ids per acceptance test (§6)
  fixtures-inventory/instances/<id>.toml # expected capture-instance keys per fixture (§7.5)
  golden/MANIFEST.json                  # LOCKED: pin, digest, harness version, sha256 per file
  golden/L0/{numerics,helpers,moddb,luapat}.jsonl
  golden/L1/{parse,synthetic}.jsonl
  golden/L2/nodes.jsonl
  golden/L3/items.jsonl
  golden/L4/<id>/{build.xml,golden.json,mods.json,trace.json}
  golden/L5/<id>/{golden.json,mods.json,trace.json}
  golden/geometry/edges.jsonl           # tree connectors PoB draws (M4-02); `gen_geometry` → `geometry install`
  baseline/<mode>/<level>.tsv           # ratchet records (§9)
  meta/writers.toml                     # all observed writers per key, from traces (§7)
  meta/dispatch.toml                    # PoB dispatch contract, from traces (§7)
  meta/capture_points.toml              # PoB capture points: call boundaries and line anchors (§7)
  meta/checkpoint_map.toml              # PoB capture points ⇄ our checkpoints/stages, many-to-many (§7)
  meta/stages.static.toml               # static scan helper, freshness only
  meta/headline_keys.toml  meta/parser_sections.toml
  meta/numerics_inventory.toml          # numeric functions and operators PoB's calc path uses (§8.1)
  meta/mechanic_discovery.toml          # generated, pin-specific discovery manifest (PLAN M5-01)
  meta/mechanics.toml                   # fixture mechanics → cases (§4); M5-01: entry → supported | deferred | non-mechanic
  meta/pin_divergences.toml             # known differences from PoB at the pin, re-measured on a bump (pin-divergences.v1; format in its header; ADR-0003 §7)
  selftest/                             # synthetic expected/actual corpus for the gate self-test (§14)
  numerics-exceptions.toml  tolerance.toml  known-divergences.toml   # LOCKED
  schema/*.json  schema/landed.toml     # landed.toml: example owners whose schemas must exist (preamble)
.cache/harness/<script>/                # batch script outputs (§2), for example
  gen_numerics/<fn>.jsonl               #   the numerics corpus, one file per function or operator (§8.1)
```

**Locked paths.** The locked (protected) paths are exactly the CODEOWNERS paths listed in
[ADR-0005 §3](../adr/0005-repo-ci-quality-gates.md); that list is the only definition. Under
`tests/crosscheck/` it covers `golden/`, `fixtures-inventory/`, `meta/`, `selftest/`, `schema/`,
`acceptance/` (the L3 ratchet, §8.3), `fixtures/L3/` (the L3 paste corpus) and the three policy
files. Changes need an **inventory approval** bound to the exact head SHA
(§14.3), checked by the guard (`cargo xtask guard`) in the protected gate. The guard also treats
an ancestor of a locked path (for example a file named `harness`) as locked, and rejects any
added or changed symlink or submodule. Git counts no lines for a binary change, so the guard
allows binaries only where they are expected: the root `data/`, images under `__screenshots__/`,
and the self-hosted web fonts (`.woff2` and `.ttf` files under `apps/web/public/fonts/`). The
fonts are committed, with their licences, so the web build downloads nothing. Any other binary
change is an error.

## 2. Pin and container invocation

<!-- example: id=pin schema=pob-lock.v1 owner=M0-04 -->
```toml
schema = "pob-lock.v1"
repo = "https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2"
commit = "0ed218c5477844352ee8b1465ae895a64245a6e1"
image = "ghcr.io/pathofbuildingcommunity/pathofbuilding-tests@sha256:171dc3da232b8c874882e4ae3b3aa4a6e130a6c9450a31904b312435a6bf5daf"
harness_version = 1
tree_version = "0_5"
```

`xtask harness run <script> [args…]` builds each argv **as a vector**. There is no `sh -c` and
no string interpolation. A run is `docker create`, then `docker start -a <name>` (`-a -i` for
live). There are two shapes, chosen by the script's `kind` in `scripts.toml`, plus the selftest
shape.

**Common part** of `docker create`:

```
docker create --rm --name tc-harness-<pid>-<nanos> --label tc-harness.owner=<pid> --init
  --network none --read-only --tmpfs /tmp:rw,size=512m,mode=1777
  --memory 3g --pids-limit 256 --cpus 2 --security-opt no-new-privileges --cap-drop ALL --user 65534:65534
  -e HOME=/tmp -e LUA_PATH=../runtime/lua/?.lua;../runtime/lua/?/init.lua;/harness/lua/?.lua;;
  --mount type=bind,source=<pob-checkout>/src,target=/pob/src,readonly
  --mount type=bind,source=<pob-checkout>/runtime/lua,target=/pob/runtime/lua,readonly
  --mount type=bind,source=<repo>/harness/lua,target=/harness/lua,readonly
  --mount type=bind,source=<staged-in>,target=/in,readonly
```

- The container exists once `docker create` returns, so the host can always remove it by
  `--name`. Killing the `docker start` client alone does not stop the container.
- `--label` names the creating process. Before creating a container the runner removes
  `tc-harness` containers whose owner process is gone.
- `--mount … readonly` fails if a source is missing, where `-v` would create it.
- `--init` makes PID 1 an init process that forwards signals and reaps children.
- Every run stages the lock's pin (the object goldens record as `pob`, §5.1: `commit`, `image`,
  `harness_version`, `tree_version`) at `/in/pob.json`. The name is reserved: an input staged
  there fails the run. `harness/lua/lib/latest_tree.lua` fails a script whose PoB latest tree
  differs from the pinned `tree_version`.

**Batch** (`kind = "batch"`): common part, then
`-w /pob/src <image> timeout -s KILL <limit> luajit /harness/lua/<script>.lua <arg>…`. stdin is
`/dev/null`. That alone does not make a startup prompt fail: `io.read` returns `nil` and
HeadlessWrapper returns half-initialised. `boot.lua` therefore replaces `io.read` while PoB starts,
so a prompt raises an error, and asserts afterwards that there is no `promptMsg`.

**Live** (`kind = "live"`, only `oracle`): common part, then
`-w /pob/src -i <image> timeout -s KILL <session> luajit /harness/lua/oracle.lua`. stdin stays open
and carries only JSON lines (§11). When the host goes away, stdin reaches EOF and the oracle exits.

**Selftest** (`xtask harness selftest`): common part plus
`--mount type=bind,source=<pob-checkout>/spec,target=/pob/spec,readonly` and the same for
`.busted`, then `-w /pob <image> timeout -s KILL <limit> busted --lua=luajit -o plainTerminal`. It
must report 1035/1035 at the pin.

`timeout` is the image's BusyBox applet. For batch and selftest, `<limit>` is the host timeout plus
30 s, so it fires only if the host died. For live, `<session>` is the script's `session_secs` in
`scripts.toml` (default 3600), the longest a session may last.

**No writable host mount.** Outputs are not written to a host directory. A batch script writes
its files through `lib/emit.lua`, which streams them to stdout as framed records, and the host
writes them itself, as the invoking user. Logs go to stderr, capped at 16 MiB.

The stream is a sequence of records, each starting with a header line of ASCII fields separated by
single spaces and ended by `\n`, at most 1024 bytes:

```
file <len> <sha256> <path>\n<len raw bytes>
…
end <count>\n
```

- `<len>` and `<count>` are decimals without sign or leading zeros; `<sha256>` is 64 lowercase
  hex digits of the content.
- `<path>` is relative to the repository root, at most 512 bytes and 16 components. Components are
  separated by `/`, at most 255 bytes over `[A-Za-z0-9._-]`, and not empty, `.`, `..` or `.git` in
  any case. It must lie under one of the directories the script declares in `outputs` in
  `scripts.toml`, which follow the same rules and must lie under `.cache/harness/`.
- The file name is `<stem>.<ext>` with `<ext>` one of `json`, `txt`, `bin`, `toml`, `csv` or
  `jsonl`, so no output can be a file git reads (`HEAD`, `config`, `objects/…`).
- Each path appears once, and no path is a directory of another.
- `end` is the last record: `<count>` equals the number of `file` records, and EOF follows it.

The host reads the stream with **caps** of 64 MiB per file, and 2 GiB (headers included) and
10,000 files per run. Each file is staged, while its sha256 is checked, as a new file (`create_new`,
`O_NOFOLLOW`) in a fresh mode-0700 directory under `.cache/staged`. A violation, a truncated stream
or a missing end record kills the container. On any of them, or when the script fails, every
staged file is discarded and nothing is written. Only after the run exits successfully does the
host check every destination (no directory on the way may be a symlink, and an existing
destination must be a regular file). It then creates the missing directories and moves each
staged file to a hidden `.tc-<pid>-<n>` in its destination directory; if any move fails, the moved
files and the created directories are removed and nothing has changed. Finally each hidden file is
renamed to its name in the same directory, replacing the old file atomically. SIGINT and SIGTERM
wait until the commit is done. Hidden files left by a commit killed with SIGKILL are removed, under
the script's output directories, at the start of its next run once their process is gone. After the
renames have succeeded, every other regular file in a directory the run wrote into, or below one,
is removed, so a file the script no longer writes does not outlive the run, while another run's
directory (another fixture's `golden/L4/<id>/`) stays; a failed commit removes nothing.
This never follows a symlink, skips an output directory reached through one, never touches a path
outside the output directories, and leaves hidden `.tc-` files to the sweep above. Output file
names may not start with `.`, so no output can be taken for such a hidden file. `harness run`
prints the written paths, one per line. Two runs of the same script at once are not supported:
each one's commit removes the files the other has just written.

This removes both the unbounded output directory and the UID 65534 ownership problem. The
remaining UID requirement is that the read-only mounts are world-readable; the runner checks this
before starting and fails with a clear message.

**Argument rules.**

- `<script>` must be a key in `harness/scripts.toml`.
- Each argument is validated against that script's schema:
  - an ID matches `^[a-z0-9][a-z0-9._-]{0,63}$`;
  - a path is relative to `tests/crosscheck/fixtures` and is passed as `/in/<path>`;
  - a fixture is a path, as above, to an L4 fixture named `<id>.toml`. The host validates it
    (§4.1) and stages its JSON form instead of the file, as `/in/<path>` with `.toml` replaced
    by `.json`;
  - a fixture set is the level `L4`. The host validates every active L4 fixture of
    `fixtures-inventory/fixtures.toml` and stages their JSON forms, one per line in id order, as
    `/in/L4.jsonl`;
  - an integer is within the stated bounds.
- A batch script may also list `meta` files from `tests/crosscheck/meta/`, each as
  `{ file = "<id>.toml", schema = "<schema>" }`. The host parses each one, requires its `schema`
  field to be that schema, validates it against `tests/crosscheck/schema/<schema>.json` and stages
  it as compact JSON, members in key order, at `/in/meta/<id>.json`. The `trace` script reads its
  capture points this way, pinned to `capture-points.v1` (§7.1).

**Run environment.**

- Input files are staged into a fresh directory under `.cache/staged` in the repository, mounted
  read-only at `/in`. A path argument must resolve inside `tests/crosscheck/fixtures` after
  symlinks, and it is opened with `O_NOFOLLOW`. Staged directories of processes that are gone are
  removed.
- Before every run the host re-verifies the PoB checkout (HEAD, no modified, untracked or ignored
  file, no symlink in a mounted path) and refuses a mount source that is or passes through a
  symlink.
- The host enforces a wall-clock timeout (default 600 s for batch; 30 s per request for live,
  armed before the request is written) and removes the container when it expires, when a byte
  cap is hit, or on SIGINT/SIGTERM, which also removes the staged directories.
- Byte caps: stderr 16 MiB; batch stdout is the framed stream above; the selftest's stdout
  64 MiB; in live mode the §11 limits of 4 MB per request and 32 MB per response, and 1 GiB of
  oracle output per session. Each live response must be one JSON object whose `request_id` equals
  the request's; anything else kills the container.
- Container stderr, and selftest output quoted in an error, reach the terminal without control
  characters other than newline and tab.
- No credentials, tokens or repository checkout are mounted.

**Smoke tests.** M0-04: a batch `hello` round trip and a live `hello` request/response, both under
the full flag set above. M0-20: `hello` writes its JSON through the framed stream, and
`emit_test` writes a text file, all 256 byte values and an empty file, which must be reproduced
exactly. The rejections (an oversized file or run, a `../`, absolute or undeclared path, a sha256
mismatch, a truncated stream or missing end record, duplicate paths) are unit tests of the host
reader against byte fixtures, each checking that nothing is written.

## 3. Canonical encoding (`canon.lua` ⇄ `tc_core::canon`)

### 3.1 Leaf values

| Lua value | Encoding |
|---|---|
| finite number other than 0 | JSON number, `%.17g` |
| `+0` | `0` |
| `-0` | `{"$f":"-0"}` |
| `+inf`, `-inf`, NaN | `{"$f":"inf"}`, `{"$f":"-inf"}`, `{"$f":"nan"}`. NaN payload and sign are **not** preserved and are not contractual |
| boolean, string | JSON boolean, string. Strings are written byte-for-byte except for the escapes below; invalid UTF-8 is an error |
| empty table | `{"$t":"empty"}`. Lua cannot tell an empty array from an empty object, so there is exactly one explicit shape |
| function | `{"$fn":"<file relative to PoB src/>:<linedefined>","key":"<stable key>"}` |

These byte rules are binding on both sides:

- **Compact output.** No whitespace anywhere: no space after `:` or `,`, and no newline.
- **String escapes** (RFC 8785 §3.2.2.2). They apply to every JSON string, including encoded keys,
  typed paths and the strings inside `$fn`:
  - `"` becomes `\"` and `\` becomes `\\`;
  - U+0008, U+0009, U+000A, U+000C and U+000D become `\b`, `\t`, `\n`, `\f` and `\r`;
  - every other character from U+0000 to U+001F becomes `\u00xx`, with lowercase hex (`\u001b`);
  - every other character is written raw, including `/`, U+007F, U+2028, U+2029 and all
    non-ASCII text.

### 3.2 Table keys

- A string key is encoded with escapes, applied in this order:
  1. `~` becomes `~0`;
  2. `/` becomes `~1`;
  3. a leading `#` becomes `~2`;
  4. a leading `$` becomes `~3`.
- An integer key `k` (with `|k| <= 2^53`) is encoded as `#k`, where `k` is plain decimal: an
  optional `-`, then digits with no leading zero and no `+`. Zero is `#0`; a key of `-0` is the same
  table slot and is also written `#0`. `#-0`, `#01` and `#+1` are never produced, and the decoder
  rejects them.
- Any other key type is an **encoding error** (fail closed): a non-integer number, a boolean or a
  table.

### 3.3 Nested form

This form is used for data, mods and `mods.json`.

- A table whose keys are exactly `1..n` (`n ≥ 1`) is a JSON array, in index order.
- Any other non-empty table is a JSON object with encoded keys, sorted by the UTF-8 bytes of the
  §3.2-encoded key, before JSON string escaping. For example, the key U+0001 (written `\u0001`)
  sorts before a tab (written `\t`), and `a"` (written `a\"`) sorts before `a#`.

### 3.4 Flattened form

This form is used for outputs, checkpoints and comparisons.

- The result is an object that maps a **typed path** to a leaf.
- A path is the concatenation of `/`-prefixed encoded keys, for example `/MainHand/PhysicalMin`,
  `/SkillDPS/#1/dps`, `/a~1b` (string key `a/b`) and `/~21` (string key `#1`).
- Paths are sorted by the UTF-8 bytes of the path (the §3.2-encoded keys joined with `/`), before
  JSON string escaping, as keys are in §3.3.
- An empty table appears as a leaf `{"$t":"empty"}`.
- The root is always a non-empty table, because outputs always are. A leaf or an empty table at
  the root has no flattened form: encoding fails closed, and a decoder rejects a document that is
  not a non-empty JSON object.
- A leaf is never a non-empty array or object. A decoder rejects:
  - a path that is not `/` followed by keys encoded as in §3.2 (the empty path included);
  - a path whose nested table would break the depth limit of §3.6: `k` keys nest `k` levels, and
    a leaf that is a marker object adds one more, so a path allows at most 127 keys, or 126 with a
    marker leaf. Flattened and nested decoding therefore accept exactly the same tables;
  - a path that runs through a leaf, or a leaf at a path that other paths run through (`/a` and
    `/a/b` together, even when `/a` is `{"$t":"empty"}`);
  - the same path twice.
- Decoding rebuilds the nested table in its canonical shape: a table whose paths give it exactly
  the keys `1..n` is an array.

The encoding is reversible and collision-free. Tests in `canon` cover each collision case in both
directions, Lua → Rust → Lua: `"1"` vs `1`, `"#1"`, `"a/b"`, `"~"`, `"$f"`, `{}` nested at depth,
mixed array and hash tables, `-0`, and keys near 2^53.

### 3.5 No `pairs()` order

- A list emitted from a hash table, such as a set of names, is built from **sorted keys**.
- Mod lists in `mods.json` are sorted by their **complete canonical nested encoding**: name, type,
  value, flags, keywordFlags, source and the full tag list. Sorting compares bytes of the encoded
  form.
- A sequence whose order is semantically significant (the 1..n arrays of PoB, tag lists in a mod,
  call sequences) is **never re-sorted**. There are two exceptions. The first is the writes of one
  trace segment, whose order between keys is PoB's `pairs()` order and carries no meaning (§7.2).
  The second is the mods of a layer in a trace.v2 state capture. That state is an input to a
  block, not a result, and §7.6 shows why sorting it can never make a slice pass on a value PoB
  did not compute.
- If such a sequence is unstable across runs, the reproducibility check (§10) reports it. It goes
  to an investigation task and is never blessed by sorting. §7.6 is the result of one such
  investigation. It sorts an input only. Every result stays unsorted and under `repro`.
- Canon never makes `pairs()` order observable **in our encoding**. PoB's own *computation* can still
  depend on `pairs()` order (for example full parser ties). Such results are captured by the rule in
  §8.4, not hidden.

### 3.6 Decoding and limits

These rules bind both codecs (`tc_core::canon` and `canon.lua`):

- **Accepted spelling.** A decoder accepts any valid JSON spelling of a canonical value: any
  whitespace, any key order, any JSON spelling of a number (parsed correctly rounded to the nearest
  double, ties to even) and any JSON string escape (`\/`, `\uXXXX`). Re-encoding gives the
  canonical bytes, so a byte comparison detects a non-canonical file.
- **Rejected structure** (fail closed):
  - input that is not JSON: a syntax error, invalid UTF-8, a lone surrogate escape, a number
    outside the double range or trailing data;
  - `null`, `[]` and `{}`;
  - an object whose keys are exactly `#1..#n` (that table is an array);
  - a key that the §3.2 encoder cannot produce: a raw `/`, a `~` not followed by `0` or `1` (or by
    `2` or `3` in first position), a leading `$`, or a `#k` that is not plain decimal;
  - `#k` with `|k| > 2^53`;
  - two keys that decode to the same table key;
  - an object with a `$`-prefixed key that is not exactly one marker of §3.1 (`$fn` needs exactly
    the two string fields `$fn` and `key`).
- **Depth limit.** Depth counts JSON containers: the top-level array or object is level 1, and
  every array or object inside it adds a level, marker objects (`$f`, `$t`, `$fn`) included. A
  decoder rejects any container deeper than level 127 (`tc_core::canon::MAX_DEPTH`) as too deep,
  not as a syntax error. Encoders do not check depth, so a deeper table encodes but does not
  decode; no PoB data comes near it.
- **Underflow.** A number literal whose magnitude rounds to zero, such as `1e-400`, decodes as `0`
  (`-0` when it is negative). Only a literal that overflows to ±inf is rejected.
- **Cycles.** A table that contains itself at any depth is an encoding error. A table reached
  twice through different parents is not a cycle and encodes at each occurrence.
- **String order.** Encoders compare raw bytes when they sort keys and paths. LuaJIT's `<` on
  strings does this; PUC Lua's `<` uses `strcoll` and does not.
- **Error kinds.** Accepting or rejecting an input is binding on both implementations; the kind
  of error is not. When an input breaks several rules, either implementation may report any of
  them.

## 4. L4 scenario fixture (`fixtures/L4/<id>.toml`)

<!-- example: id=fixture-l4 schema=fixture-l4.v1 owner=M0-10 -->
```toml
schema = "fixture-l4.v1"
id = "life-inc-from-tree-warrior-l50"
description = "Base life at level 50 plus one increased-maximum-Life small node"
mechanics = ["life.base", "life.inc"]
attribution = ""

[character]
class = "Warrior"
ascendancy = ""
level = 50

[tree]
nodes = [12345]

[config]
custom_mods = "+50 to maximum Life\n"

[config.input]
enemyIsBoss = "None"

[[items]]
raw = "Rarity: RARE\nTest Chest\nGarment\n+30 to maximum Life\n"

[[skills]]
paste = "Fireball 20/0  1"
main = true
full_dps = true

[[expect_collection.SkillDPS]]
group = 1
skill_id = "FireballPlayer"
```

- Every field above is required except `main` and `full_dps`, which default to `false`, and
  `expect_collection`. At most one skill is `main`. `full_dps` puts the skill's group in PoB's
  Full DPS (`includeInFullDPS`), which is what fills `/SkillDPS`. `ascendancy = ""` means none.
  `config.input` maps PoB config option names to their values. The file name is `<id>.toml`.
- `attribution` is empty for a fixture written here. A fixture ported from one of Path of
  Building's own tests names its source, licence, test and commit:
  `Path of Building Community (PoE2), MIT licence: spec/System/TestDefence_spec.lua, "<test
  name>", at 868135ae`. A port builds the state the test checks, through the fixture's fields; its
  comment says what it leaves out.
- `mechanics` names the mechanics the fixture exercises. `meta/mechanics.toml` (schema
  `mechanics.v1`) maps each id to its task and its cases: every fixture that names it, each with a
  control fixture whose PoB output differs. A test checks the mapping against the goldens; PLAN
  M5-01 extends the file with the discovery manifest.
- `expect_collection` holds a projection test's hand-written identities (§5.1), in PoB's
  insertion order: a `SkillDPS` entry is `group` and `skill_id` (with `part` for a skill part) or,
  for a named entry, `name = "Best Ignite DPS"`; either kind adds the `trigger` and `source` PoB
  writes for it (`source = "Fireball"`), and leaving them out asserts PoB writes none; a `Hand` entry is `hand = "MainHand"` or
  `"OffHand"`, a hand table the main skill fills, with `MainHand` first when both are listed. The
  harness ignores the field; it is part of the input hash like every other field.
- `scenario.lua` builds the scenario through PoB's own API, in this order, after `newBuild()`:
  class, ascendancy, level, tree nodes (in the listed order), tree variants, config, items,
  skills. Anything PoB does not recognise is an error, never a silent skip:
  - an unknown class, ascendancy, node, config option or gem;
  - a config value its PoB control cannot hold: a `check` takes a boolean, a `list` one of its
    values, a `text` a string, a `count` a non-negative integer, an `integer` or
    `countAllowZero` an integer, and a `float` a non-negative number;
  - a non-blank `custom_mods` line that PoB's parser does not parse completely (no mods, or an
    unparsed remainder);
  - an item PoB cannot parse, an item mod line (implicit, explicit, enchant or rune) with an
    unparsed remainder, or an item PoB does not equip in any slot. **Jewels are rejected** in
    `fixture-l4.v1`; socketed jewels come with a later fixture version;
  - a tree node that is not adjacent to the tree allocated so far. PoB's pathfinder breaks ties
    between equal-length paths by `linkedId` order, which varies between processes (§15), so a
    fixture lists every node it allocates, each next to an earlier one or to the start. After
    allocation, the allocated set must be exactly the listed nodes plus the class and ascendancy
    start nodes.
- `items[].weapon_set`, optional (1, 2 or 3), is the weapon set shown while PoB equips the item,
  so a weapon goes into that set's slots. The set shown before is restored afterwards. Without the
  field, PoB equips the item with that set shown.
- `tree.raw`, optional, lists nodes the saved XML holds without pathing, as a hand-edited or
  imported node list does: `{ id = <node>, weapon_set = 0 | 1 | 2 }`, `weapon_set` defaulting
  to 0. `scenario.lua` marks them allocated, in order, after the build is complete and just
  before it is saved, so only the saved XML has them. The load then prunes every one that has no
  path to a start node (`PassiveSpec:BuildAllDependsAndPaths`), which is what such a fixture
  tests. An unknown or already allocated node is an error.
- `tree.variants`, optional, picks the option of a multiple-choice variant node:
  `{ node = <node>, effect = <effect id> }`. Allocation gives a variant node its first option;
  right after `tree.nodes` are allocated, and before config, `scenario.lua` switches each listed
  node in order (`PassiveSpec:SwitchVariantNode`), then rebuilds the tree
  (`BuildAllDependsAndPaths`), as PoB's variant popup does for an allocated node. The save writes
  each switch as a `VariantOverride`. Afterwards the allocated set must still be exactly the
  listed nodes plus the start nodes. These are errors: an unknown node, a node that is not
  allocated, a node listed twice, and a node or effect that `SwitchVariantNode` rejects. A
  requirement node of a non-default option goes in `tree.raw`, since nothing can path to it
  before the switch.
- `skills[].enabled`, optional and `true` by default, disables the pasted group when `false`.
  `skills[].main_active_skill`, optional and 1 by default, sets the group's `mainActiveSkill`,
  from 1. Both are set right after the group is pasted, before the build is calculated. PoB clamps
  the main group's `mainActiveSkill` to its active skills on every calculation and keeps the
  clamped value, so a value above that count survives only on a group that is never the main
  group during the build.
- `skills[].stat_set`, optional and 1 by default, picks the stat set of the group's first gem,
  from 1, for the main calculation and the calcs tab, as PoB's stat set dropdowns do. It is set
  once PoB has resolved the group's gems; the save writes it as the gem's `StatSetIndex` and
  `StatSetCalcsIndex`. A stat set the gem's granted effect does not have is an error.
- `save`, optional, holds state that only the saved XML has: `main_socket_group` (0 to 100), the
  build's `mainSocketGroup`, which may name no group, and `weapon_set` (1, 2 or 3), the active
  item set's weapon set. `scenario.lua` sets them after `tree.raw` and just before the build is
  saved, so the build is never calculated with them before the save; the load then reads them
  as it reads a hand-edited or imported build, clamping the main socket group to the saved
  groups.

### 4.1 JSON form, input hash and inventory

- **JSON form.** The host converts a fixture's TOML to JSON and validates it against
  `fixture-l4.v1`. TOML integers must lie within ±2^53. The fixture's **canonical form** is the
  nested canon encoding (§3.3) of that table, so an empty array or table becomes
  `{"$t":"empty"}`.
- **Input hash.** `input.sha256` in a fixture's goldens is the sha256 of its canonical form.
  Comments and formatting are therefore not part of a fixture's identity.
- **Staged file.** For a `fixture` argument (§2) the host stages the canonical encoding of
  `{fixture = <the fixture>, pob = <pin>}`, where `<pin>` holds `commit`, `image` (the digest
  only, `sha256:<hex>`), `harness_version` and `tree_version` from `harness/pob.lock.toml`. The
  container cannot read the lock file, so the scripts copy `pob` from here into their goldens.
- **Inventory.** `fixtures-inventory/fixtures.toml` lists every fixture once:

  ```toml
  schema = "fixtures.v1"

  [[fixture]]
  id = "empty-warrior-l1"
  level = "L4"
  status = "active"

  [[fixture]]
  id = "old-fixture-l1"
  level = "L4"
  status = "retired"
  reason = "superseded by empty-warrior-l1"
  ```

  `status` is `active` or `retired`, and a retired fixture needs a `reason`. Unknown fields and
  duplicate ids are errors. `trace_state = true` opts a fixture into state capture: its trace
  captures the state its injection points list (§7.4), and is `trace.v2`. Every other fixture's
  trace captures output only and stays `trace.v1` (§7.1).

## 5. Build golden files

### 5.1 `golden.json` (schema `golden-build.v1`)

<!-- example: id=golden-build schema=golden-build.v1 owner=M0-10 -->
```json
{
  "schema": "golden-build.v1",
  "pob": {"commit": "0ed218c5477844352ee8b1465ae895a64245a6e1", "image": "sha256:171dc3da232b8c874882e4ae3b3aa4a6e130a6c9450a31904b312435a6bf5daf", "harness_version": 1, "tree_version": "0_5"},
  "input": {"id": "two-skill-fulldps-l90", "level": "L4", "sha256": "0000000000000000000000000000000000000000000000000000000000000000"},
  "main_skill": {"group": 1, "skill_id": "FireballPlayer", "part": null},
  "actors": {
    "player": {"output": {
      "/ChaosInoculation": false,
      "/FireResist": -50,
      "/Life": 1234,
      "/MainHand/PhysicalMin": 2.5,
      "/SkillDPS/#1/count": 1, "/SkillDPS/#1/dps": 812.5, "/SkillDPS/#1/name": "Fireball",
      "/SkillDPS/#2/count": 1, "/SkillDPS/#2/dps": 0, "/SkillDPS/#2/name": "Best Ignite DPS", "/SkillDPS/#2/source": ""
    }},
    "minion": null
  }
}
```

- Outputs are in flattened form (§3.4). A collection such as `SkillDPS` appears as `#n` entries in
  PoB's insertion order. A field PoB did not set is **absent**, which differs from `0`: entry `#1`
  above has no `source`, entry `#2` has `dps = 0`.
- **Requirement sources.** In `/ReqStrItem`, `/ReqDexItem` and `/ReqIntItem`
  (`CalcPerform.lua:2190` at `868135ae`) PoB stores the entry of the item or gem that sets the
  highest requirement, a table that refers back to itself. The golden writer and the trace
  (`lib/output_identity.lua`) hold its identity instead: `{source = "Item", slot = <slot name>}`,
  `{source = "Gem", skill_id = <granted effect id>}` or `{source = "Support Gems"}`, so the
  golden has `/ReqStrItem/source` and `/ReqStrItem/slot`. Any other source is an error.
- **Actors.** `player.output` is PoB's main player output after the build's calculation, without
  its `Minion` table. `minion` is `{"output": …}` holding that table, PoB's minion output, or
  `null` when the main skill has no minion. An output with no keys has no flattened form, so it
  is an error (§3.4).
- **Main skill.** `group` is the build's main socket group index, `skill_id` the granted effect id
  of the main active skill and `part` its selected skill part; `skill_id` and `part` are `null`
  when PoB has none.
- **Bytes.** The file is compact JSON with no trailing newline. Members appear in the order of the
  example, at every level. Strings and numbers are canon leaves (§3.1) and each `output` is the
  flattened encoding (§3.4), so the same build always gives the same bytes.
- Collection identity, ordering and **closure** are declared in `crates/core/stats/outputs.toml`
  (ADR-0001 §2). A prefix declared `closed = true` (for example `/SkillDPS`, `/MainHand`) admits no
  path PoB does not produce; an open prefix only produces advisory differences for extra paths.
- **Projection tests** are forward tests: entries are identified **independently of the golden**,
  from the fixture's declared expectations (for example
  `[[expect_collection.SkillDPS]] group = 1, skill_id = "FireballPlayer"` in PoB's insertion order),
  built as typed values, and projected; the resulting paths, order and identifying fields (`name`,
  `count`, `trigger`, `skillPart`) must equal the oracle's at each index. A round trip alone is not
  enough, because it can hide reciprocal indexing errors and cannot recover identity that the
  output omits. Identity is a label, not a key: PoB inserts one `SkillDPS` entry per Full DPS
  group (`Calcs.lua` `mergeFullDPSPass`), so two entries may share an identity, and entries are
  compared by index, never matched by identity.

### 5.2 `mods.json` (schema `golden-mods.v1`)

- Per actor, it holds the **layered** modDB right after `calcs.initEnv`: each DB with its parent
  link, and each name's mods in **insertion order**. Order is significant here and is not sorted.
- It also holds the sorted multiset view (§3.5) as a separate field.
- The multiset comparison is a **check**, not proof of equivalent ModDB state. ModDB semantics are
  proven at L0 (§8.2).
- **Shape.** The file is the nested canon encoding (§3.3), with no trailing newline, of:

  ```toml
  schema = "golden-mods.v1"
  input = { id = "empty-warrior-l1", level = "L4", sha256 = "<as in golden.json>" }

  [actors.player]
  layers = [{ mods = { Life = [{ name = "Life", type = "BASE", value = 12, flags = 0, keywordFlags = 0, source = "Base" }] } }]
  sorted = [{ name = "Life", type = "BASE", value = 12, flags = 0, keywordFlags = 0, source = "Base" }]
  ```

  - `actors` holds `player` and `enemy`. The environment is a fresh
    `calcs.initEnv(build, "MAIN")` of the build loaded from `build.xml` (§5.4), built after the
    golden outputs.
  - This is the state **after `initEnv`**, for debugging setup and parsing; it is not the final
    state after `calcs.perform`. Minion ModDBs only exist after `perform`, so `mods.json` v1 has
    no `minion`.
  - `layers[1]` is the actor's own DB and each following layer is the parent of the one before,
    up to the DB without a parent.
  - A layer's `mods` is the DB's table from mod name to that name's mods, in insertion order. A
    mod is PoB's mod table as it is: its tags are its integer keys `#1..#n`, in order, and a
    field PoB did not set (some mods have no `source`) is absent.
  - `sorted` holds every mod of every layer, sorted by `canon.sort_mods`.
  - Empty tables follow §3.1: a DB without mods has `mods = {"$t":"empty"}`, and so on.
  - **Known risk.** PoB adds rune-slot mods by `pairs()` over a table with string keys, so their
    insertion order, and with it the order inside a layer, can depend on the per-process string
    seed (§15). The reproducibility check (§10) is what detects it; nothing here re-sorts it.
    If `repro` ever reports it, the canonical order of §7.6 extends to `mods.json` layers and to
    the setup-mods record, as a schema version change.
- **What a setup-mods record compares (§9.5).** For each actor of `actors`, the enemy included,
  the layer count and every layer's `mods`, byte for byte in canon: each name's list in insertion
  order, with no normalisation. Where PoB's order comes from `pairs()` over integer keys, as the
  tree nodes' order does (`CalcSetup.lua:427`), it is deterministic, and the engine reproduces it
  (design note 0003 §3.3). `sorted` is not compared: it follows from `layers`.

### 5.3 `trace.json`

Defined in §7.

### 5.4 `build.xml`, regeneration and `MANIFEST.json`

- **`build.xml`** is the XML PoB writes for the built scenario (`build:SaveDB`), byte for byte.
  The framed stream (§2) allows no `.xml` output, so the container emits it as `build.xml.txt`
  and the host renames it when it copies the goldens.
- **The `golden` script** (`cargo xtask harness run golden L4/<id>.toml`, argument type
  `fixture`) builds one fixture, saves it as `build.xml`, loads that XML into a fresh build
  through PoB's normal load path (`loadBuildFromXML`), and emits `build.xml.txt` and the loaded
  build's `golden.json` and `mods.json` under `.cache/harness/golden/L4/<id>/`. Nothing it writes
  is committed directly.
- **The goldens describe the loaded build.** The engine's input is the committed `build.xml`, so
  the oracle is given the same input: whatever a load changes is part of the goldens. Custom mods
  move into the `Default` block (source `Custom:Default`), and the tree is allocated in the load's
  order, which decides the order of tree mods (design note 0003 §3.3, §6). The `trace` script
  traces the same loaded build (§7.1).
- **Regeneration** (`cargo xtask crosscheck regen --level L4`) is a maintainer action. It runs the
  container producers `golden` and `trace` (step 1) and then the two host producers of §10:
  `cargo xtask crosscheck install --level L4` (steps 2 and 3) and `cargo xtask crosscheck manifest`
  (step 4), each of which can also run alone:
  1. it clears `.cache/harness/golden/` and runs `golden` once per `active` L4 fixture of
     `fixtures-inventory/fixtures.toml`, in id order, then does the same with
     `.cache/harness/trace/` and `trace` (§7.1);
  2. `install` validates the cached output of every active L4 fixture: `golden.json` against
     `golden-build.v1` and `mods.json` against `golden-mods.v1`, both in their exact canonical bytes
     (§5.1, §5.2); in both, `input` must name the fixture with the sha256 of its canonical form
     (§4.1), and `pob` must equal the pin; `build.xml` must start with PoB's XML header. The
     fixture's `trace.json` must validate against the trace schema it names (`trace.v1`, or
     `trace.v2` for a fixture opted into state capture) and name the same input; its
     `capture_points` must be the sha256 of the capture points the host would stage now for that
     fixture (§7.1), and each
     capture must be at a point they declare, so a trace cached before a capture-point change is
     refused; and the traced `golden.json` beside it must equal the `golden.json` being installed
     byte for byte. Otherwise the trace, and with it the whole install, is refused (§7.2);
  3. only when every fixture passed, it checks that no directory on the way to
     `tests/crosscheck/golden/L4/` is a symlink and that the directory holds nothing but fixture
     directories of regular files, then writes each file (`build.xml`, `golden.json`,
     `mods.json`, `trace.json`) to a new temporary file beside it and renames it into place, and removes the directories of fixtures that are no longer active;
  4. `manifest` writes `golden/MANIFEST.json` last.

  Everything it writes is under locked paths (§1), so a regeneration PR needs an inventory
  approval (§14.3). Goldens are never edited by hand.
- **`golden/MANIFEST.json`** is JSON indented by two spaces, with a trailing newline:

  ```json
  {
    "schema": "golden-manifest.v1",
    "pob": {
      "commit": "0ed218c5477844352ee8b1465ae895a64245a6e1",
      "image": "sha256:171dc3da232b8c874882e4ae3b3aa4a6e130a6c9450a31904b312435a6bf5daf",
      "harness_version": 1,
      "tree_version": "0_5"
    },
    "files": {
      "L4/empty-warrior-l1/build.xml": "<sha256 of the file>"
    }
  }
  ```

  `files` lists every regular file under `golden/` except the manifest itself, by its path
  relative to `golden/`, in byte order. A symlink, any other file that is neither a regular file
  nor a directory, or a name that is not UTF-8 is an error.

## 6. Applicability and slices (`fixtures-inventory/slices/<name>.toml`)

Each acceptance test that claims parity names a slice. A slice pins:

- the fixtures, or for L0–L3 the **record ids**;
- the actors;
- the applicable assertions: required-present keys, exact keys and **required-absent** keys.

<!-- example: id=slice schema=slice.v1 owner=M0-07 -->
```toml
schema = "slice.v1"
name = "M1-19"
mode = ["oracle"]
fixtures = ["life-inc-from-tree-warrior-l50", "empty-warrior-l1"]
actors = ["player"]
keys = ["/LifeUnreserved", "/ManaUnreserved"]
exact_keys = ["/Life", "/Mana", "/Spirit", "/LifeHasOverride"]
absent_keys = ["/Minion", "/ChaosInoculation"]
setup_mods = true
```

An L0 subset is a slice with `records` instead of `fixtures`:

```toml
schema = "slice.v1"
name = "L0-M1"
mode = ["oracle"]
level = "L0"
records = ["moddb#000001", "moddb#000002", "moddbt#limit-001"]
```

Schema `slice.v1`. Any field not listed here is an error.

- **Always:**
  - `schema` is `"slice.v1"`;
  - `name` matches `[A-Za-z0-9][A-Za-z0-9._-]*`;
  - `mode` is a non-empty list, without repeats, of `oracle`, `parser` and `injected`.
    `production` is not allowed: it is never a pass metric (§9.7).
- **Fixture slice:**
  - `fixtures` is a non-empty list of fixture ids, each matching `[A-Za-z0-9][A-Za-z0-9._-]*`;
  - `actors` is a non-empty list, without repeats, of `player` and `minion`;
  - optional `keys`, `exact_keys` and `absent_keys` are lists of typed paths (§3.4), without
    repeats;
  - optional `setup_mods` is a boolean;
  - `injected`, present exactly when `mode` lists `injected`, is a table of the capture points
    the injected run enters and leaves at (§7.4): `entry`, a point id of
    `meta/capture_points.toml`; `exit`, a non-empty list of such ids without repeats; the
    `pass` they belong to; and `hand`, the pass of the entry instances (`skill`, no hand;
    `main-hand`; `off-hand`), present exactly when the entry point takes its hand from the
    offence pass (`hand = "pass"`).
- **Record slice:**
  - `level` is one of `L0` to `L3`;
  - `records` is a non-empty list of non-empty record ids.
- A slice is exactly one of the two forms.
- Keys are explicit typed paths. Globs are expanded when the slice is created; the file stores the
  expansion.
- `exact_keys` are discrete outputs: bools, strings, counts, flags, and values PoB rounds or
  floors to integers (Life, Mana, Spirit, attributes, the primary defences). They are compared
  exactly. Resistances stay in `keys`, under the tolerance comparison: PoB can write them as −0
  (through `modf`), which an exact comparison would tell apart from 0.
- `absent_keys` must be absent in **both** PoB and our output for every listed fixture. The slice
  generator checks that PoB omits them; a key PoB writes cannot be listed. An absent key that names
  a table (`/Minion`) means that no path under it may exist.
- No path is listed twice, in one list or across the three, and no `keys` or `exact_keys` path is
  an `absent_keys` path or under one. A loader rejects such a slice.
- A milestone's applicable set is the union of its slices.

## 7. Runtime trace, capture points, writer map, checkpoint map

### 7.1 How the trace is captured

`lib/trace.lua` instruments the pinned PoB, in trace runs only. The `trace` script
(`cargo xtask harness run trace L4/<id>.toml`, producer `trace`) builds the fixture as `golden`
does, then recalculates it once more under the trace: `wipeGlobalCache()` and one
`calcs.buildOutput(build, "MAIN")`, as `buildMode:OnFrame` does for a changed build. It emits
`trace.json` and the traced `golden.json` under `.cache/harness/trace/L4/<id>/`.

- **Output proxy.** The actors' outputs and their nested record tables are replaced by proxies.
  A proxy is an empty table whose metatable reads from and writes to the real table (its
  shadow), and records every write.
  - `calcs.perform` creates the outputs (`env.player.output = { }`, `CalcPerform.lua:1214`) and
    takes aliases at once (`local output = env.player.output`). So when `calcs.initEnv` returns,
    `env.player` and `env.enemy` get a metatable that makes their `output` field virtual: assigning
    it stores a proxy, reading it returns that proxy. Every alias PoB takes afterwards
    (`local output = actor.output`, `pass.output`, `cfg.skillStats`, `env.minion.output`) is
    therefore the proxy. A new output must be empty, so each value in it comes from a recorded write.
  - Nested **records** (`MainHand`, `OffHand`, `Minion`) are proxied when read. Any other table
    value (`SkillDPS`, the cost warning lists) is a value, recorded whole when it is written.
  - `Minion` holds the main minion's output, so a write below it is the `minion` actor's, with
    its path relative to that table, as in `golden.json` (§5.1).
  - A write record holds the call (`call_seq`), actor, typed path (§3.4), value class (Lua
    type), writer (`<file relative to PoB src/>:<currentline>` of the assigning function, from
    `debug.getinfo`), the function (`<file>:<linedefined>`, its definition site; both are fixed
    positions in the source, unlike Lua's call-site names) and its instance (below).
  - A table value is copied for the replay when its **segment** (§7.2) closes, so filling it
    before the next call is part of the write. PoB fills its cost warning lists so
    (`output[...WarningList] = ... or {}`, then `t_insert`, `Calcs.lua:545–546`, `556–557`).
  - An output belongs to the `calcs.perform` that created it. A write into it while another
    `calcs.perform` runs fails the trace: PoB may reuse minion actors across envs
    (`accelerate.skills`), and a stale proxy must not record into a finished output. Writes after
    the owning `perform` returns (`calcs.buildOutput` adds `SkillDPS`, `Spec:*`) are allowed.
  - **Invisibility.** LuaJIT at the pin is built without Lua 5.2 compatibility, so `__pairs`,
    `__ipairs` and `__len` are ignored: to `pairs`, `next`, `ipairs`, `#`, `rawget`, `rawset`,
    `table.*` and `unpack` a proxy is an empty table (`test_trace` pins this). The trace is valid
    only because PoB applies none of them to a proxied table. Checked at the pin over all of
    `src/`: the calc modules never iterate or raw-access `output`, `MainHand`, `OffHand`,
    `Minion` or a table holding them; the aliases above are only indexed; `copyTable` of a cfg
    holding `skillStats` is shallow; the one in-place change of an output value,
    `t_insert(output[...WarningList])` (`Calcs.lua:546`, `557`), is on a list, which is never
    proxied and is filled in the segment that writes it. `xtask stages scan` re-checks this on
    each pin bump over the calc path (§7.3). Three runtime checks back it:
    the validity check below, a check that every proxy's own table is still empty at the end (a
    `rawset` or `table.insert` into a proxy fails it), and the completeness check.
  - After the run the trace restores the `calcs` table, removes the actor metatables and puts the
    plain output tables back, including every minion's (`env.minion` and each active skill's). A proxy PoB stored elsewhere (`cfg.skillStats`) keeps passing reads
    and writes through without recording.
- **Calls.** The entry points reached through the `calcs` table are wrapped: `calcs.initEnv`,
  `calcs.perform`, `calcs.defence`, `calcs.buildDefenceEstimations`, `calcs.triggers` and
  `calcs.offence`. At the pin, `calcs.perform` calls the others through the table
  (`CalcPerform.lua:3451–3517`), and FullDPS runs `initEnv` + `perform` once per skill from
  `Calcs.lua`. Each call is recorded, in entry order, with its actor, skill, mode and pass:
  - **Pass** comes from the nearest enclosing **driver**, which is wrapped too:
    `calcs.buildOutput` is `main`, `calcs.calcFullDPS` is `fulldps` and `calcs.buildActiveSkill`
    (the per-skill cost cache) is `skill`; a call outside every driver is `none`.
  - **Actor** is the call's actor argument (`player`, `enemy` or `minion` of its env), or null.
  - **Skill** is the granted effect id of the call's active skill argument (`offence`,
    `buildActiveSkill`), else of the actor's main skill, else of `env.player.mainSkill`; null for
    `initEnv` and the drivers, which have no env yet.
  - **Mode** is the call's `mode` argument, else `env.mode`.
  - A call that raises an error which PoB catches fails the trace; at the pin no calc module
    catches errors.
- **Capture points** (`meta/capture_points.toml`, schema `capture-points.v1`) define where state is
  snapshotted. `scripts.toml` lists the file as a `meta` input of the `trace` script, so the host
  validates it and stages it as `/in/meta/capture_points.json` (§2); the trace has no built-in
  points. The schema requires at least one point, and the trace also fails if the staged file
  lists none. For a fixture the inventory does not opt into state capture (§4.1), the host
  stages every point with `state = ["output"]`, so its trace is `trace.v1` and its staged bytes
  do not change when a point gains state. It records the sha256 of the staged bytes as
  `capture_points` in `trace.json`. `trace.new` refuses a point that is neither a `call` nor a
  `line` point, names a function the trace does not wrap, has no `entry` or `exit`, captures
  state other than `output`, or repeats an id. There are two kinds:
  - `call` points: entry or exit of a wrapped call. These are reliable and are the only kind used
    in M1 and M2.
  - `line` points: a `debug.sethook` line hook at a pinned `file:line`, taken at `entry`, before
    the line runs, guarded by a **fingerprint** (sha256 of the source lines `line-2..line+2`,
    each with its line feed). A fingerprint mismatch at a pin bump disables the point, and the
    `trace` script fails, naming the point and printing the new fingerprint. Line points read
    the named locals they list, if any, through `debug.getlocal`; a local that cannot be found
    is an error, never a silent empty value. The point belongs to the innermost traced call and
    takes its actor, skill and pass; it must run inside a call with an actor. Optional `hand` names a listed
    local holding `calcs.offence`'s pass: `Main Hand` and `Off Hand` give the instance's hand,
    `Skill` (a skill with no weapon) none, and anything else fails the trace. LuaJIT's compiled
    code does not call the hook, so while a line point is enabled the trace turns the JIT off
    and flushes the code compiled before it. A point must be on a one-line statement that is no
    loop header (`for`, `while`, `repeat`, `until`) and defines no function, which `trace.new`
    checks against the pinned source and refuses otherwise: LuaJIT reports such lines more than
    once per run of the statement. LuaJIT also reports a line again when a Lua function or
    metamethod called on it (a proxied output read) returns before the line's last instruction,
    so the hook takes a line once until its function reports another line. The trace fails if
    no function of a point's file ran, or if a function holding the point's line returned from
    a later line and the hook never took the line (a function returning before it, as
    `calcs.offence` does for a disabled skill, does not count). Introduced in
    M3-01.

<!-- example: id=capture-points schema=capture-points.v1 owner=M0-13 -->
```toml
schema = "capture-points.v1"

[[point]]
id = "defence.exit"
kind = "call"
fn = "calcs.defence"
when = "exit"
state = ["output"]

[[point]]
id = "offence.before_conversion"
kind = "line"
file = "Modules/CalcOffence.lua"
line = 2600
fingerprint = "0000000000000000000000000000000000000000000000000000000000000000"
when = "entry"
locals = ["skillModList", "skillCfg"]
state = ["output", "modDB", "conditions", "multipliers", "skill"]
```

- **Instances.** Every capture is an **instance** keyed by
  `(point, actor, skill, hand, pass, occurrence)`. `occurrence` counts repeats of the same key within
  one fixture run (for example the two attribute evaluations). Instances are matched per fixture, by
  key, never by global relative order.
  - A `call` point yields one instance for the call's actor or, for a call without one
    (`perform`), one per env actor (`player`, `enemy`, `minion`, in that order) whose output
    exists. Its `output` is that actor's output in flattened form, without `Minion` for the
    player; `{"$t":"empty"}` when it has no keys, null when it does not exist. `hand` is null for
    call points; line points set it (M3-01). `skill` and `pass` are the call's.
  - A `line` point yields one instance for its call's actor each time its line runs. Like a
    call, it ends the segment: the writes before it belong to its instance.
  - An instance id is `point|actor|skill|hand|pass|occurrence`, with `-` for null.
  - A write's instance is the first instance of the same actor and output captured after it: the
    first capture that shows the written value. It is null if no later capture exists (the writes
    of `calcs.buildOutput` after `calcs.perform` returns).
  - The committed points are `initEnv.exit`, `perform.exit` and the entry and exit of `defence`,
    `buildDefenceEstimations`, `triggers` and `offence`, and the `line` points that open the
    offence stages of design note 0010 §3, each named after its stage. Per-pass points carry the
    pass's hand.
  - Under trace.v1, `initEnv.exit` yields no instance on a fresh env: `initEnv` has no actor,
    and no actor's output exists before `calcs.perform` creates it. Between Full DPS rounds in
    one weapon set, PoB rebuilds the env in place (`Modules/Calcs.lua:414-422`), so that
    `initEnv.exit` captures the player and enemy outputs the previous round left, with pass
    `fulldps` and no skill (the `pass-fulldps-` and `pass-minion-fulldps-` fixtures). The point
    is kept for the state captures of trace v2 (§7.4). The entry of `perform` would yield none,
    and is not listed.
- **Validity.** A trace run's final outputs must equal the untraced `golden.json` byte for byte.
  The `trace` script fails unless the traced `golden.json` equals the one built before the trace
  in the same process, and it emits the traced one, which the Docker tests compare with the
  committed golden. This checks that instrumentation did not change the answer; it does **not**
  prove that the trace is complete.
- **Completeness** of the writes: every write has a writer and a call, and replaying each
  output's recorded writes in execution order into an empty table rebuilds that output exactly
  (compared in canonical form). A write that bypassed a proxy, or a table value changed in place
  after its segment closed, makes the replay differ and fails the trace. Completeness of the
  instances is checked separately: every capture point a slice depends on must produce at least
  one instance on that slice's fixtures, and the validation fixtures (§7.5) must produce the
  expected instance keys.

### 7.2 `trace.json` (schema `trace.v1`)

<!-- example: id=trace schema=trace.v1 owner=M0-12 -->
```json
{
  "schema": "trace.v1",
  "input": {"id": "empty-warrior-l1", "level": "L4", "sha256": "354796ea40ae693b2a8462fd307b2762da53cf8d3fc7d04ac427074c830a4a8e"},
  "capture_points": "ef8b0ec80da2a415a40bd31e1e5daf4c382252df7622ebc6ad33077a3106e33a",
  "calls": [
    {"seq": 1, "fn": "calcs.buildOutput", "actor": null, "skill": null, "mode": "MAIN", "pass": "main", "depth": 0},
    {"seq": 2, "fn": "calcs.initEnv", "actor": null, "skill": null, "mode": "MAIN", "pass": "main", "depth": 1},
    {"seq": 3, "fn": "calcs.perform", "actor": null, "skill": "MeleeUnarmedPlayer", "mode": "MAIN", "pass": "main", "depth": 1},
    {"seq": 4, "fn": "calcs.defence", "actor": "player", "skill": "MeleeUnarmedPlayer", "mode": "MAIN", "pass": "main", "depth": 2}
  ],
  "writes": [
    {"call_seq": 4, "actor": "player", "path": "/Life", "class": "number", "writer": "Modules/CalcDefence.lua:96", "function": "Modules/CalcDefence.lua:74", "instance": "defence.exit|player|MeleeUnarmedPlayer|-|main|1"},
    {"call_seq": 1, "actor": "player", "path": "/Spec:LifeInc", "class": "number", "writer": "Modules/Calcs.lua:571", "function": "Modules/Calcs.lua:506", "instance": null}
  ],
  "captures": [
    {"point": "defence.exit", "actor": "player", "skill": "MeleeUnarmedPlayer", "hand": null, "pass": "main", "occurrence": 1, "call_seq": 4, "output": {"/Life": 82, "/Mana": 50}}
  ]
}
```

- The file is compact JSON with no trailing newline, members in the order of the example.
  `calls` are in entry order and `captures` in capture order.
- `writes` are grouped by **segment**, the stretch of execution between one call entry or exit
  and the next, in order. Within a segment they are sorted by actor (`player`, `enemy`, `minion`)
  and then by the bytes of the path; writes to the same path keep their execution order. PoB
  writes some keys inside `pairs()` loops (the ailment loop at `CalcPerform.lua:3321`), whose
  order changes between processes (§15), so the order between different keys of one segment is
  not reproducible and carries no meaning: instances change only at call boundaries, so the order
  cannot change attribution. The grouping is faithful because the trace fails if a write, of any
  value, replaces a table whose contents were written earlier in the same segment.
- `class` is the Lua type of the written value; `nil` records a deletion.
- The trace is committed as `golden/L4/<id>/trace.json` (§1): `crosscheck install` copies it next
  to `golden.json`, lists it in `MANIFEST.json`, and refuses a trace whose `golden.json` differs
  from the fixture's golden (§5.4).

### 7.3 Generated files and the checkpoint map

- **`meta/writers.toml`** is generated from all L4 traces by `cargo xtask trace aggregate`, which
  reads the installed `trace.json` of every active L4 fixture. It records every observed writer
  per key, in first-write order, and it is never reduced to one writer. Shape: `schema =
  "writers.v1"`, `fixtures` (the traced ids, in id order) and one table per actor,
  `[writers.<actor>]`, mapping each typed path to its writers (`"<file>:<line>"`). First-write
  order runs over the fixtures in id order and over each trace's writes in file order.
- **`meta/dispatch.toml`** records PoB's observed call order, repeated passes and actor contexts for
  representative fixtures. It describes **PoB**; our engine is not required to copy it.
  - The representative fixtures are the class baselines: every active L4 fixture whose id starts
    with `empty-`. `trace aggregate` fails if there is none, or if two of them disagree on the call
    order. Each `call` gives `fn`, `actor` (omitted when null), `pass` and `depth`, in entry order.

<!-- example: id=dispatch schema=dispatch.v1 owner=M0-13 -->
```toml
schema = "dispatch.v1"
fixtures = ["empty-warrior-l1"]

[[call]]
fn = "calcs.initEnv"
pass = "main"

[[call]]
fn = "calcs.perform"
pass = "main"

[[call]]
fn = "calcs.defence"
actor = "player"
pass = "main"
```

- **`meta/checkpoint_map.toml`** maps PoB capture points to our checkpoints and stages, many-to-many.
  Each row says how instance keys correspond, and whether the boundary is reliable:

<!-- example: id=checkpoint-map schema=checkpoint-map.v1 owner=M1-15 -->
```toml
schema = "checkpoint-map.v1"

[[map]]
pob = { point = "initEnv.exit", actor = "player", pass = "main" }
ours = { checkpoint = "SetupModDb", actor = "player", pass = "main" }
stages = ["setup.character", "setup.tree", "setup.custom_mods"]
boundary = "reliable"

[[map]]
pob = { point = "defence.exit", actor = "player", pass = "main" }
ours = { checkpoint = "AfterDefence", actor = "player", pass = "main" }
stages = ["perform.attributes", "defence.pools", "defence.resists", "defence.base_defences"]
boundary = "coupled"
```

The first row shows the form a trace v2 state capture allows; the committed v1 map has no
`initEnv.exit` row, because that point has no trace.v1 instance (§7.1).

- `boundary = "reliable"`: the PoB point and our checkpoint observe the same state; values are
  compared instance by instance.
- `boundary = "coupled"`: there is no reliable PoB boundary between the listed stages. The block is
  tested as one unit at the nearest reliable point, and a divergence is reported with **candidate
  stages**, never as a first-divergence attribution.
- **Shape.** Schema `checkpoint-map.v1`; unknown fields are errors. `schema` is required and
  `map` may be empty. Each row has `pob = { point, actor, pass }`,
  `ours = { checkpoint, actor, pass }`, a non-empty `stages` list without repeats and `boundary`.
  Names match `[A-Za-z0-9][A-Za-z0-9._-]*` and have at most 128 characters. No two rows have the
  same `pob` and `ours`.
- **Key correspondence.** A row fixes the point or checkpoint, actor and pass on each side.
  Skill, hand and occurrence carry over unchanged, so PoB's
  `defence.exit|player|MeleeUnarmedPlayer|-|main|2` corresponds to our
  `AfterDefence|player|MeleeUnarmedPlayer|-|main|2`.
- **One step per capture.** The schedule emits exactly one checkpoint step for each PoB capture
  a row maps, so our occurrences count as PoB's do: one more step, or one fewer, shifts every
  later occurrence of that key.
- A test asserts that, for every mapped row, each PoB instance on the validation fixtures has a
  matching instance from our engine with the same key.
- **Instance input.** PoB's instances are the `captures` of a `trace.v1` document (§7.2), in
  capture order. Our engine gives a JSON array of instances in the same capture form, with the
  checkpoint as `point` and no `call_seq`.
  - An output with no keys is `{"$t":"empty"}`. `{}` is rejected, as in `trace.v1`.
  - An output that is `null` means the actor has no output. It is read as absent, not as empty.
    No path of an absent PoB output is compared, and every applicable path PoB has at an
    instance where ours is absent is `MISSING`.
  - A skill id is any text without `|` or a control character, as `trace.v1` allows, other than
    `-`. It is untrusted, and the report escapes it like other untrusted text.
  - On each side the occurrences of a key must count 1, 2, … in list order, and a key may not
    repeat.
- **Attribution.** The report walks the reliable mapped instances of the failing fixture in the
  schedule's order and names the **first instance whose applicable values diverge**, with its
  `stages`. Otherwise it reports candidate stages: our stages whose declared `writes` include the
  key's family, plus PoB's writers from `writers.toml`. Precisely, per fixture:
  - **Order.** The walk follows our instances in the order the engine emitted them, which is
    the schedule. For each of our instances it takes the rows in file order.
  - **Actors.** A pair is compared only when its actor (ours) is one of the slice's `actors`.
    Player, minion and enemy share path names, so every key below is an actor and a path.
  - **Applicable values** at a pair are the slice's `keys` and `exact_keys` that PoB's instance
    has. Each is scored on its own by the comparator (§9.2, §9.3). Any verdict other than `PASS`
    or `EXCLUDED` diverges. A path the tolerance cannot score, for example under two equally
    specific overrides, is listed as unscored for that pair. It is not a divergence, and the other
    paths are still compared.
  - **First divergence.** The walk finds the earliest diverging pair. If its row is `reliable`
    and the fixture's trace is valid, it is the first divergence, named with its `stages` and
    diverging paths. A reliable pair is named only when no coupled pair diverged before it.
  - **Candidates.** Every diverging pair of a `coupled` row is listed with its `stages` as
    candidates. When no first divergence is named (a coupled pair diverged first, or the trace is
    invalid), every diverging reliable pair is listed as candidates too.
  - **Untrusted trace.** When the fixture's `trace-valid` record does not pass, no first
    divergence is named and the report marks the attribution untrusted.
  - **Unmatched instances.** An instance that a row maps to a key the other side lacks is listed
    as unmatched, on its own side. It is never a divergence.
  - **Unmapped keys.** A failing key (a non-`PASS`, non-`SKIP`, non-`EXCLUDED` record's actor and
    path) that diverges at no mapped pair gets candidate stages, the stages whose declared writes
    cover that actor's path, plus PoB's writers of that actor's path.
- **`meta/stages.static.toml`** comes from the static `output.X =` scan (`cargo xtask stages scan`).
  It is only a freshness helper and lists keys never seen in any trace.
  - **Scope.** The calc path at the pin, 26 files: `Modules/Calc*.lua`, `Data/Skills/*.lua`,
    `Classes/ModDB.lua`, `Classes/ModList.lua`, `Classes/ModStore.lua` and `Modules/Common.lua`.
    Two UI locals that are merely named `output` lie outside it and are not actor outputs:
    `Modules/Build.lua:2288` (`table.insert` into a breakdown list) and `Classes/TreeTab.lua:1845`
    (`ipairs` over the fallback weights).
  - **Raw-access check.** The files are tokenized with the Lua lexer of `numerics-scan`. A raw
    function is `pairs`, `ipairs`, `next`, `rawget`, `rawset`, `rawequal`, `rawlen`, `unpack`, any
    `table.*` function, the `Modules/Common.lua` helpers `copyTable`, `wipeTable`,
    `prettyPrintTable`, `pairsSortByKey`, `tableDeepEquals`, `isValueInTable` and `pairsYield`, or a
    local alias of one (`local t_insert = table.insert`). An output table is a name chain ending in
    `output`, `MainHand`, `OffHand`, `Minion` or `skillStats`, the same in parentheses, or a local
    bound to one (`local out = env.player.output`). The scan fails, writing nothing, if a raw
    function is called with an output table as its first argument (as any argument for
    `rawequal` and `tableDeepEquals`), whatever follows it (`pairs(output or {})`); if a generic
    `for` iterates with a raw function over one (`for k, v in next, output do`); or if `#` is
    applied to one. The one such site at the pin, `prettyPrintTable(env.player.output)` at
    `Modules/Calcs.lua:69`, is in the local function `infoDump`, a debug dump whose only call
    (line 928) is commented out. It is listed as reviewed in `xtask/src/stages.rs`, with its
    function. The scan still fails if a reviewed site is no longer found, or if its file names the
    function anywhere but at its `local function` definition (un-commenting line 928 fails), so a
    pin bump that moves or wakes it is reviewed again. Not seen: an output passed to any other
    function, which then iterates it.
  - **Keys.** Assignments `output.X = …`, `output["X"] = …` and `output.Minion.X = …` (plain or
    compound), and each target of a multiple assignment (`output.A, t[k] = …`), give a typed
    path; an `output` target after the first one of a multiple assignment (`x, output.A = …`) is
    seen only when it is the last, because `a, output.A` reads the same inside a table constructor; a computed key on the way (`output[<expression>] = …`) counts as dynamic. A key counts as traced if any installed trace
    writes a path ending in it, for any actor, because an `output` alias may stand for a nested
    record. Shape: `schema = "stages-static.v1"`, `pob_commit`, `files`, `assigned_keys`,
    `dynamic_assignments` and `[untraced]`, mapping each untraced key's typed path to its sites.
- **`meta/headline_keys.toml`** lists the output keys PoB shows as headline stats in its build
  sidebar, per actor. `harness/lua/dump_meta.lua` (producer `dump-meta`) reads
  `Modules/BuildDisplayStats.lua`: `displayStats` for the player and `minionDisplayStats` for the
  minion. Each row's `stat`, or `stat` then `childStat`, is a typed path, listed once in display
  order. `cargo xtask headline-keys` turns the dump into the file: `schema = "headline-keys.v1"`,
  `pob_commit`, `player` and `minion`. It reads `.cache/harness/dump_meta/` and fails, naming
  `cargo xtask harness run dump_meta`, when that dump is missing.
- **`meta/parser_sections.toml`** lists the sections of `specialModList` in
  `Modules/ModParser.lua` at the pin, by line (`cargo xtask parser-sections`). A section starts at
  a heading: a comment directly inside the table, outside any entry and any long string, that is
  the first line of a run of comment lines directly followed by an entry (`[…] = …`), with a title
  of at most 48 bytes that has no sentence punctuation (`.`, `:`, `;`, `?`, `!`) and is not
  commented-out code (`--[`, `--{`, `--}`). A `//` remark ends the title
  (`-- Silks of Veneration // limit is 150%…` is the heading "Silks of Veneration"). It ends before the next heading or before
  the closing brace. Free-form notes (the ailment note at line 3052, the curse-limit note at 5687)
  are not headings and stay inside the section around them. Shape: `schema = "parser-sections.v1"`, `pob_commit`,
  `file`, `table` and `[[section]]` with `title`, `first` and `last`.
- `writers.v1`, `stages-static.v1`, `headline-keys.v1` and `parser-sections.v1` have no schema files:
  their Rust types in `xtask` define them. Each of the five generated files begins with a
  "Generated by" line, and each generator has a `--check` mode that writes nothing and fails if the
  committed file differs.

### 7.4 Injected inputs (trace v2, introduced with M3-01)

- At **injection points**, the capture points whose `state` lists more than `output` (call or
  line points), `trace.v2` also captures the **state** the following block reads, per instance
  (schema `trace.v2`; encoding and object pool in design note 0011), on the fixtures opted into
  state capture (§4.1). The committed injection points are `offence.entry`, the offence line
  points an injected slice enters at (`offence.costs`, `offence.pass_list`, `offence.hand_buffs`,
  `offence.crit`, `offence.damage_effects`, `offence.hit_damage`, `offence.average_dps`) and
  `offence.hit_chance_speed`, whose `pass.source` the pass list stage is checked against, each
  with every kind. The state is:
  - modDB layers, with parent links, each layer's mods in the canonical order of §7.6;
  - conditions, multipliers and stats;
  - for the instance's skill: flags, cfg, data, level (`activeEffect.level`), its supports
    (`supportList`: each support's granted effect and gem by reference, level and quality) and
    skill-modList layers (mods in the canonical order of §7.6), and per hand the
    actor's weapon data (`weaponData1`, `weaponData2`), the skill's cfg for the hand and the
    actor's weapon range (`weaponRange1`, `weaponRange2`, set by the offence prelude and read by
    loop B's area calculations), each when it exists, so a spell's weapons are captured without
    a hand cfg;
  - the env inputs offence reads (`env`): the config inputs CalcOffence.lua reads from
    `configInput`, `enemyLevel`, `classId`, `mode`, `mode_buffs`, `mode_combat`,
    `mode_effective`, `keystonesAdded` and the item ModDB's multipliers, and the number of mods
    in the party members' ModDB (`partyMods`), which the engine does not model, so a checkpoint
    refuses one that is not 0;
  - the named locals listed by the point, each without the display `breakdown` a pass holds: the
    per-pass points list the current `pass` and the `passList`, and `offence.average_dps` the hit
    damage totals (`totalHitMin`, `totalHitMax`, `totalHitAvg`, `totalCritAvg`).
- Each injected slice declares an **entry** point, its **exit** points, a pass and, for a
  per-pass entry point, the hand of its entry instances (§6). On each fixture and actor of the
  slice, `tc_crosscheck::injected::instance_pairs` pairs every entry instance of the actor in
  the pass, and in the hand if given, with the next capture of the same actor, skill and pass at
  the entry point or an exit point, which must be at an exit point. A stage's exit is the point
  of the stage after it, and a skill-level stage and a per-pass stage meet across scopes, so an
  exit need not share the entry's hand or occurrence: on a dual wield, `offence.pass_list`
  leaves at the main hand's `offence.hand_buffs`, and the main hand's `offence.average_dps` at
  the off hand's `offence.hand_buffs` while the off hand's leaves at `offence.combine_leech`.
  The slice is invalid if its fixture's trace is not `trace.v2` (the fixture is not opted into
  state capture, §4.1), if the entry point has no such instance or an entry instance carries no
  state (a point whose `state` lists only `output`), or if the capture after an entry instance
  is missing or at the entry point, on any of its fixtures. `xtask/tests/fixture_slices.rs`
  checks every committed injected slice against the goldens: its entry and exit instances are
  exactly the pinned ones (§7.5), they pair, each of its keys is in the output of an exit
  instance, no absent key is in any, and each key is absent at its entry instance, or differs
  from its entry value, at an exit instance that holds it in at least one pair of the slice.
  `crates/crosscheck/tests/injected_slices.rs` decodes every entry instance of every committed
  injected slice with its skill state and checks that it injects and reads back as itself. The
  judge reads the points and skips the slice in oracle mode; eval kind `injected` is in
  `kinds.toml` (§14.5).
- `tc_engine::testkit::ctx_from_checkpoint` (feature `testkit`) builds the state a `StageCtx` runs
  on from the entry state; the block runs; its outputs and intermediate totals are compared with the
  exit capture. `tc_crosscheck::injected::checkpoint` reads the entry state from a `trace.v2`
  capture, resolving its references through the object pool, as a `testkit::Checkpoint`. It holds
  what the engine state models: each env actor's ModDb and its parent ModDbs (a Full DPS pass layers
  one over the setup ModDb), with their conditions and multipliers, the top-level output numbers
  `GetStat` reads (the capture's `output` for its actor, its `stats` for the others), and the
  capture's skill with its ModList layers down to the actor's ModDb. `checkpoint_with` adds
  what the stages read: the skill's flags, cfg, data, level and supports, each hand's cfg
  (attached when its `skillStats` is the hand's output table, as the pass list leaves it),
  weapon data and range; each actor's output flags and hand tables (`output.MainHand`,
  `output.OffHand`), whose numbers an attached cfg mirrors; the offence call the `passList`
  local holds (the pass list, checked against the current `pass`, and each hand's source after
  PoB's overrides); the env inputs; and the number locals. Top-level outputs the engine state
  does not model (strings, other tables, booleans that are not flags) are left out. It fails
  closed: a capture without `data`, `refs`
  or `stats`, without its actor's layers, another actor's stats or its skill's ModList, a layer
  without `mods` (a ModDb), `conditions` or `multipliers`, a cycle of layers, a layer of another
  class, or a mod the model does not decode, is refused. `Injected::checkpoint` reads the state back
  in the same form, and the round trip on three pass-validation fixtures checks that it equals the
  capture, and that each layer's mods, conditions and multipliers and each actor's output numbers,
  projected back to canon, equal the trace's own objects (`crates/crosscheck/tests/injected.rs`).
- Where no reliable entry or exit exists, the slice tests the coupled block (§7.3).
- End-to-end claims are reserved for integration tasks.

### 7.5 Validation fixtures for capture points and passes

Before a capture point or a pass rule is used by any slice, it is validated on non-empty, traced
fixtures that include repeated passes. Each fixture **pins its expected instance keys** in
`fixtures-inventory/instances/<fixture>.toml`, written from the fixture's design (which actors,
skills, hands and passes must appear) and not copied from a trace. A capture implementation passes
only if it produces exactly those keys. The fixtures are:

- two-skill FullDPS (two `initEnv`/`perform` rounds);
- dual wield (main hand and off hand instances);
- player with a minion, and enemy actor instances.

**Pass entry state and reset/restore rules** (what is rebuilt, reused or restored between skills,
hands and actors) are derived from these traces and written into the design note of the pass
construct. A pass abstraction is not treated as reusable until all three fixture kinds pass.

### 7.6 Mod order in state captures

- **Finding (2026-12-25).** PoB adds part of a skill's ModList inside
  `for stat, statValue in pairs(stats)` (`CalcActiveSkill.lua:87`, `mergeStatSet`). It also adds
  part of each actor's ModDb inside `pairs()` loops over tables keyed by name
  (`CalcPerform.lua:1678` items, `:3366` buffs, `:3380` debuffs). These keys are strings, so the
  insertion order of those mods follows the per-process string-hash seed (§15). The nightly
  `repro` of 2026-12-25 found 69 differing paths: 34 of the 48 trace.v2 files, their installed
  copies, and `MANIFEST.json`. In each file the `/skill/modList` object was pooled under a
  different id in each run. Two fixtures also differed at a `/layers/player` object.
- **Rule.** A trace.v2 state capture writes two kinds of mod sequence in **canonical order**:
  each ModList layer's mods (its array part), and each ModDb layer's mods of one name. Canonical
  order is ascending by the bytes of each mod's complete nested canon encoding (`canon.sort_mods`,
  §3.5). Equal encodings are the same mod. Everything else in a capture keeps PoB's order. Only
  state is sorted. Outputs, writes, calls, `golden.json` and `mods.json` (§5.2) are not.
- **When order can change a result.** A ModList or ModDb query reads a name's mods in order
  (`Classes/ModList.lua`, `Classes/ModDB.lua` `*Internal`). A different order can change a result
  only in these cases:
  - `Override` returns the first match, so two different `OVERRIDE` mods of one name depend on
    order;
  - the order of a `List` or `Tabulate` result matters when its consumer depends on it.
    `SkillData` is last write per key (`CalcActiveSkill.lua:933-938`), so the case is two
    different values for one key;
  - floats are rounded left to right, so a `Sum` of three or more terms that are not all
    integers, or a `More` of three or more factors, can change. `More` then rounds to two places,
    or floors at high precision;
  - first-match `ReplaceMod` and `ConvertMod`;
  - a query made while the same loop is still filling the list.
    `checkForScalarMultiplier` (`CalcActiveSkill.lua:54-66`) sums `Multiplier:<scalar>` inside
    the stat loop.

  `Flag`, `Max` and `Min` do not depend on order, and neither do sums and products of two terms.
  Outside these cases every query result depends only on the multiset of mods, so the canonical
  order computes what PoB's order computes.
- **PoB itself is seed-dependent in some builds.** When one of these cases falls inside a
  `pairs()` stretch, PoB's own result depends on the seed. Two examples at the pin:
  - A Gemling (`GemlingQuality`, `CalcSetup.lua:1161`) with Spiral Volley or Lightning Spear gets
    the alternate quality stat `chance_%_to_double_effect_of_removing_charges`
    (`Data/Skills/act_dex.lua:8152`, `:4515`). It adds `Multiplier:ConsumedFrenzyChargeEffect`
    BASE (`SkillStatMap.lua:3184-3188`). The skill's charge-consumption mods scale by that
    multiplier only if `pairs()` reaches that stat before them.
  - `CalcPerform.lua:3343` keeps the first non-Vaal guard skill that `pairs()` reaches.

  Such a value is not a function of the build.
- **How each side treats it.**
  - *Goldens.* A golden holds only seed-independent values. `golden.json` and every capture's
    `output` are never sorted and stay under `repro`, so a seed-dependent value shows up as an
    instability there. The fixture is then changed to avoid the case. It is never blessed. At the
    pin, `repro` keeps `golden.json` stable. A scan of the 48 committed trace.v2 documents
    (135 distinct ModList layers) found no `OVERRIDE` pair, no `SkillData` key with two values,
    and no `Sum` or `More` group of three or more non-integer or tagged mods.
  - *Injected slices* run on the canonical order. If one of these cases applied to the layer, the
    block would differ from the exit capture and the slice would fail. Sorting can make a slice
    fail. It can never make one pass on a value PoB did not compute. If such a failure ever comes
    from a deterministic stretch of PoB's order, this rule is revisited for that layer.
  - *Engine.* The engine never models the seed. Where PoB's order is seed-dependent, it uses one
    documented order. For the stat loop that order is stat ids ascending by bytes, each stat's
    mods in its map's order (M3-07). Its result is one that PoB can produce.
  - *Comparator.* `tc_engine::testkit::Checkpoint::canonical` puts both sides in this order:
    ModList layers by canon bytes, and ModDb layers by PoB name and then canon bytes. "Skill-modList
    layers equal trace v2" (M3-07) therefore compares the mods of each layer as a multiset.
- **Enforcement.** `crosscheck install` refuses a trace.v2 that has a ModList layer, or a ModDb
  list for one name, out of canonical order, such as a trace from an older harness. A unit test
  checks the committed goldens in the same way. The trace.v2 schema and `harness_version` do not
  change.
- **Rejected.**
  - *A LuaJIT build with a fixed seed.* `-DLUAJIT_SECURITY_PRNG=0` makes `lj_prng_seed_secure` use
    `lj_prng_seed_fixed`, which fixes the string-hash seed and the string-id reseeds. It needs our
    own image in place of the pinned PoB test image (§2). It hides PoB's seed dependence from
    `repro`: the planted self-test of §10 would stop failing. Tables keyed by tables or functions
    would still hash by address.
  - *Excluding these paths from `repro`.* This makes a byte check semantic, and the committed
    traces would change on every regeneration.
  - *Recording PoB's order and its `pairs()` stretches.* This needs hooks inside `mergeStatSet`, a
    local function. It shows nothing that the multiset argument above does not.

## 8. L0 to L3 oracle lines (JSONL, one object per line, sorted by `id`)

### 8.1 Numerics and helpers (schema `l0-numerics.v1`)

Arguments and results are **typed tuples**, because Lua functions take and return several values
of different types:

| Type tag | Value |
|---|---|
| `f64` | 16-hex-digit bit string |
| `str` | string, byte for byte |
| `bool` | JSON boolean |
| `nil` | no value field |

<!-- example: id=numerics schema=l0-numerics.v1 owner=M0-14 -->
```json
{"id": "math.modf#000001", "fn": "math.modf", "args": [{"t": "f64", "v": "4004000000000000"}], "results": [{"t": "f64", "v": "4000000000000000", "class": "finite"}, {"t": "f64", "v": "3fe0000000000000", "class": "finite"}]}
```

Further lines in the same file, for example:

```json
{"id": "tonumber#000007", "fn": "tonumber", "args": [{"t": "str", "v": "abc"}], "results": [{"t": "nil"}]}
{"id": "math.pow#000001", "fn": "math.pow", "args": [{"t": "f64", "v": "3ff0000000000000"}, {"t": "f64", "v": "4000000000000000"}], "results": [{"t": "f64", "v": "3ff0000000000000", "class": "finite"}]}
```

- `class` on an `f64` result is one of `finite`, `zero`, `inf`, `nan`.
- The number of results is part of the contract (`modf` returns two; `tonumber("abc")` returns
  `nil`).
- `pairs` has no table argument in this form. Its one `str` argument is a sequence of stores into
  a fresh `{}`, separated by spaces (`k` stores `true` at integer key `k`, `!k` stores `nil`),
  and its two `str` results are the keys in `pairs()` order and those of PoB's `copyTable` copy.
  It checks `pob_math::lua_table` (design note 0003 §3.3), for example
  `{"id": "pairs#000011", "fn": "pairs", "args": [{"t": "str", "v": "54447 4203 9485"}], "results": [{"t": "str", "v": "4203 54447 9485"}, {"t": "str", "v": "54447 4203 9485"}]}`.

**Contract (exact primitive tier).**

- Finite and zero results are bit-exact. This includes the sign of zero.
- Infinite results match in sign.
- A NaN result matches if the actual result is NaN. Payload and sign are not contractual.
- Non-`f64` results are exact.
- Approved finite exceptions live in `numerics-exceptions.toml` (schema `numerics-exceptions.v1`),
  as `[[exception]]` entries with exactly these fields, all required: `fn`, a measured `max_ulps`,
  the corpus range `first` and `last` (case ids, inclusive, compared as strings), a `reason` that
  states the measurement, and the `issue` that approved it. An entry covers only finite, non-zero
  results of one sign; every other result stays exact. The runner rejects an entry whose `fn` is
  not an inventoried function or operator, whose `first` or `last` is not `<fn>#NNNNNN` or whose
  `first` is after `last`, whose `max_ulps` is outside 1..=4, whose `reason` or `issue` is empty,
  or that covers no corpus case. The file has no entries at 0ed218c5. Exceptions never apply to
  the `[[defined]]` helpers (eval kind `l0-helpers`): their contract is exact, with no ULP
  allowance.

**Corpus layout** (`harness/lua/gen_numerics.lua`, `cargo xtask harness run gen_numerics`).

- One file per function, operator or helper, `.cache/harness/gen_numerics/<fn>.jsonl`, so every file
  stays far below the 64 MiB per-file cap of §2 (the largest is about 2.7 MB). Lines are
  canon-encoded (§3) and sorted by id; ids are `<fn>#<6 digits>` (for example `math.modf#000001`).
  The corpus check reads only `<fn>.jsonl` files of inventoried names, `defined` helpers included,
  and fails on any other file, on a line whose `fn` is not the file's, and on an id that does not
  start with `<fn>#` or does not follow the line before (so ids are unique).
- The corpus includes `math.sin`, `math.cos`, `math.tan`, `math.atan2` and `math.rad`, which PoB's
  tree geometry (`Classes/PassiveTree.lua`) uses for node and arc positions (PLAN M4-02). They pin
  `pob_math`'s `libm` ports to the image's musl, which glibc differs from by 1 ulp on some angles.
- Functions keep their Lua names (`math.floor`, `bit.band`, `tonumber`, `AND64`). Operators are
  named after their metamethods: `op.add`, `op.sub`, `op.mul`, `op.div`, `op.mod`, `op.pow` and
  `op.unm` (unary minus).
- `args` and `results` each hold at least one item: canon has no encoding for an empty array.
  `class` appears on `f64` results only, never on arguments, and the schema checks it against the
  bits.
- Every function, operator or helper gets at least 10,000 cases: the edge cases (±0, subnormals, the
  largest finite value, ±inf, NaN, `.5` boundaries and their neighbours, 2^52 − 0.5, 2^53 and its
  neighbours) alone and in every ordered pair, then seeded random cases. The random stream of a
  function depends only on its name. `string.format` gets 1,500 cases per inventoried conversion.
- `math.pow` and `op.pow` draw three quarters of their random cases from the powers PoB computes:
  a base log-uniform in [1e-3, 1e6] with an exponent in [−64, 64] (an integer, a half or any value),
  or 10^k for k in −6..6, keeping only finite, non-zero results. That gives over 6,000 such cases
  each; the rest are any doubles.
- A NaN argument is always LuaJIT's canonical NaN. Lua numbers cannot hold other NaN payloads:
  LuaJIT tags its non-number values inside NaN bit patterns, so a raw payload read through the FFI
  can come back as a different value.
- Domains, where LuaJIT defines the results:
  - `math.*` and the operators: any double;
  - `bit.*`: integers within ±(2^51 − 1);
  - `AND64`, `OR64`, `NOT64`: flag sets, integers in [0, 2^53);
  - `tonumber`: strings (alone, or with a base of 16, 10, 2 or 36), doubles, `nil` and booleans.
    The strings include every C whitespace byte (`\t`, `\n`, `\v`, `\f`, `\r`, space) and
    U+00A0, which is not whitespace to LuaJIT. With a base, LuaJIT parses through the C library's
    `strtoul`, which accepts a `0x` prefix in base 16 and saturates on overflow.
  - `tostring`: any double, display values (decimals with up to 6 places, their `.5` ties and
    neighbours) and integers; also with a second argument, which PoB passes and `tostring`
    ignores. LuaJIT formats a number with `%.14g`.
  - `string.format`: each conversion of the inventory with one finite double: `%02X` bytes,
    `%08X` 32-bit words, `%d` values below 2^63 in magnitude (C leaves larger ones undefined), the
    others the `tostring` values.
  - `math.log`: any double alone, and positive doubles with base 10, 2 or any other.
  - the `Common.lua` helpers: see **Helper domains** below.
- The corpus is computed with the JIT in its default state. A run with `jit.off()` produced
  byte-identical output at the pin.

**Inventory** (`cargo xtask numerics-scan` → `meta/numerics_inventory.toml`). The scan reads
`Modules/Calc*.lua`, the ModDB, ModList, ModStore and Item classes, `Modules/Common.lua`,
`Modules/ItemTools.lua`, `Modules/ModTools.lua`, `Modules/ModParser.lua` and `Data/Global.lua` at
the pin as data. The item modules are scanned because values reach the ModDB through text:
`itemLib.applyRange` formats a rolled value with `tostring` (`%.14g`, so at most 14 significant
digits) and the mod parser reads it back with `tonumber`, so a value can lose precision before any
calculation sees it. The scan records every numeric function referenced (members of `math` and
`bit`, `string.format`, `tonumber`, `tostring`, and the `AND64` family), through local aliases, with
the argument counts of its calls; the numeric conversions (`%d`, `%.2f`, `%g`, …) of every literal
`string.format` format, as written; and every arithmetic operator. It then checks the corpus: at
least 10,000 cases per inventoried function, operator and called helper, a case for every exact call
arity and one at or above every lower bound (for `string.format`, at least 1,000 cases per
conversion instead). Only when the check passes does it write the inventory. With `--check` it
writes nothing and also fails if the committed inventory differs from the scan.

PoB's rounding helpers in `Modules/Common.lua` (`round`, the global `floor(val, dec)`,
`roundSymmetric`, `floorSymmetric`, `ceilSymmetric`, `alwaysPositiveRound`, `ceil_b`, `floor_b`,
`triangular`) are listed under `defined` with their call counts and arities, like the namespace
members PoB defines (`math.average`). The scan fails if one of them is no longer defined. Their
corpus (PLAN M1-04) has the same layout and records: one `<helper>.jsonl` per helper, named as in
PoB, so `floor.jsonl` is the global `floor(val, dec)` and `math.floor.jsonl` the library function.
The check holds every `defined` entry with references to the function rules above. An uncalled
helper's file is optional, but read like any other if present. All nine rounding helpers have
files; `math.average` has none, because it takes a table, which has no typed form.

**Helper domains.** The generator calls PoB's own helpers after boot.

- `round`, `floor`, `roundSymmetric`, `floorSymmetric`, `ceilSymmetric` and `alwaysPositiveRound`
  take `(val)` or `(val, dec)`.
  - `dec` is absent, an explicit `nil`, 0–4 (what PoB passes, apart from a few 6s), or one of
    5, 6, 8, 10, 15, 23, −1, −2, −3, −23 (±23 pin how `10^dec` is computed past the exact
    powers of ten), 0.5, ±400 (the power overflows or underflows), inf or NaN.
  - The edges are every float edge alone, with `nil` and with every `dec`; the `.5` ties
    `(k + 0.5) / 10^dec` and `floor`'s boundary `(k + 1 − 0.0001) / 10^dec` for `dec` 0–4, with
    either sign and their neighbours; and decimal ties a double cannot hold (1.005, 2.675, 1.115,
    0.285, 0.045 and 8.345 at 2 places, 0.125 at 2, 1.0005 at 3, 0.15, 0.35 and 1.45 at 1).
  - A random `val` is any double, a display value, a tie at the case's `dec`, or a double within
    2^±30.
- `ceil_b` and `floor_b` take `(x)` or `(x, base)`. `base` is absent, `nil`, one of 1, 2, 3, 5,
  10, 100, 0.5, 0.25, 0.1, 0.01, 0 and −1, or any double or display value. The edges are the
  float edges with every base, and `k · base` and `(k + 0.5) · base` with their neighbours.
- `triangular` takes any double, like `math.*`.

Behaviours the corpus pins down at `0ed218c5`:

- `round` is `floor(x + 0.5)`, so ties go up: `round(-2.5)` is −2, `round(-0.5)` is +0, and
  `round(0.49999999999999994)` is 1, because the sum rounds to 1.0. `roundSymmetric(-2.5)` is −3.
- With `dec`, the rounding applies to `val · 10^dec`: `round(1.005, 2)` is 1 (the product is
  100.49999999999999), `round(2.675, 2)` is 2.68 (the product rounds to 267.5), and
  `round(-0.125, 2)` is −0.12. `round(MAX_FINITE, 2)` overflows to +inf, and a negative `dec`
  rounds to tens or more: `round(2.5, -1)` is 0.
- `floorSymmetric(val)` without `dec` returns **two** values, as `math.modf` does, because
  `select(1, …)` keeps them all; so does `alwaysPositiveRound(val)`. With `dec`, the division
  keeps one. Callers that assign the result see only the first. `floorSymmetric(-0.5)` is −0.
- `ceil_b(0.3, 0.1)` is 0.30000000000000004 and `floor_b(0.3, 0.1)` is 0.2.

**Runner.** The helper files use `l0-numerics.v1` unchanged, so the M0-15 L0 runner reads them
like the primitive files and scores each `fn` separately. Every `[[defined]]` helper must have
cases except `math.average`, which the runner exempts by name because it takes a table. The helper `fn`s stay out of the
`l0-numerics` eval kind: they are eval kind `l0-helpers` (M1-05), which `pob_math::helpers`
implements, and each kind prints only its own `fn`s.

Its known limits:

- It works on tokens, not a parse tree. Any Lua scanner of PoB's sources must accept the PoB
  LuaJIT fork's extra syntax: compound assignments (`x += 1`), short lambdas (`|a, b| -> expr`)
  and safe navigation (`a?.b`, `a?:m()`, `a?[k]`).
- A format is literal if it is a string literal, or string literals joined by `..` with
  `colorCodes.<name>` (colour prefixes, which hold no `%`). Other formats (a variable, a format
  taken from a table) are counted as `dynamic_formats`; their conversions are not inventoried.
- A call whose last argument can expand (a call or `...`) gives only a lower bound on its arity.
- What it cannot follow fails the scan instead of undercounting: an alias that is reassigned, a
  numeric alias assigned outside `local`, `math` or `bit` used as a whole table or indexed
  dynamically, a `local` with a computed value that shadows a numeric name, and a lambda
  parameter that hides one.
- Not followed: aliases stored in table fields (the reference counts, the arity of calls through
  the field does not), multiple assignment that rebinds an alias, names shared across files,
  `repeat`-body locals used in `until`, and `\z` string escapes that span a line.
- Comparison, `..` and `#` are not inventoried. Arithmetic is counted whatever its operand types.
- Members the sources define themselves (`function math.average`) are PoB helpers, listed under
  `defined` with the rounding helpers.

### 8.2 ModDB (schema `l0-moddb.v1`)

<!-- example: id=moddb schema=l0-moddb.v1 owner=M1-06 -->
```json
{
  "id": "moddbt#actor-001",
  "subset": "M1",
  "actors": {
    "enemy": {"links": {"enemy": "player", "player": "player"}, "modDB": "enemy.base"},
    "minion1": {"links": {"enemy": "enemy", "parent": "player"}, "modDB": "minion1.base"},
    "player": {"links": {"enemy": "enemy", "minion": "minion1", "player": "player"}, "modDB": "player.base"}
  },
  "dbs": {
    "enemy.base": {"actor": "enemy", "class": "ModDB"},
    "minion1.base": {"actor": "minion1", "class": "ModDB"},
    "player.base": {"actor": "player", "class": "ModDB"},
    "player.skill": {"actor": "player", "class": "ModList", "parent": "player.base"}
  },
  "ops": [
    {"actor": "player", "op": "SetStat", "stat": "Life", "value": 100},
    {"db": "player.base", "op": "SetCondition", "value": true, "var": "FullLife"},
    {"db": "enemy.base", "op": "SetCondition", "value": true, "var": "Shocked"},
    {"db": "player.base", "op": "SetMultiplier", "value": 3, "var": "PowerCharge"},
    {"db": "player.base", "mod": {"#1": {"actor": "enemy", "type": "ActorCondition", "var": "Shocked"}, "flags": 0, "keywordFlags": 0, "name": "Damage", "source": "Tree:1", "type": "INC", "value": 20}, "op": "NewMod"},
    {"db": "player.base", "mod": {"#1": {"actor": "enemy", "type": "ActorCondition", "var": "Shocked"}, "flags": 0, "keywordFlags": 0, "name": "Damage", "source": "Tree:1", "type": "INC", "value": 30}, "op": "ReplaceMod", "result": {"t": "bool", "v": true}},
    {"cfg": {"flags": 4}, "db": "player.skill", "fn": "Sum", "names": ["Damage"], "op": "query", "result": {"class": "finite", "t": "f64", "v": "403e000000000000"}, "type": "INC"},
    {"actor_lookup": "parent", "db": "minion1.base", "fn": "GetCondition", "names": ["FullLife"], "op": "query", "result": {"t": "bool", "v": true}}
  ]
}
```

- **Encoding.** A record is the canonical nested encoding (§3.3) of one case, so its keys are
  sorted and nothing is `null`: an absent field is PoB's `nil`, and an empty table is
  `{"$t":"empty"}`. Inputs (mods, cfgs, values) are canonical; results are typed (below). `seed`
  is set on generated records; `subset` is described under **Subsets**.
- **Actors and links.** Each actor names its `modDB` and its `links` (`player`, `parent`, `enemy`,
  `minion`, `partyMembers`). An actor-qualified tag (`ActorCondition`, actor-scoped `Multiplier`,
  `MultiplierThreshold`, `PerStat`, `PercentStat`) resolves its actor as PoB's `getActor` does:
  `player` through `player`, then `parent.player`, then `enemy.player`; any other name through the
  link of that name. Several links may point to the same actor (aliasing). A missing link is read
  per kind (`Classes/ModStore.lua` `EvalMod` @ 0ed218c5):
  - `Multiplier` (`actor` at lines 512–516, `limitActor` at 503–508) and `MultiplierThreshold`
    (`actor` at 586–590, `thresholdActor` at 577–582): the mod is dropped (EvalMod returns `nil`);
  - `PerStat` (610–613) and `PercentStat` (659–662): the tag reads the evaluating DB itself;
  - `ActorCondition` (776–798): no match, unless `neg` is set or `cfg.actor` equals the tag's
    `actor`.
- **DBs.** Each DB has an `actor`, a `class` (`ModDB` or `ModList`) and an optional `parent`, which
  has the same actor. The classes differ: a `ModList` sums without global limits, its `Sum` matches
  `cfg.source` by category only where a `ModDB`'s also accepts the full source, and its
  `ConvertMod` replaces the first match in place without checking or setting `converted`, where a
  `ModDB`'s skips converted mods and moves the match to the end of the new name's bucket. Conditions and multipliers belong to a DB, as
  they do in PoB; stats belong to the actor (`actor.output`).
- **Items, monster tags and gems** (M2 records). An actor may hold `items`, which become its
  `itemList`, keyed by slot name, and `monsterTags`, which become its `minionData.monsterTags`.
  An item has a `name`, a `type`, and optionally a `rarity`, `corrupted` and `search`. PoB's own
  `Item:FindModifierSubstring` is tc-item's to match, not the ModDB's: a record's item answers
  `FindModifierSubstring(text, slot)` true exactly when its `search` list holds the string
  `"<text>@<slot>"`, both in lower case, as `ItemCondition` passes them. A cfg's `item` follows
  the same rule. The record's top-level `gems` maps each lower-case skill name of its cfgs and
  `includeTransfigured` `SkillName` tags to the game id `calcLib.getGameIdFromGemName(name, true)`
  gives it. It is present only when such a tag exists and a name has an id.
- Ops are applied in order. Mutations: `NewMod`, `ReplaceMod`, `ConvertMod` (with `old_name`),
  `ScaleAddMod` (with `scale` and `roundToNearest`), `AddList`, `AddDB` (`from` a `ModDB`),
  `SetCondition`, `SetMultiplier` (on a DB), `SetStat` (on an actor). `ReplaceMod` and `ConvertMod`
  record whether an existing mod matched; when none did, the mod was added to `db`. `ScaleAddMod`
  records the mod it stored as `{"t": "mod", "v": <canonical mod>}`.
- Queries: `Sum`, `More`, `Flag`, `Override`, `List`, `Tabulate`, `Max`, `HasMod`, `GetCondition`,
  `GetMultiplier`, `GetStat`, `EvalMod`, `CalcVal` (`calcLib.val`), `CalcMod` (`calcLib.mod`).
  `names` holds the mod names in argument order (one var or stat for `GetCondition`,
  `GetMultiplier`, `GetStat` and `CalcVal`); `type` is the mod type for `Sum` and `HasMod`, and for
  `Tabulate`, where it may be absent (every type); `noMod` is the third argument of `GetCondition` and
  `GetMultiplier`; `EvalMod` evaluates its `mod`. An absent `cfg` is `nil`. Besides `flags`,
  `keywordFlags`, `source`, `actor` and the condition and stat fields, a cfg may hold the fields
  the M2 tags read:
  - `skillName`, `summonSkillName`, `skillTypes` and `skillGrantedEffect.id`;
  - `skillPart`, `skillDist`, `slotName` and `baseFlags`;
  - `skillGem`, with `name`, `tags`, `corrupted` and `grantedEffect.statSets[1].baseFlags`;
  - `socketColor`, `socketNum`, `strengthGems`, `dexterityGems` and `intelligenceGems`;
  - `item`.

  A query may set `actor_lookup` to run on the `modDB` of the actor that link resolves to.
- Every op that returns something records `result` as a typed value (§8.1), extended with `str`,
  `table` (a canonical nested table) and structured values for collections, in PoB's order:
  - `List` → `{"t": "list", "v": [<typed>, …]}`;
  - `Tabulate` → `{"t": "tabulate", "v": [{"value": <typed>, "mod": <canonical mod>}, …]}`. A mod
    that `ConvertMod` marked has `"converted": true` beside it, not inside it. A tag with `divVar`
    shows its input `div` (absent if it had none): `EvalMod` overwrites `tag.div` from `divVar`
    before each use, so the written value never reaches a result (`moddbt#limit-003` pins it);
  - an empty list is `"v": {"$t":"empty"}`;
  - results are recorded as PoB returns them: `Flag` and `Override` give `nil` when nothing
    matched, and `GetCondition` gives `nil`, `false` or `true`.
- Generated cases (`moddb#NNNNNN`, and `moddb#UNNNNNN` with no tags) come from fixed seeds. When a
  tag reads another actor, the case sets that var or stat on the linked actor about half the time,
  so cross-actor tags pass as well as fail; `summary.json` counts, per tag kind, actor field and
  link, how often such a tag passes, and the run fails below 30. The generator keeps tag
  evaluation finite: a mod named `Condition:<v>` or `Multiplier:<v>` only reads lower-ranked vars.
  The skill set (`moddb#SNNNNNN`) draws tags from every kind `EvalMod` handles, with skill cfgs,
  gems, sockets and `globalLimit`. Its worlds give every actor at least one item (an `allSlots`
  `ItemCondition` crashes PoB on an actor without an item list) and sometimes monster tags. Its
  skill names are gem names whose game id does not depend on the order in which `Data.lua` fills
  `data.gemForBaseName`. Two pairs share a game id, so a transfigured match can pass between
  different names.
- **Errors.** PoB raises one known error: a mod without a `source` under a `cfg.source` filter
  crashes every query, with two exceptions that return a value: a `ModDB`'s `Sum`, which guards
  `mod.source`, and a `ModDB`'s `Flag` (so `GetCondition` through it) when
  `cfg.ignoreSourceInCheckConditions` is set, which skips the source check. `Tabulate` and `Max`
  raise it through `modLib.getSourceType` (`Modifier is missing its source.`); the other queries
  index the nil source (`attempt to index field 'source' (a nil value)`). Only a case that adds such
  a mod and filters on `cfg.source` with one of those messages is drawn again from the next seed, at
  most 2% of cases; any other error fails the run, so no record contains an error. Rust must fail
  closed on every query that crashes: it returns an error, never a value. The two exceptions return
  PoB's value.
- **Targeted fixtures** (`moddb_targeted.jsonl`, ids `moddbt#<group>-NNN`) cover:
  - OVERRIDE precedence;
  - ReplaceMod falling back to the parent;
  - parent lookup with `noMod`;
  - cross-actor routing: `ActorCondition` on `enemy` and `parent`, missing links, aliased links;
  - `limit` and `limitTotal`; `globalLimit` interactions (M2 subset);
  - the skill tags (`skill`): a nil cfg against a table, transfigured and partial names, gem tags
    and base flags, distance ramps, and `Limit` with a `globalLimit`;
  - the gear tags (`gear`): slot normalisation, Kalandra's Touch, `bothSlots`, `allSlots` with
    `excludeSelf` and jewels, the cfg's item, socket colours and counts, and monster tags;
  - mod and keyword flags: `MatchAll` against part or all of its bits, a mod with more flag bits
    than the cfg, and the `0x100000000` bit;
  - adversarial FP insertion sequences (for example `[1e16, 1, -1e16]`) against PoB's own traversal
    order.
- **Files.** `gen_l0` writes `moddb-NNNN.jsonl` (1,000 generated records each), `moddb-uNNNN.jsonl`
  (the untagged records), `moddb-sNNNN.jsonl` (the skill set), `moddb_targeted.jsonl`, the slices
  `L0-M1.toml` and `L0-M1-untagged.toml`, and `summary.json` under `.cache/harness/gen_l0/`. They
  stay there until M0-11's regen promotes them to `golden/L0/`; the slices are committed under
  `fixtures-inventory/slices/`.
- **Subsets.** `subset` is `M2` when a mod in the record, nested mods included, has a tag kind
  that M1 does not evaluate (the M2-06 tags) or a `globalLimit`; otherwise `M1`. The M1 subset is
  the slice `L0-M1` (§6), listed by record id. The M2 subset is all records. The slice
  `L0-M1-untagged` lists every record whose mods have no tags; M1-07 is judged on it. Neither
  slice lists the skill set's records, even those that draw no M2 tag. The `l0-moddb` kind
  scores every record: the slices' records under their slice, and every other record under
  `L0-M2`.

### 8.3 Other levels

| File | Line shape |
|---|---|
| `L0/luapat.jsonl` | `{"id":"…","pattern":"…","subject":"…","init":1,"plain":false,"result":{"start":1,"end":13,"caps":["20"]}}`. `plain` is the `find` argument parseMod passes for the pattern's list. `result` is `null` on no match, or `{"error":"<message>"}` with LuaJIT's exact message, location prefix removed (e.g. `"pattern too complex"`) |
| `L1/parse.jsonl` | `{"id":"<sha1 of line>","line":"…","origin":["modcache","tree","unique","rare","itemmod","gem","fixture","forms","bindings"],"mods":[…]|null,"extra":"…"|null,"special_pattern":"…"|null,"form":"…"|null}` |
| `oracle/parse.<sha256-16>.jsonl` (committed data, ADR-0002 §5) | `{"extra":"…","line":"…","mods":[…],"origin":"tree|fixture|forms|bindings"}` for each `parse.jsonl` record of one of those origins, `mods` and `extra` left out when `null`; `origin` is the first of the record's origins in the order `tree`, `fixture`, `forms`, `bindings` |
| `L1/synthetic.jsonl` | Same shape as `parse.jsonl` with `"origin":["synthetic"]`, plus `"case":"ambiguous|retry_order1|retry_order2|unmatched_suffix|no_match|tie_index|tie_end|tie_patlen|tie_full"` and `"candidates":[{"pattern":"…","start":1,"end":9}]` (§8.4) |
| `L2/nodes.jsonl` | `{"id":"node:12345","stats":["…"],"mods":[…],"unparsed":["…"]}`; an option of a switchable, attribute or multiple-choice variant node is its own record, `node:12345/<option key>` |
| `L3/items.jsonl` | `{"id":"unique:The Anvil, Bloodstone Amulet#v3","raw":"…","parsed":{…},"lines":[{"line":"…","section":"explicit","range":0.5,"mods":[…],"extra":null,…}],"armourData":{…}\|null,"weaponData":{…}\|null}` |

**L1 and L2 v0** (`gen_l1.lua`, `gen_l2.lua`, PLAN M1-12). They write `parse.jsonl` and
`nodes.jsonl`, each with a `summary.json` of counts, under `.cache/harness/gen_l1/` and
`.cache/harness/gen_l2/` until regen promotes them. Members are in byte order; `mods` is a JSON
array of canonical mods (§3.3), `[]` for an empty list, and `null` stands for PoB's `nil`.

- **L1 corpus.** `tree` lines are every string `PassiveTreeClass:ProcessStats` passes to
  `modLib.parseMod` for the nodes of PoB's latest tree (which must equal the lock's `tree_version`) and the options of each switchable, attribute or multiple-choice variant node: each stat line after the split at
  newlines, and each combination with the following lines that PoB tries, failed ones included.
  `fixture` lines are the non-blank custom-mod lines of the active L4 fixtures, stripped as
  `ConfigTab` strips them (a blank line is left out: `parseMod("")` gives no mods); the script takes the fixture set `L4` (§2). `forms` lines are the
  hand-picked lines of `harness/lua/lib/l1_forms.lua`, for the parseMod forms and mod-list
  wrappers no other origin of the oracle reaches (`DMG`, `DMGSPELLS`, `DMGBOTH`, the three
  thorns forms, `DEGEN`, `DEGENFLAT`, `GRANTS`, `REMOVES`, `BASECOST`, `TOTALCOST`,
  `ExtraAuraEffect` and `ExtraSkillMod`) and for value edges (`.5`, `5.`, `1.2.3`, `.`, the -0
  of `0% reduced`, unknown damage and resource types, `DOUBLED` over one name and two; over
  three or more, PoB gives a mod whose `type` is a list, which the mod model cannot hold). Each
  group of that file names the form its lines must end in or the wrapper every mod must be, and
  the generator fails when a line misses it; lines of its `raises` group must make PoB's parser
  raise and are left out (`summary.json` `raised` counts them), as a raise has no record.
  Lines taken from PoB's data at the pin are marked with their file. `bindings` lines are those
  of `harness/lua/lib/l1_bindings.lua`, for the `specialModList`, `modTagList`, `preFlagList` and
  `jewelFuncList` functions the Rust parser binds a handler to (design note 0007 §7.3) that no other origin of
  the oracle reaches. Each group names a function by its table and pattern; the generator fails
  unless PoB's parse of each line, its cache entry set aside, is untied, equals the line's
  ModCache answer when it has one, and calls that function: for `specialModList` as the
  whole-line match, for `jewelFuncList` as the only pattern of parseMod's first loop that matches
  with a capture, otherwise as the best match of one of the table's scans in the pass PoB
  answers with, which must then answer with a non-empty mod list (parseMod's early returns give
  `nil` or `{}`, dropping the function's fragment). A committed-data test of `tc-modparser` fails
  when no oracle line that the parser answers as PoB does, with a non-empty mod list, carries a
  bound function's result. `origin` lists the line's origins in the
  order of the table above.
- **L1 fields.** `mods` and `extra` are PoB's answer, ModCache included. `special_pattern` and
  `form` come from a second parse of the line with its cache entry set aside, recorded around
  PoB's own `parseMod` and `scan`: `form` is the `formList` value of the last outermost
  `parseMod` call, and `special_pattern` the `specialModList` pattern when a whole-line special
  match ended the parse (`null` otherwise). Among whole-line matches the longest pattern wins;
  when another pattern of the same length also matches, the record gets `"order_dependent": true`
  (none at the pin) and is scored by the tie rule of §8.4. A line whose second parse differs from
  PoB's answer is listed by id in `summary.json` `cache_differs`: at the pin only `5% of Physical
  Damage from Hits taken as Damage of a Random Element`, whose ModCache values are rounded to 14
  significant digits. From M2-03 on, such a record also carries the second parse's answer as
  `uncached` (`{"mods": …, "extra": …}`). Parser mode answers without ModCache (ADR-0001 §8:
  our parser comes first, PoB's cache first), so there a result equal to `uncached` is
  `DIVERGENCE`, equal to `mods`/`extra` is `PASS`, and anything else is `FAIL`; oracle mode is
  unaffected.
- **Pure tables.** PoB's `DOUBLED` form writes into the `modNameList` entry it matched
  (`ModParser.lua:6974-6983` @ 868135ae), so a later line can see a changed table. Our parser
  never mutates its tables. From M2-03 on, the L1 generators snapshot every parser table before
  the corpus, compare after each line, restore the snapshot on a change and list the line in
  `summary.json` `mutates_tables`; records are therefore answers from unchanged tables. The
  unpatched parser `gen_l1` checks its answers against is replaced by a fresh one after each such
  line, as PoB's own would keep the change.
- **L2.** `stats` are PoB's stat lines after the split, `mods` the `modList` in `AddMod` order (the
  `Tree:<id>` sources and the class-start mods included), and `unparsed` the stat lines whose
  entry in `mods[i]` has no list or an `extra`.

Records match `l1-parse.v1` and `l2-nodes.v1`:

<!-- example: id=l1-parse schema=l1-parse.v1 owner=M1-12 -->
```json
{"extra":null,"form":null,"id":"00523be90269ed5deadc16d4eed0600de8dc5e37","line":"Gain 2 Rage on Melee Axe Hit","mods":[{"flags":0,"keywordFlags":0,"name":"Condition:CanGainRage","type":"FLAG","value":true}],"origin":["tree"],"special_pattern":"^gain %d+ rage on ([%D]+)$"}
```

<!-- example: id=l2-nodes schema=l2-nodes.v1 owner=M1-12 -->
```json
{"id":"node:10100/1","mods":[{"flags":0,"keywordFlags":0,"name":"Str","source":"Tree:10100","type":"BASE","value":5}],"stats":["+5 to Strength"],"unparsed":[]}
```

**L3 v1** (`gen_l3.lua`, PLAN M2-27). It writes `items.jsonl`, sorted by `id`, and a
`summary.json` of counts (records by source, included lines by section, unparsed lines, pasted
texts without a base) under `.cache/harness/gen_l3/`; the script takes the fixture set `L4` (§2)
and the paste corpus: `cargo xtask harness run gen_l3 L4 L3/paste.jsonl`. Like L1 and L2, members are
in byte order, `[]` is an empty list and `null` stands for `nil`.

- **Corpus.** Every unique and rare of PoB's item databases, built as `Main.lua` builds them at load
  (uniques with their runeforged base variants, crafted rares crafted), and every item of the
  active L4 fixtures. A database item gives one record per selection it offers: each base variant
  (`#base<b>`), version (`#ver<s>`, or `#ver<s>.v<v>` with independent variants), variant group
  option (`#g<g>.v<v>`), variant (`#v<v>`) and alternate variant (`#alt<k>.v<v>`), each set with the
  others left at their defaults, and a text that another selection already gave is recorded once.
  An item with no selections has no suffix. Fixture items are `fixture:<fixture id>#<n>`, the item's
  position in the fixture.
- **Paste corpus.** `fixtures/L3/paste.jsonl` (schema `l3-paste.v1`, sorted by `id`) holds pasted
  item texts, `{"attribution","id","text"}`: the game's copied item text (`Item Class:`,
  separators, `(augmented)` values, `Requires:` lines, rune, implicit and enchant suffixes, item
  states), its advanced form with `{ … Modifier … }` headers, and saved texts with alternate
  variants. Most are taken verbatim from PoB's own spec tests at the pin, each attributed to its
  file and line (MIT, see `NOTICE`); the rest are written to cover what those leave thin. Each is
  recorded as `paste:<id>`, read as the Items tab reads a paste (`CreateDisplayItemFromRaw`).
- **`raw`** is the item's text as PoB saves it in a build (`BuildRaw`), with its base lines in
  base-name order: PoB writes them in `pairs` order, which varies between runs. A pasted text is
  recorded as it stands.
- **`parsed`** is what `Item:ParseRaw` read from `raw`: base id and name, rarity, name, title, name
  prefix and suffix, quality, item level, the item states (corrupted, mirrored, fractured, …),
  socket and jewel socket counts, runes, league, limit, jewel radius label, class restriction,
  crafted `prefixes` and `suffixes` (`{"fractured","modId","range"}`), and the variant, version,
  base variant, alternate variant and variant group lists and selections. An alternate variant is
  `null` unless the item enables it; `variantGroupSelections` maps group id to variant. A pasted
  text PoB finds no base for has `parsed` null and no lines.
- **`lines`** holds **only the lines the item's selections include** (`CheckModLineVariant`), in
  section order: enchant, rune, class requirement, implicit, explicit. Each line has its `section`,
  `line` text, `range`, `flags` (crafted, fractured, … and `bonded`), `tags`, its selection lists
  `variants`, `versions`, `groups` and `bases` (`null` when the line has none), and PoB's mod parse:
  `mods` without sources and `extra`. `mods` is `null` when PoB kept no mod list.
- **`armourData`** and **`weaponData`** are PoB's computed armour values and first weapon slot
  values, `null` when the base has none.

Records match `l3-items.v1`:

<!-- example: id=l3-items schema=l3-items.v1 owner=M2-27 -->
```json
{"armourData":null,"id":"unique:Kalandra's Touch, Ring","lines":[{"bases":null,"extra":null,"flags":[],"groups":null,"line":"Reflects opposite Ring","mods":[],"range":0.5,"section":"explicit","tags":[],"variants":null,"versions":null}],"parsed":{"base":"Metadata/Items/Rings/FourRingBase","baseList":null,"baseName":"Ring","classRestriction":null,"corrupted":false,"crafted":false,"desecrated":false,"doubleCorrupted":false,"fractured":false,"itemLevel":null,"itemSocketCount":0,"jewelRadiusLabel":null,"jewelSocketCount":0,"league":null,"limit":null,"mirrored":true,"mutated":false,"name":"Kalandra's Touch, Ring","namePrefix":"","nameSuffix":"","prefixes":[],"quality":null,"rarity":"UNIQUE","runes":[],"sanctified":false,"selectedBase":null,"selectedVersion":null,"suffixes":[],"title":"Kalandra's Touch","variant":null,"variantAlt":null,"variantAlt2":null,"variantAlt3":null,"variantAlt4":null,"variantAlt5":null,"variantGroupSelections":null,"variantList":null,"versionList":null},"raw":"Rarity: UNIQUE\nKalandra's Touch\nRing\nLevelReq: 0\nImplicits: 0\nReflects opposite Ring\nMirrored","weaponData":null}
```

The non-gating acceptance check of M2-28 reads each record's `raw` with `tc_item::parse` and
compares the result field by field: `cargo xtask harness run gen_l3 L4 L3/paste.jsonl`, then
`cargo xtask crosscheck run --kind l3-items` (native only). It loads the bases and value rules of
the committed game data (`data/pob-<sha8>/`) and answers each mod line in oracle mode, from
`.cache/harness/gen_l3/parse.jsonl`: the parse table gen_l3 writes of every line PoB parsed while
building the records (`{"line","mods","extra"}`, by line). A line whose mods the domain model
cannot hold fails the run. Mods with an empty first tag slot are held (design note 0001 §3). The
run prints one line per source (records, exact records, the share
of `parsed` fields and of all fields matched, the most missed fields and the first records that
missed), then the shares of item, line and all fields, and the number of records per source
whose parse reported a diagnostic. A record with `parsed` null matches when
`tc_item::parse` rejects the text too. `armourData` and `weaponData` count as item fields, each
compared whole. Line fields are compared by position, `mods` without the
sources PoB's `BuildModList` sets (and without function keys, which name a path in the record);
numbers compare by value.

The run holds the scores to the committed ratchet `tests/crosscheck/acceptance/l3-items.toml`:

- **Item fields** must match on every record, field by field: a `parsed` field that misses even
  one record fails the run, unless `[item_misses]` lists it as `"<source>/<field>" = <records>`,
  and then it fails when more records miss it than listed.
- **Line fields** fail the run when their share of matches drops below `lines.matched` of
  `lines.fields`.
- **Records** fail the run when a source has fewer than `[records]` lists.
- **The ratchet itself** may only tighten: the run reads the file's copy at the merge base of
  `HEAD` and `--base` (`origin/main` by default) and fails when this copy lists a miss that grew
  or is new, a lower line share, or fewer records of a source. It skips this when the merge base
  has no copy.

A change that improves the scores lowers the listed misses and raises the line counts in the same
change. `acceptance/` and `fixtures/L3/` are locked paths (§2), so a change to the ratchet or the
paste corpus needs an inventory approval. The check needs the harness, so no workflow runs it yet
(PLAN M2-28). The remaining divergences are listed in PLAN M2-28.

### 8.4 Synthetic L1 lines and parser ties

- Synthetic lines exist to exercise `scan`. A line that is a key of PoB's `ModCache.lua` would be
  answered from the cache instead, so `gen_l1_synth.lua` **asserts the synthetic corpus is disjoint
  from the ModCache keys** at the pin and fails otherwise. The same check runs in the generator's
  test, against the keys read from `Data/ModCache.lua` on the host.
- **Pool.** `gen_l1_synth.lua` (M2-04) builds its candidate lines from PoB's own parser tables:
  each pattern of a pattern-scanned table (`specialModList`, `preFlagList`, `preSkillNameList`,
  `formList`, `modTagList`, `skillNameList`, `flagTypes`) made into a string it matches, twice,
  and placed in a line shape where that table's scan sees it; each equal-length overlap (below)
  with every digit 1 to 9, placed the same way; each `modNameList` key in nine form shapes and
  each `modFlagList` key in one; and the ModCache keys whose sha1 starts with `0`, with a noise
  word after and before. ModCache keys are dropped from the pool. Each pool line is parsed once
  with PoB's `scan` traced through its upvalue: every outermost scan's candidates and both retry
  orders. Lines PoB's parser raises on are dropped and counted.
- **Cases.** A line's cases come from the scans PoB runs (order 1's, and order 2's when it
  retries) and from its answer:

  | Case | The line |
  |---|---|
  | `ambiguous` | a scan has two candidates or more, one of them starting first |
  | `tie_index` | a scan's best candidates share their start; one of them ends last |
  | `tie_patlen` | a scan has a candidate at the best start with the best pattern's length that ends elsewhere |
  | `tie_end` | a scan's best candidates share start and end; one pattern is longest |
  | `tie_full` | a scan's best candidates share start, end and pattern length |
  | `retry_order1` | order 1 answers without `extra`, and order 2 would answer otherwise |
  | `retry_order2` | order 1 answers with mods and `extra`, so PoB answers with order 2 |
  | `unmatched_suffix` | the answer has mods and an `extra` |
  | `no_match` | the answer has no mod list |

  A case's **signature** is, for a scan case, the first two patterns of its case scan, and for
  the others the best pattern of every scan of the answering order that found one. Cases take
  lines rarest first (`tie_full`, `tie_patlen`, `tie_end`, `retry_order1`, `tie_index`,
  `retry_order2`, `unmatched_suffix`, `no_match`, `ambiguous`), each at most 80, from the lines
  showing it that no earlier case took: one line per signature in turn, signatures in byte
  order, lines in byte order within each. `candidates` are the candidates of the case scan, in
  PoB's order of preference (start ascending, end descending, pattern length descending, then
  pattern bytes): for a scan case the first scan that shows it, for the others the last scan of
  the order that answers.
- **Records and summary.** A record is built as in §8.3 (ModCache set aside, tie rule below).
  `summary.json` holds `cases` (lines per case), `signatures` (distinct signatures per case),
  `records`, `traced` (pool lines), `raised` (pool lines PoB's parser raised on), `overlaps` (per
  pattern-scanned table, the `full` and `patlen` overlaps found and the patterns the search could
  not read, `unsupported`), `tie_excluded`, and the ids of `order_dependent` and
  `mutates_tables` lines.
- **Checks.** The generator itself fails, so every `repro` run enforces PLAN M2-04, unless: an
  unpatched ModParser gives every untied record the same answer; every `tie_full` record is
  `order_dependent`; every record's candidates are in PoB's order of preference; no pattern is
  `unsupported`; and every case has at least 50 lines and 5 signatures, except that `tie_full`
  must have no line when no table has a `full` overlap. At `868135ae`: `tie_patlen` 80 lines (38
  signatures), `tie_end` 54 (22), `retry_order1` 63 (49), `no_match` 80 (42), and `tie_index`,
  `retry_order2`, `unmatched_suffix` and `ambiguous` 80 (80 each); `tie_full` none.
- **Equal-length overlaps.** For every pair of patterns of equal length in a pattern-scanned
  table, the generator searches breadth-first over both patterns' items (control bytes tried
  last, capitals never, as a lowered line has none). Any string both match wholly is a `full`
  overlap, a possible full tie, whatever LuaJIT's `find` makes of that string (`x.-x` and
  `x%ax` both match `xxx`); a string one matches wholly and the other, by `find`, only up to a
  proper prefix is a `patlen` overlap. Every overlap's string, with each digit 1 to 9, joins the
  pool. At `868135ae` the search finds 40 `patlen` overlaps and **no `full` one**, with no
  pattern left unread: no two equal-length patterns of a table match any common string, so a
  full tie is impossible at the pin and `tie_full` has no line. A pin that brings a `full`
  overlap gets its lines, which must then reach the 50-line floor, scored by the tie rule.
- `tie_full` marks lines where, in some `scan` of the parse, the best candidates tie on index, end
  index and pattern length. PoB then keeps whichever `pairs()` visits first, and LuaJIT seeds its
  string hash per process (§15), so the choice is random per run: agreeing over a few runs proves
  nothing (two tied candidates agree over 3 runs one time in four). Full ties arise only in
  pattern-scanned tables: in a plain table (`modNameList`, `modFlagList`, `suffixTypes`,
  `penTypes`, the cost tables) two keys matching the same span are the same string.
- **Tie rule (amended by design note 0007).** Every line with a full tie, synthetic or not, is a
  known divergence whose allowed results are **computed, not observed**: the generator replaces
  PoB's `scan` with one that, on a full tie, takes a forced candidate, and runs `parseMod` (both
  retry orders, as the wrapper does) once per combination of tied candidates across the parse's
  scans. The distinct answers, sorted by canonical encoding, are the record's `tie_results`; a
  line with more than 64 combinations is left out of the corpus and counted in `summary.json`.
  The record is marked `"order_dependent": true`. Our result must be one of `tie_results`
  (status `DIVERGENCE`), otherwise `FAIL`; it is never counted as a pass, and it needs no
  `known-divergences.toml` entry because the record carries the allowed set. Our parser breaks a
  full tie by the lowest pattern bytes (design note 0007 §4.3).
- `parseMod` also takes the first capturing `jewelFuncList` pattern in `pairs()` order, outside
  `scan`. This is not a tie: our parser answers every `jewelFuncList` line with `None` (design
  note 0007 §4.6), so the order cannot change the answer, and neither generator marks it.

## 9. Comparison, records, inventory, ratchet

### 9.1 Two tiers

- **Exact primitive tier** (L0 numerics, helpers, ModDB, luapat): the contracts in §8 apply. There
  is no ULP bound apart from approved numerics exceptions.
- **Release-gate tier** (L1–L6 outputs, applicable keys of a slice): the rule in §9.2.

### 9.2 Numeric comparison (release-gate tier)

For expected `e` and actual `a`:

1. NaN matches only NaN. An infinity matches only the same infinity.
2. Otherwise the value **passes iff** one of these holds:
   - `a` and `e` are bit-equal; or
   - `ulp_distance(a, e) ≤ N` **and** zero-ness agrees (both zero or both non-zero) **and**, for
     non-zero values, the signs agree. `N` is 4 by default. `ulp_distance` is measured on the
     monotone integer mapping of the bits; the sign of zero is ignored;
   - **only through a per-key override** that sets `rel`: `|a − e| ≤ rel · max(|a|, |e|)`, with
     zero-ness and sign still required to agree.
3. There is no absolute tolerance.

### 9.3 Other values and presence

The comparator returns one verdict per assertion of the release-gate tier and a list of advisory
findings. A path is **under** a prefix `P` when it starts with `P` followed by `/`; prefixes match
whole path segments, so `/MinionCount` is not under `/Minion`.

- **Exact values.** Bools, strings, `$t` and `$fn` leaves, and every value of an `exact_keys`
  path, pass only when their canonical encodings (§3.1) are equal. NaN therefore equals NaN, and
  `0` differs from `-0`. No tolerance applies. A `keys` path whose values are not both numbers is
  compared the same way, so a type mismatch fails.
- **Radius jewel functions.** In an L1 answer, the `func` of a `JewelFunc` mod's value compares
  by its `$fn` site only, and the value's `type` as a string; the marker's `key` is not compared.
  The key is a label the generator writes (`l1:<id>/value/func`), not PoB data, and a parser that
  names the function by its `jewelFuncList` entry cannot reproduce it. The captures PoB passed the
  function are invisible to L1; L2 and L3 check them through the tree pass (PLAN M5-20).
- **Required-present.** A `keys` or `exact_keys` path missing from our output is a non-pass
  (`MISSING`), whatever PoB's value, zero included.
- **Stale slice.** A `keys` or `exact_keys` path missing from PoB's output is not a candidate
  failure. The comparison stops with a `StaleSlice` error that names the path, and no record is
  written. The slice must be regenerated. An `[exclude]` path (§9.4) is exempt.
- **Required-absent.** An `absent_keys` path `P` is a non-pass (`PRESENT`) when our output has
  `P` itself or any path under `P`, whatever the value (`0`, `false` and `{"$t":"empty"}`
  included). Paths of our output under `P` are covered by this one assertion and are not
  reported again, not even as extras under a closed prefix. PoB's output must have neither `P`
  nor any path under it: such a path is a stale slice (`StaleSlice`, naming that path), as for
  `keys`. Excluded paths count on neither side.
- **Extra presence under a closed prefix.** A path we produce under a prefix declared `closed` in
  `outputs.toml`, and that PoB does not produce, is a non-pass (`PRESENT`) recorded at that path,
  whatever its value, unless it is excluded or under an absent key. Only paths strictly under the
  prefix are covered: an extra at the prefix's own path falls to the advisory tier.
- **Exclusions.** A path matching `[exclude]` (§9.4) is never compared, and exclusion beats every
  other rule here: closure, absence and the advisory tier. An applicable one (`keys`,
  `exact_keys` or `absent_keys`) is recorded `EXCLUDED`, even when one side lacks it. Any other
  one produces nothing.
- **Advisory tier.** It covers every other path of either output: outside the applicable set,
  not a path of our output under an absent key, not excluded, and not an extra under a closed
  prefix. Only differences are reported, and none of them enters the ratchet:
  - `differs`: both sides have the path, and §9.2 (with the tolerance §9.4 resolves for it) or the
    exact rule above fails;
  - `missing`: PoB has the path and we do not;
  - `extra`: we have the path, PoB does not, and the value is `false`;
  - **warning** (truthy extra): we have the path, PoB does not, and the value is truthy in Lua
    terms. Every value other than `false` is truthy, so `0` and `""` are too.

  A path whose values pass produces no finding.
- **Configuration errors abort.** A `StaleSlice`, or an `AmbiguousOverride` or
  `ExcludedOverride` (§9.4) on any compared path, the advisory tier included, stops the whole
  comparison: no verdict and no record is written for any path.

### 9.4 `tolerance.toml` (LOCKED)

<!-- example: id=tolerance schema=tolerance.v1 owner=M0-07 -->
```toml
schema = "tolerance.v1"

[default]
ulps = 4

[[override]]
keys = ["/TotalEHP", "/*MaximumHitTaken"]
levels = ["L4", "L5"]
ulps = 64
reason = "iterative solver in buildDefenceEstimations; measured max 41 ulps over L4 at 0ed218c5"
issue = "#123"

[[override]]
keys = ["/Speed"]
levels = ["L5"]
rel = 1e-12
reason = "measured max relative difference 3e-13 over L5 at 0ed218c5"
issue = "#124"

[exclude]
keys = ["/*WarningList/*"]
```

Schema `tolerance.v1`. Any field not listed here is an error (`UnknownField`), `abs` included.

- `schema` (required) is `"tolerance.v1"`.
- `[default]` (required) has exactly one field, `ulps` (required): an integer ≥ 0. `rel` in
  `[default]` is its own error (`RelInDefault`).
- Each `[[override]]` has:
  - `keys` (required): a non-empty list of globs;
  - `levels` (optional): a non-empty list of `L1` to `L6`. Without it the override applies at
    every level;
  - **exactly one** of `ulps` (an integer ≥ 0) and `rel` (a finite number with `0 ≤ rel < 1`).
    Setting neither is a missing field; setting both is an invalid value;
  - `reason` and `issue` (both required): non-empty strings.
- `[exclude]` (optional) has one field, `keys` (required): a non-empty list of globs.

**Glob grammar.** A glob is written in the encoded form of typed paths (§3.2, §3.4) and is
matched against encoded paths:

```
glob      = 1*( "/" segment )
segment   = literal / starred
literal   = a non-empty encoded key of §3.2: "#k" in plain decimal, or a string key with the
            escapes "~0" and "~1", "~2" or "~3" only in first position, and no raw "/", "~",
            leading "#" or leading "$". A literal never contains "*".
starred   = [ first *char ] "*" *( 1*char "*" ) *char
first     = "~0" / "~1" / "~2" / "~3" / any character except "/", "~", "*" and "$"
char      = "~0" / "~1" / any character except "/", "~" and "*"
```

- `*` matches any sequence of characters, the empty one included, within **one** segment. It
  never matches `/`. A glob matches a path only when it matches the path whole.
- `*` is always a wildcard. Two adjacent `*` are malformed rather than read as a recursive
  wildcard. A key that contains a raw `*` can only be matched through a wildcard.
- `*` can absorb the `#` that marks an integer key: `/*1` matches both `/1` and `/#1`, `/#*`
  matches `/#1` but not the string key `/~21`, and the literal `/1` never matches `/#1`.
- An empty segment is malformed. Globs therefore cannot name a path through an empty string key,
  which typed paths allow (§3.2); no PoB output has one.
- Any other glob is malformed (`MalformedGlob`).

**Resolution.** The tolerance of a compared path at level `L`:

- **Candidates** are the overrides that apply at `L` and have at least one glob matching the
  path. Each candidate is ranked by its **most specific** matching glob.
- **Specificity**, compared in this order:
  1. fewer `*`;
  2. more literal characters, which are the characters (Unicode scalar values, not bytes) of the
     encoded glob other than `*`, `/` included;
  3. a `levels` restriction ranks above none.
- **The most specific candidate wins.** Without a candidate, `[default]` applies.
- **Inheritance.** An override sets only the fields it lists. A `rel` override keeps `ulps` from
  `[default]`, and a value passes if either test passes. An `ulps` override has no `rel`.

The zero-ness and sign checks of §9.2 are required, not implied by `rel < 1`: when
`max(|a|, |e|)` is subnormal, `rel · max(|a|, |e|)` can round up to `max(|a|, |e|)`, so with
`rel = 0.9999999999999999`, `e = 0` and `a` the smallest subnormal the formula alone would pass.
Nor does `rel < 1` reject an infinity against a finite value; rule 1 of §9.2 does. `rel = 0` may
be written as the integer `0`; any other integer `rel` is an invalid value.

**Errors.** Each is a configuration error:

- the two errors below, which are found **per compared path**: every `keys`, `exact_keys` and
  `absent_keys` path, and every path of either output, whatever tier or rule of §9.3 then
  applies to it. Globs that overlap only on paths that are never compared are not an error.
  Either may be raised when the file is loaded or when a path is compared, and either aborts the
  comparison (§9.3):
  - two candidates of the winning specificity (`AmbiguousOverride`); a tie between less specific
    candidates does not matter;
  - a compared path that matches both `[exclude]` and any glob of an override
    (`ExcludedOverride`), whatever the override's `levels`, so a contradictory file fails at
    every level;
- every violation of the field rules above;
- a malformed glob.

### 9.5 Records

A record is keyed by **(mode, level, item, actor, assertion)**:

- `mode` is one of `oracle`, `parser`, `injected` or `production`.
- `assertion` is a typed path, `setup-mods`, `parse`, `result`, `dispatch` or `trace-valid`.
- A `setup-mods` record is an L4 record with actor `player` that covers the whole setup state:
  the ModDBs of every actor in `mods.json`, the enemy included (§5.2). It is `PASS` exactly when
  every actor's layers are byte-identical, order included.

The baseline files are TSV. The header line (`mode level item actor assertion status`) is followed
by one record per line, for example:

```
oracle	L4	life-inc-from-tree-warrior-l50	player	/Life	PASS
```

The status is one of `PASS`, `FAIL`, `MISSING`, `PRESENT`, `SKIP`, `EXCLUDED`, `DIVERGENCE` or
`ERROR` (the candidate crashed, timed out or broke the protocol for that item).

**TSV form.** A reader accepts only the canonical form, so a document parses exactly when it
round-trips:

- UTF-8 without a byte-order mark, at most 64 MiB. Every line, the last included, ends in one line
  feed, with no `\r`. There are no empty lines.
- The header line is exactly `mode`, `level`, `item`, `actor`, `assertion`, `status`, separated by
  single tabs. Each record line has exactly these six fields.
- `level` is `L0` to `L6`. `actor` is `-` exactly for the L0 to L3 records, whose items are not
  builds, and `player` or `minion` for L4 to L6. A record breaking this is rejected, when read
  and when built.
- `item` is non-empty. Neither `item` nor a typed-path `assertion` holds a C0 control character
  or DEL. A record whose typed path has one cannot be written, and building it is an error.
- Record lines are in strictly ascending byte order, so no key appears twice. No field holds a
  character below the tab, so this is also the order of the five key fields compared as bytes,
  one field after another.

**Production records.** `production` is never a pass metric (§9.7), so its records never enter
the ratchet: no baseline file holds them (`baseline/production/` does not exist, and a reader
rejects such a file), they are never regressions or improvements, and they never enter the
regression set or its hash (§9.6). They may still appear in the inventory-change listing,
marked advisory.

**Unrecordable output paths.** An output path that cannot be made into a record, because it holds
a control character or for any other reason, never fails the whole gate. At evaluation it makes
its item `ERROR`: every record of the item's mode, level and item is dropped, and each of the
item's applicable records (from its slice, so never from the candidate's output) is recorded
`ERROR`. An item without applicable records keeps no record.

### 9.6 Inventory and the two named runs

- The **inventory** is the set of records implied by `fixtures-inventory/` (fixtures and slices)
  together with the L0 to L3 golden ids. Each inventory item carries the sha256 of its input.
  Precisely, one side's inventory holds:
  - each **item**, keyed by level and id (a fixture id, or an L0 to L3 golden id), with its eval
    kind, the sha256 of its input and the sha256 of its goldens;
  - each **slice**, keyed by name, with the sha256 of its file;
  - the **game data**: the identity of the data directory the run mounts, the sha256 of one
    `<path>\t<sha256>\n` line per file the data manifest lists (plus `manifest.json`), in path
    order;
  - the **scoring policy**: the sha256 of each policy file, whole. The policy files are exactly
    `tolerance.toml`, `numerics-exceptions.toml`, `known-divergences.toml`,
    `crates/core/stats/outputs.toml` (closed prefixes) and `meta/dispatch.toml`. A file that
    scoring starts to read joins this list in the same change.
- The gate (§14) performs two named runs, both with the candidate engine and both scored by the
  **BASE comparator and BASE schema versions**:

| Run | Inputs, data, goldens, inventory, scoring policy | Purpose |
|---|---|---|
| `regression` | **BASE** | Did the candidate engine break anything that passed? |
| `proposed` | the PR's, after schema validation | What will the new baseline be? |

- **Policy per run.** The `regression` run is always scored with BASE's scoring policy and the
  `proposed` run with the PR's. A PR that loosens a tolerance therefore cannot hide a regression:
  the loosened policy scores only the `proposed` run.
- **Regression rule** (on the `regression` run only): a BASE `PASS` record that is now `FAIL`,
  `MISSING`, `PRESENT`, `SKIP`, `EXCLUDED`, `DIVERGENCE`, `ERROR` or absent. Any regression needs a
  **regression approval** bound to the head SHA and the regression set hash (§14.3).
  - **New records of a tracked item.** An item is tracked in a mode when the BASE baseline has
    records of it in that mode. A `regression`-run record the BASE baseline lacks, of a tracked
    item, is judged by its status: `PASS` is listed as a new record, needs no approval and is
    not an improvement; any other status (for example `PRESENT` for an extra path under a closed
    prefix) is a regression whose BASE status is absent. A record of an untracked item is a
    scope change instead (below).
  - `production` records are exempt: they are never regressions (§9.5).
  - The **regression set** is every regressed record with its BASE status (`PASS`, or `ABSENT`
    for a new record) and its status in the `regression` run (or `ABSENT` when it is absent).
    Its **hash** is the lowercase hex sha256 of a TSV document: the header line `mode`, `level`,
    `item`, `actor`, `assertion`, `base`, `status`, then one line per regressed record in record
    order with those seven fields. A lost `PASS` and a new failure at the same key therefore
    hash differently. A base update that leaves the set unchanged leaves the hash unchanged; any
    other regressed record, BASE status or status now changes it.
  - An **improvement** is a BASE record other than `PASS` that is `PASS` in the `regression` run.
    `production` records are never improvements.
- **Baseline rule** (on the `proposed` run): the PR's committed `baseline/**` must equal the
  `proposed` run's records exactly. Precisely, the committed baseline is one file
  `baseline/<mode>/<level>.tsv` in the TSV form of §9.5 for each mode other than `production` and
  level the `proposed` run has records for, and no other file (a file with only the header is not allowed). The files are
  compared byte for byte. A missing, unexpected or differing file makes the baseline **stale**:
  the gate fails, and no approval overrides it.
- **Inventory changes** are differences between BASE and PR inventory: added, retired or changed
  fixtures, slices, exclusions, goldens and scoring policy. Precisely: an item or slice only the PR
  has (added) or only BASE has (retired); an item whose eval kind, input sha256 or golden sha256
  differs, or a slice whose sha256 differs (changed); a policy file only one side has, or whose
  sha256 differs; or game data whose identity differs (`InventoryDiff.data`, computed by
  `RunInputs::diff`). They need an **inventory approval** (§14.3). They are listed, with their
  `proposed`-run status, and never count as improvements. Precisely, the listing holds every
  record of an added, retired or changed item, and every record whose status differs between the
  two runs or that only one run has, each with its status in both runs (absent where it has none).
  `production` records are listed separately, as advisory. The report also lists the game data
  change, and the selected fixtures that have no oracle record (§14.2).
- **Same-id input change.** A fixture whose id is unchanged but whose input sha256 changed is an
  inventory change. Its `regression` record uses the BASE input; its `proposed` record uses the new
  input. Both are reported.
- **Approvals are independent.** An inventory approval covers inventory changes, scope changes,
  protected-path changes (§14.3) and a pin bump's paths outside its scope (below), and nothing
  else. It never approves a regression in the `regression` run; that always needs a regression
  approval as well.
  The gate passes only when the baseline is not stale, an inventory approval is present if there
  are inventory changes, and a regression approval for the current regression set hash is present
  if there are regressions.
- When the PR changes no inputs, data, goldens or inventory, the two runs are identical and the gate
  runs once. Precisely: BASE's and the PR's inventories are equal and so are the sha256 of the game
  data each run mounts. Otherwise both runs are selected, each from its own side's inventory; on
  either side only items whose eval kind BASE supports are selected (§14.5). The records handed
  to evaluation must match: one record set only for a single run with no inventory changes, two
  for two runs, and each run's records only for items that run selected. Anything else is an
  error, not a verdict.
- **Scope changes.** A change to BASE's eval kinds (§14.5) moves records into or out of the gate
  without any inventory change in the PR. Evaluation lists them as **scope changes**: each
  `regression`-run record of an item the BASE baseline does not track in that mode (added;
  `production` records excepted), and
  each BASE baseline record whose item the `regression` run no longer selects (retired). A
  retired record is not an absent regression; the regression rule applies only to BASE records
  whose items are selected. Scope changes need an **inventory approval**.
- **Pin bumps** (ADR-0003 §7, amended 2026-12-13). A pin bump is a PR that changes
  `harness/pob.lock.toml`. Its scope is the pin, `data/` and `tests/crosscheck/`. The guard
  reports each changed path outside that scope, engine code and tests included, as an error, or
  as a warning when the head carries an inventory approval (§14.3), so the review still sees it.
  Its `proposed` run (new data and goldens) is reported as **new-pin expectation changes**,
  separately. Precisely, the listing of inventory changes and their records is headed as new-pin
  expectation changes instead; the approvals it needs are unchanged. An in-scope bump's
  `regression` run is expected to be unchanged. One that changes engine code has no such
  expectation: each BASE `PASS` it loses is a regression and needs a regression approval, as in
  any PR.

### 9.7 Parser mode and fallback

- `parser` mode builds the engine **without** the `oracle-fallback` feature, and uses a cold
  parser: no cache seeded from oracle data.
- A self-test injects an oracle-only line and asserts that its record is `FAIL` in parser mode.
- `production` mode (fallback on) is reported only as **fallback usage per level**: the number of
  lines resolved by fallback, by L1/L3/L4/L5. It is never a pass metric.
- For any fixture-level "fully matching" metric, these make the fixture non-pass:
  - a line our parser leaves with an `extra` remainder when PoB parsed it fully;
  - an unsupported-mechanic diagnostic.

### 9.8 Report, to-do list and score

These outputs are pure functions of their inputs. They carry no timestamps, their members come in
a fixed order, and every list is in key order (records in the order of §9.5), so one evaluation
always gives the same bytes. A record key is written as `mode`, `level`, `item`, `actor` and
`assertion`, and a status that is missing is written `ABSENT`.

**`report.json`** (`report.v1`) is pretty-printed JSON ending in a line feed:

- `schema`, `base_sha` and `head_sha` (40 hex digits each);
- `comparator`, the sha256 of the BASE comparator build;
- `verdict` (`pass` or `fail`) and `blockers`, a list of `stale-baseline`,
  `unapproved-inventory` and `unapproved-regressions`;
- `regressions`: `hash` (the regression-set hash, §9.6) and `records`, each a record key with
  its `base` and `now` statuses;
- `improvements` and `new_passes`: record keys;
- `changes`:
  - `group`: `inventory`, or `new-pin` for a pin bump;
  - `items`: each with `level`, `item`, `change` and `aspects` (any of `kind`, `input`,
    `golden`);
  - `slices` and `policy`: each with `name` (the slice name or policy file path) and `change`;
  - `records` and `advisory` (`production`): record keys with `regression` and `proposed`
    statuses;
  - `scope`: record keys with their `change`;
- `stale_baseline`: each with `path` (an excerpt) and `problem` (`missing`, `unexpected` or
  `differs`);
- `attribution`: one entry per attributed fixture, with:
  - `mode`, `level` and `item`;
  - `trace`: `valid`, or `invalid` when the fixture's `trace-valid` record does not pass, which
    makes the attribution untrusted;
  - `first` (or `null`), and `candidates`. Each divergence is
    `{pob, ours, actor, boundary, stages, paths: [{path, status}]}`, with instance keys in the
    `|` form of §7.2;
  - `unmatched_ours` and `unmatched_pob`;
  - `unmapped`, each with `actor`, `path`, `stages` and `pob_writers`;
  - `unscored`, each with `ours`, `path` and `problem` (§7.3).

**`report.md`** holds the same content for the PR comment:

- Its header carries the verdict, the BASE SHA, the head SHA and the comparator hash. The
  comparator hash is the sha256 of the running `tc-gate` build, built from BASE by the evaluate job,
  which holds the comparator; beside it stands the BASE commit the job's checkout was verified
  at.
- Each list shows at most 50 entries, then points to `report.json` for the rest. The attribution
  shows at most 50 fixtures, and marks each fixture whose trace is invalid as untrusted.
- The whole report holds at most 60,000 bytes. A report that would be longer ends at the last
  line that fits, followed by a line that points to `report.json`.
- Every untrusted string (item ids, paths, PoB writers and committed file names) appears as a
  code span. The span holds at most 200 printable ASCII characters, with any backtick, `|` or `\`
  replaced by `?`.

**`todo.jsonl`** groups the failing records of one run into clusters:

- **Failing records.** A failing record has any status but `PASS`, `SKIP` or `EXCLUDED`.
  `production` records are left out.
- **Target.** Each failing record goes to one target:
  - `checkpoint`: its fixture's first divergence, when it is of the record's actor, with that
    checkpoint and its stages;
  - otherwise `candidates`: the stages of the first candidate pair where the record's actor and
    path diverge, or else the declared writers of that actor's path as an unmapped key;
  - otherwise `unattributed`.
- **Lines.** There is one compact JSON line per cluster:
  `{rank, target, checkpoint, stages, records, items, examples}`. `items` counts the distinct
  items, and `examples` holds up to 5 record keys.
- **Ranking.** Clusters are ranked by record count. Ties go by target: `checkpoint` before
  `candidates` before `unattributed`, then by name.

**`score.json`** (`score.v1`) is one compact JSON line ending in a line feed. The trusted job
appends it, as is, to `history.jsonl`. It holds:

- `schema`, `commit` and `comparator`;
- `groups`: one per mode and level, in mode order (`oracle`, `parser`, `injected`).
  `production` is not a pass metric (§9.7) and has no group. Each group holds:
  - `records`;
  - `statuses`, every status of §9.5 in that order, zeros included;
  - `items`, and `items_passing`, the items with no failing record (`SKIP` and `EXCLUDED` do
    not count against an item).

The `crosscheck-scoreboard` workflow (`schedule`, nightly, and `workflow_dispatch`; `main` only)
produces and appends the line in two jobs (§14.6):

- `tc-gate score --candidate <tc> --work <dir> --out <file>` (job `score`, `contents: read`)
  runs the candidate built from the checked-out commit over that commit's L4 fixtures in the
  sandbox, scores them with that commit's goldens and policy, and writes `score.json`.
- `tc-gate scoreboard --score <file> --repository <owner/name> --commit <sha>` (job `append`,
  `contents: write`, environment `scoreboard`, tc-gate built from `main`) accepts the file only
  if `Score::parse` accepts it as one `score.v1` line of `<sha>`, and `GITHUB_REF` is
  `refs/heads/main`. It refuses a commit the history already scores, then writes the line
  `Score::to_json` produces (not the file's bytes) to `history.jsonl` on the `scoreboard` branch
  through the contents API. A missing branch is created through the git data API as a parentless
  commit whose tree holds only `history.jsonl`.

## 10. Reproducibility check

**Producer manifest.** `harness/producers.toml` lists every producer of a committed artefact:
container scripts **and** host-side generators (for example `golden/MANIFEST.json`, `trace
aggregate` → `meta/writers.toml` and `meta/dispatch.toml`, `datagen` normalisation). Each entry names
its output prefixes, relative to the repository root, and the task that introduced it:

```toml
schema = "producers.v1"
test_scripts = ["hello", "test_canon"]

[[producer]]
name = "selftest-producer"
kind = "container"
script = "selftest_producer"
args = ["stable"]
outputs = [".cache/harness/selftest_producer/"]
since = "M0-11"

[[producer]]
name = "golden"
kind = "container"
script = "golden"
outputs = [".cache/harness/golden/"]
since = "M0-10"

[[producer]]
name = "golden-regen"
kind = "host"
command = "crosscheck install --level L4"
outputs = ["tests/crosscheck/golden/L4/"]
since = "M0-10"

[[producer]]
name = "golden-manifest"
kind = "host"
command = "crosscheck manifest"
outputs = ["tests/crosscheck/golden/MANIFEST.json"]
since = "M0-10"
```

- `outputs` are the paths each producer **itself** writes, relative to the repository root. A
  directory ends in `/`.
- A container producer writes only through the framed stream (§2), so its `outputs` must lie under
  its script's `outputs` in `scripts.toml`; a unit test checks this.
- Host producers turn container outputs into committed paths: `golden-regen`
  (`crosscheck install --level L4`) validates the `golden` outputs and copies them into
  `tests/crosscheck/golden/L4/`, renaming `build.xml.txt` to `build.xml` (§5.4).
- `gen_geometry` (`harness/lua/gen_geometry.lua`) writes `edges.jsonl` and `summary.json` under
  `.cache/harness/gen_geometry/`: one record per connector PoB's `BuildConnector` draws, a `line`
  or an `arc` with the arguments of its primary `BuildArc` call. The host producer
  `geometry-install` (`geometry install`) checks the cache against the summary and copies
  `edges.jsonl` to `tests/crosscheck/golden/geometry/`; `crosscheck manifest` then records it.
- Producers of uncommitted cache data under `.cache/harness/` that a later stage reads (for
  example `dump_data` and `gen_numerics`) are listed too.
- A container producer's `args` are its script's fixed arguments (default none). A script whose
  only argument is a `fixture` and that is given none runs once per active L4 fixture of
  `fixtures-inventory/fixtures.toml`, in id order, as `golden` does.
- `test_scripts` lists the batch scripts whose outputs only their own smoke tests read (`hello`,
  `test_canon`, …). They are not producers and `repro` does not run them.
- **Host commands.** The registry `HOST_PRODUCERS` in `xtask/src/crosscheck.rs` lists every host
  command that writes under `tests/crosscheck/` or `.cache/harness/`, or writes `data/` or
  generated code, by its full command line after
  `cargo xtask` (for example `numerics-scan` or `crosscheck install --level L4`), with the function
  that runs it. `xtask`'s `main.rs` looks up the whole command line in the registry before anything
  else and dispatches a match from there. Every other subcommand is a match arm in `main.rs`, and a
  unit test reads those arms and requires each one to be in its `NON_WRITING` list, with the reason
  it writes no artefact. A new subcommand fails that test until it is registered as a producer or
  classified there, so the classification is a reviewed decision. The test also fails on any other
  `=>` line of that `match` but `_ =>`, such as a guarded arm or a pattern split over lines, so no
  arm escapes the scan.
- **Composite commands.** `cargo xtask crosscheck regen --level L4` is classified `NON_WRITING`:
  it writes nothing itself, but runs the `golden` and `trace` containers and then the registered
  host producers `crosscheck install --level L4` and `crosscheck manifest` (§5.4). `repro` runs
  the producers, never the composite.
- **M0-13 producers.** Container `dump-meta` (`.cache/harness/dump_meta/`); host `trace-aggregate`
  (`trace aggregate` → `meta/writers.toml`, `meta/dispatch.toml`), `stages-static` (`stages scan`
  → `meta/stages.static.toml`), `headline-keys` (`headline-keys` → `meta/headline_keys.toml`) and
  `parser-sections` (`parser-sections` → `meta/parser_sections.toml`). Their `--check` forms are
  `NON_WRITING`.
- **M1-03 producer.** Host `codegen` (`codegen` → `crates/core/src/stats/generated.rs`, the typed
  outputs of `tc-core` generated from `crates/core/stats/outputs.toml`). It reads no container
  output, so `--producer codegen` runs alone. `codegen --check` is `NON_WRITING`.
- **The check** (`cargo xtask crosscheck producers`, also run by a unit test on the committed
  files and before every `repro`) parses the manifest strictly (unknown keys, kinds or schema
  fail) and fails unless:
  - names are unique ids, `since` is a task id, and every output is a plain relative path inside
    `.cache/harness/` or `tests/crosscheck/`, or exactly `data/` (the `data` producer) or
    `crates/core/src/stats/generated.rs` (the `codegen` producer);
  - a container producer's script is a `batch` script of `scripts.toml` that accepts its `args`,
    and its outputs lie under the script's;
  - no output lies within another producer's output;
  - every `batch` script with `outputs` is a producer's script or in `test_scripts`, not both;
  - every registry command is exactly one `host` producer, and every `host` producer's command is
    in the registry.
- **Order of proof.** M0-11 builds the checker against a synthetic producer (one deterministic, one
  planted nondeterministic) and gives the first real proof on `golden`. Every later producer task
  takes M0-11 as a dependency and passes `repro` for its own outputs. The **final gate** per
  milestone (M0-18, and the exit criteria of later milestones) runs `repro` over all producers at
  once, host producers included.
- Host producers are re-run on each run's container outputs and compared byte for byte.

`cargo xtask crosscheck repro --runs 3 [--producer <name>…]`:

1. regenerates the selected artefacts (default: all producers);
2. in a fresh container (a fresh LuaJIT process) per run, on the oracle platform (`linux/amd64`,
   the pinned image);
3. with a different temporary checkout path per run;
4. and requires byte-identical output.

How a run works (`xtask/src/crosscheck/repro.rs`):

- `--runs` is 2 to 10; `--producer` may be repeated, each name once. Container producers run
  before host producers, each group in manifest order, so host producers always read the
  container outputs of the same run. Select a host producer together with the container producers
  it reads (`--producer gen_numerics --producer numerics-inventory`,
  `--producer golden --producer trace --producer golden-regen`,
  `--producer dump-meta --producer headline-keys`): the copy starts without any
  `.cache/harness/` output. `golden-regen` reads both the `golden` and the `trace` outputs, so
  selecting it needs both. Runs are sequential, as are the containers within a run.
- Each run gets a fresh copy of the checkout at `target/crosscheck/repro/<pid>-<nanos>/run-<n>`:
  every tracked and untracked file of the working tree that git does not ignore
  (`git ls-files --cached --others --exclude-standard`; a symlink fails the run), with directory
  modes kept, plus a copy of the pinned PoB checkout. No `.cache/harness/` output reaches the copy,
  and the selected producers' outputs are deleted from it before they run.
- Every producer runs against the copy as the copy's root, so nothing under the real checkout is
  written except below `target/crosscheck/`; repro refuses to run if `target`, `target/crosscheck`
  or `target/crosscheck/repro` is a symlink. The scratch directory is removed when repro ends, and
  directories left by a killed repro are removed by the next one once their process is gone.
- After each run, every file under the selected producers' outputs is hashed. Every output a
  producer lists must hold a file: a missing file, or a directory without files, fails the run.
  All runs must hold the same paths with the same bytes.
- **The final gate.** `.github/workflows/repro.yml` runs `repro --runs 3` over every producer
  nightly and on changes to `harness/`, `xtask/`, the fixtures and `meta/capture_points.toml`.
- **The synthetic producer.** `harness/lua/selftest_producer.lua stable` emits fixed bytes;
  `planted` also emits the `pairs()` order of 64 string keys, which is fixed within one LuaJIT
  process but changes with its string-hash seed. The manifest runs `stable`. The Docker smoke test
  re-runs it with `planted` and requires repro to name `planted.json` alone.

**Instability.** Any byte difference produces `target/crosscheck/unstable.json` and a non-zero
exit; a later run removes the file first. That artefact is **not committed**, and an investigation
task is opened. LuaJIT may vary string-hash or table layout between processes, so do not assume
otherwise. The investigation of the trace.v2 mod order is in §7.6. The file is JSON indented by
two spaces:

```json
{
  "runs": 3,
  "producers": ["selftest-producer"],
  "differences": [
    {
      "producer": "selftest-producer",
      "path": ".cache/harness/selftest_producer/planted.json",
      "offset": 13,
      "runs": [
        { "run": 1, "sha256": "<hex>", "len": 523, "excerpt": "{\"keys\":[\"key62\",…" },
        { "run": 2, "sha256": "<hex>", "len": 523, "excerpt": "{\"keys\":[\"key17\",…" }
      ]
    }
  ]
}
```

- `differences` holds each differing path once, in byte order, with the producer whose outputs
  hold it.
- `offset` is the first byte at which a run's file differs from the first run that wrote it (a
  file that is a prefix of another differs at its end). It is `null` when every run that wrote the
  path wrote the same bytes and only some runs did not write it.
- For a run that did not write the path, `sha256`, `len` and `excerpt` are `null`. Otherwise
  `excerpt` is the file's bytes from 32 before `offset` (or the start) to 64 after it, as lossy
  UTF-8 with control characters other than newline and tab, and zero-width and bidirectional
  format characters, removed.

## 11. Live oracle protocol (`harness/lua/oracle.lua`)

The protocol is JSON lines over stdin/stdout, using the live argv (§2, with `-i`). Logs go to stderr.
Each request is one `oracle-request.v1` object:

<!-- example: id=oracle-requests schema=oracle-request.v1 owner=M2-33 -->
```json
{"request_id": 1, "op": "hello"}
{"request_id": 2, "op": "parse", "line": "20% increased maximum Life"}
{"request_id": 3, "op": "node", "node_id": 12345}
{"request_id": 4, "op": "item", "raw": "Rarity: RARE\nTest Chest\nGarment\n"}
{"request_id": 5, "op": "build", "xml": "<PathOfBuilding2/>", "ops": [{"op": "alloc", "node_id": 123}]}
{"request_id": 6, "op": "scenario", "scenario": {"schema": "fixture-l4.v1", "id": "live-scenario-1", "description": "Level 1 Warrior, no tree", "mechanics": [], "attribution": "", "character": {"class": "Warrior", "ascendancy": "", "level": 1}, "tree": {"nodes": []}, "config": {"custom_mods": "", "input": {}}, "items": [], "skills": []}}
{"request_id": 7, "op": "edit", "xml": "<PathOfBuilding2/>", "ops": [], "edit": {"op": "set_variant", "node_id": 635, "effect_id": 20051}}
```

**Responses** echo the `request_id`:

- success: `{"request_id":n,"ok":true,…}`;
- failure: `{"request_id":n,"ok":false,"error":"…"}`. The server keeps running after a failure.

**Served ops.** The server answers four ops; every other op, including `parse`, `node` and `item`
of the schema, gets `ok:false` with the error `unknown op "<op>"` until the task that consumes it
adds it.

- `hello` answers `{"request_id":n,"ok":true,"op":"hello","pob":<pin>}`, where `<pin>` is the pin
  the host staged at `/in/pob.json` (§2), byte for byte. The client checks it against
  `harness/pob.lock.toml` before it uses a new container.
- `scenario` builds the fixture (`fixture-l4.v1`, in its JSON form; the host validates it first)
  exactly as `golden.lua` does, through `lib/golden_build.lua`, and answers with its golden files
  as JSON strings: `"op":"scenario","build_xml":…,"golden":…,"mods":…`, the bytes of `build.xml`,
  `golden.json` and `mods.json` (§5).
- `build` loads `xml`, applies `ops` (an `l6-ops.v1` list, §12.1) through `lib/l6_ops.lua` and
  answers `"op":"build","build_xml":…`, the build PoB saved.
- `edit` does the same, then makes one tree edit as PoB's tree view or variant popup does, and
  answers `"op":"edit","build_xml":…`. `edit` is `{op, node_id}` with `op` `alloc` or `dealloc`,
  or `{op: "set_variant", node_id, effect_id}`. Unlike an op, it may allocate a whole path or
  deallocate dependents; `cargo xtask crosscheck pathing` compares it with `tc_build::pathing`
  ([design note 0019 §7](notes/0019-tree-pathing.md)).

**Limits.**

- One request is at most 4 MB, and one response at most 32 MB.
- The client restarts the container on EOF, after a 30 s per-request timeout, and when the
  container hits its resource limits.
- The runner calls `newBuild()` before each build request.

**Client** (`xtask::harness::oracle::Oracle`). Requests go one at a time, with increasing
`request_id`s; a request over 4 MB is refused before any container starts.

- A transport failure (the container exits or is killed, a timeout, a byte cap, a response that is
  not JSON or names another `request_id`, or an unsolicited line) removes the container, and the
  request is retried **once** on a fresh one. If the retry fails too, the request fails; the next
  request starts another container.
- An `ok:false` answer is a result, not a failure: the container is kept.
- **Session rotation.** A container older than its `session_secs` (§2) minus the request timeout is
  replaced before the next request, so no request can outlive the in-container limit.

**Verification.** `cargo xtask crosscheck live` asks the oracle to build every active L4 fixture
and compares each answer with the committed goldens byte for byte, printing one verdict per
fixture (`match`, drift in the named files, refused, failed); it fails unless all match. With
`--out <file>`, run on a clean checkout, it also writes the report of §14.6.

## 12. Perturbation (L6), minimisation, replay fixtures

### 12.1 Ops and generators

Both sides apply the same op list:

- the Lua side through the PoB API;
- the Rust side through `tc_build::ops` (owned by M3-20; tree pathing for multi-node allocation is
  `tc_build::pathing`, owned by M4-04).

<!-- example: id=l6-ops schema=l6-ops.v1 owner=M3-20 -->
```json
[{"op": "alloc", "node_id": 123}, {"op": "dealloc", "node_id": 456}, {"op": "add_mod", "line": "+20 to Strength"}, {"op": "set_config", "key": "enemyIsBoss", "value": "Pinnacle"}, {"op": "set_level", "level": 72}, {"op": "remove_item", "slot": "Helmet"}, {"op": "set_variant", "node_id": 635, "effect_id": 20051}]
```

An op changes only what it names; an edit that PoB would make in several steps is refused.
`alloc` and `dealloc` take every node but starts, image-only nodes and multiple-choice options.
`set_variant` must deallocate nothing. The full rules are in
[design note 0019 §3](notes/0019-tree-pathing.md).

Generators are seeded, and each draws its candidates from data:

- `alloc` picks a node adjacent to the current allocation;
- `add_mod` picks a line that passes L1 in parser mode;
- `set_config` picks from the config options seen in fixtures.

### 12.2 Minimisation

- A divergence is identified by its **failure signature**: `(actor, assertion, mode, mismatch kind)`.
  The mismatch kind is one of `value`, `zero-ness`, `sign`, `missing`, `presence`, `type`,
  `nan-class` or `setup-mods`.
- ddmin shrinks the op list while the **same signature** still reproduces.
- The reduced case is then re-run on **both** engines from scratch, to confirm it.

### 12.3 Replay fixtures

<!-- example: id=replay schema=replay.v1 owner=M3-21 -->
```toml
schema = "replay.v1"
id = "replay-3f2a9c1e"
ops = [{ op = "alloc", node_id = 123 }]
publishable = true

[base]
level = "L4"
id = "life-inc-from-tree-warrior-l50"
sha256 = "0000000000000000000000000000000000000000000000000000000000000000"

[signature]
actor = "player"
assertion = "/Life"
mode = "parser"
kind = "value"
```

- Promotion (`xtask crosscheck promote`, maintainer only) checks two things:
  - the base hash matches an approved fixture in `fixtures-inventory/fixtures.toml`;
  - for an L5 base, the fixture's consent covers derived repros (`consent.derived_repros = true`).
  
  If the consent does not cover it, the repro stays private and is **never** committed.
- Goldens for replay fixtures are regenerated by the harness.

## 13. L5 publication (allowlist)

- `crates/build/src/publish_allowlist.toml` (versioned) lists the XML elements and attributes that
  may be published. The sanitiser keeps only allowlisted content. Any unknown element or attribute
  makes it **fail closed** with an error naming it; nothing is dropped silently.
- `xtask fixture add-build` prints the **exact sanitised XML** and its sha256. The contributor
  approves that exact text in the submission thread, and so does the maintainer. Only then is it
  committed.
- Consent records and raw submissions are kept **outside the repository**, by the maintainer.
- A fixture's metadata carries only an opaque consent id, plus `derived_repros = true|false`.

## 14. CI trust model

Two workflows share the work. Only the second one decides parity.

### 14.1 `ci` (`pull_request`; `permissions: contents: read`; no secrets)

Ordinary checks on PR code: fmt, clippy, tests, deny, deps-check, coverage, the WASM build and the
web checks. It is a required check for code health. It does **not** produce crosscheck results that
anyone trusts.

### 14.2 `crosscheck-gate` (`pull_request_target`; the default branch's workflow definition)

`pull_request_target` always runs the workflow file from the default branch, so a PR cannot edit
the gate that judges it. PR code runs in exactly three places: compiled in `build-candidate`,
executed inside a sandbox container in `collect`, and tested in `coverage-candidate`. None of them
can reach the plan, the driver or other inputs, and none can change what the BASE jobs download.
Jobs, in order:

1. **`plan`** (BASE code only; `statuses: read` and `pull-requests: read`, for the guard's approval
   check). Checks out the **BASE** SHA and builds `tc-gate`
   from it; the plan is refused unless the checkout is still at BASE with no change against it
   after the build. Records the run identity: repository, PR number, **head SHA**, **base SHA**, run id and
   run attempt. Reads each side's files (inventory, slices, goldens, tolerance, baseline, pin) from git
   objects, as data, with `read_tree`: each file at most 64 MiB (`STAGED_FILE_CAP`) and a side's
   files together at most 256 MiB (`PROPOSED_CAP`). It reads the game data directory the pin
   names (`data/pob-<sha8>/`) in two steps, `manifest.json` alone first, then only the files the
   manifest lists. It validates schemas and size limits. Runs the guard (protected paths and
   approvals §14.3, read only when a protected path changed; binary paths §1; PR size, `pob-bump` scope). **Selects the items and modes** for both named runs
   (§9.6), restricted to the protected inventory (§14.5). Stages their inputs and data directories: each
   run's fixtures at `inputs/<run>/l4/<id>/build.xml`, its game data at `inputs/<run>/data/`, and
   no golden. Each L4 request names its `build.xml` and its game data directory (the `data`
   field), so one candidate answers both runs.
   Writes the PR side's other files, its expected results among them, to `proposed.json`
   (`proposed.v1`), outside the staged inputs. Uploads `plan.json` (identity, selection,
   `proposed`, the sha256 of `proposed.json`, and the sha256 of every staged file), `proposed.json`
   and the staged inputs.
   If this job fails (the guard, or setup), **`plan-failed`** (BASE code, no checkout,
   `statuses: write`) publishes a fixed-text `failure` status on the head SHA. A PR that touches a
   protected path stops here until its head carries an inventory approval.
2. **`build-candidate`** (PR code; `permissions: {}`; no secrets; `persist-credentials: false`;
   no cache; an author environment, below). Checks out the **head SHA**, deletes every
   expected-result path (`tests/crosscheck/golden/**`, `baseline/**`, `selftest/**`) **before
   building**, and builds one static binary, `tc` (`--target x86_64-unknown-linux-musl`). Uploads it
   unarchived as `candidate-bin`. It never downloads `plan.json`, the inputs or the driver. The
   deletion keeps expected values out of the build by accident; it is **not** a secrecy boundary,
   since the goldens are public and the PR can carry copies under other names (§14.6).
3. **`collect`** (BASE code; `permissions: {}`; no secrets). Builds the driver from BASE, downloads
   `plan.json`, the staged inputs and `candidate-bin` from **this run id and attempt**, and verifies
   the staged files against `plan.json`. Runs the candidate as:

   ```
   docker run --rm -i --network none --read-only --tmpfs /tmp:rw,size=256m,mode=1777
     --memory 4g --pids-limit 64 --cpus 2 --cap-drop ALL --security-opt no-new-privileges
     --user 65534:65534
     -v <candidate-bin>:/tc:ro -v <run-inputs>:/in:ro
     <pinned static base image@sha256> /tc eval --protocol 1
   ```

   The driver is built before anything is downloaded, and downloads land under the runner's
   temporary directory, outside the checkout. The candidate runs with only that run's prescribed
   inputs and data mounted, and no `-e` flags, so no runner environment variables reach the
   candidate. The driver talks to the candidate over
   **framed stdin/stdout** (eval protocol v1: one request per selected item, one length-prefixed
   response per request). The driver owns framing, the per-item timeout (30 s), the per-run timeout,
   and byte caps (4 MiB per response, 512 MiB per run); a violation, crash or malformed frame is an
   `ERROR` record for that item (non-pass). The candidate has no writable mount and no network. The
   driver writes `results.json` (identity from `plan.json`, `candidate-bin` sha256, one result per
   item) and uploads it. The upload happens **outside** the container, so candidate code has no
   access to the artifact channel.
4. **`coverage-base`** (BASE code; `permissions: {}`) and **`coverage-candidate`** (PR code; like
   `build-candidate`, but nothing deleted) each run `cargo llvm-cov --workspace --json
   --summary-only` and upload the summary. They run in parallel with the jobs above.
5. **`evaluate`** (BASE code; `statuses: write`, `pull-requests: write`). Runs whenever `plan`
   succeeded, so a failed PR-code job ends as a rejection rather than a missing status. Downloads
   `plan.json`, `results.json`, `candidate-bin` and both coverage summaries from this run.
   Verifies:
   - `results.json` refers to **exactly** this `plan.json` (its sha256) and covers exactly its
     selection: no missing, extra or duplicate items;
   - the plan's head SHA and base SHA still equal the PR's current head and base (re-queried); if
     either moved, the evaluation is **stale**: no status is published and a fresh run is expected;
   - schemas and size limits;
   - `results.json`'s `candidate_sha256` equals the sha256 of the `candidate-bin` it downloaded.

   It applies the **coverage drop rule** (ADR-0005 §3): a floored crate with code at BASE fails the
   gate if its line coverage in the PR is more than 0.5 pp below BASE's, compared exactly in
   integers, or if the PR leaves it no instrumented line. A missing or invalid summary rejects the
   run. The PR's summary is PR output, so the
   rule catches honest regressions, not a PR that fabricates its report (§14.6). BASE's summary
   is not fully trusted either: `coverage-base` builds and tests every workspace member at BASE,
   including the build scripts and tests of members outside the protected judge crates. It has no
   permissions and no secrets, and the workflow lint allows the measurement in that job only, but
   merged code in an unprotected member can still skew BASE's numbers.

   Then it **recomputes every record** with the BASE comparator, applies the regression and baseline
   rules (§9.6), checks approvals (§14.3), writes `report.md` (with the BASE SHA and comparator build
   hash), publishes the commit status `crosscheck/gate` for the exact head SHA with the run's URL as
   its target, and posts the sticky comment: the workflow account's comment that starts with
   `<!-- crosscheck/gate -->` is edited, or created if there is none.

   Before judging, it checks that its own checkout is at the plan's BASE commit with no change
   against it after the build (`git status` shows nothing, ignored files such as `target/`
   aside, and no index entry hides a file from it), and rejects the results otherwise, or when
   there is no checkout; while BASE supports the `selftest` kind it
   also rejects a plan that selects nothing. The protected inventory is the self-test corpus
   (§14.4) and the L4 fixtures (§14.5):

   - each `selftest` item is judged against BASE's expected output with BASE's tolerance, and an
     item of any other kind fails, since BASE holds no expected output for it;
   - the L4 items are judged by the ratchet (§9.6). BASE's side is read from the commit of
     `evaluate`'s own checkout, so BASE is whatever the verified checkout holds. The PR's side
     comes from `proposed.json`, accepted only if its sha256 equals the plan's `proposed`. The
     selection is recomputed from the two inventories and the plan must hold exactly its L4
     items. The `regression` run is scored with BASE's goldens, slices and policy, the `proposed`
     run with the PR's.

   The approvals on the plan's head are read. A regression, an inventory change or a scope change
   without its approval, or a stale baseline, ends as `Blocked`: the status fails and names the
   reasons. If the approvals cannot be read, they count as absent and the report says
   "unreadable".

   **The L4 section of the report** (`### L4 records`) holds, each list capped at 50 entries:
   the regressions with the set hash; the number of improvements and new passing records; the
   inventory changes (or new-pin expectation changes), headed by the game data change, then
   items, slices, policy files, every record that differs between the runs, and scope changes;
   the selected fixtures with no oracle record; and the stale baseline files.

The plan and results are bound to one run attempt, so a gate run is retried with **Re-run all
jobs**. Re-running only the failed jobs mixes attempts, and `evaluate` rejects it.

**Events.** The gate runs on `opened`, `synchronize`, `reopened` and `edited`; an `edited` event
runs the jobs only when it changes the base branch, and a title or body edit gets its own
concurrency group so it cancels nothing. The repository's Actions event policy "Allow
pull_request_target for crosscheck-gate only" (enforcement active) allows `pull_request_target`
only for the workflow path `.github/workflows/crosscheck-gate.yml`, so no other workflow can run
on that trigger.

**Author environments.** `build-candidate` and `coverage-candidate` run in the environment
`gate-trusted` only when the head branch is in this repository and the PR author is an `OWNER`,
`MEMBER` or `COLLABORATOR`, and in `gate-external` otherwise. Fork-headed PRs are always external,
whoever opened them, since the fork's owner can push to the head; a deleted fork also counts as
external. Both exist in the repository settings, hold no secrets, and allow deployments only from
`main`, the branch a `pull_request_target` run is on. `gate-external` has the maintainer as a
required reviewer, so a maintainer reads an outside PR before its code runs at all; `gate-trusted`
has no reviewer. The workflow names them exactly; a renamed environment would be created anew
without its reviewer.

**Artifacts.** Any job, including a PR-code job, can upload and delete artifacts of its run through
the runner's token, and the outputs of a PR-code job are attacker-chosen. So:

- every artifact is downloaded by the **artifact id** from the uploading job's outputs, never by
  name, into the runner's temporary directory, and only from this run. A PR-code job can still
  upload artifacts named `plan` or `results`, but nothing reads them. An id it outputs is checked
  to be digits only, through `env:`, before it reaches `download-artifact`, and can only name an
  artifact of this run, which is then checked like any PR byte. Deleting and re-uploading an
  artifact gives it a new id, so the download fails closed.
- PR-code jobs upload single unarchived files, and BASE jobs download them with
  `skip-decompress: true`, so no BASE job unzips PR bytes. `evaluate` hashes `candidate-bin` in
  Rust and never runs it.

**Caches.** The workflow sets `cache-mode: none`, so no job restores or saves a cache. GitHub
already gives `pull_request_target` runs a read-only cache token unless a workflow asks for
`cache-mode: write`; `none` also keeps PR-code jobs from restoring entries that another run wrote.

**Event values** (the head SHA and PR number) reach scripts only through `env:`, never as
`${{ … }}` inside `run:` or a `github-script` script. Every checkout sets `persist-credentials:
false`, and only PR-code jobs set `ref`. `xtask/tests/workflow_lint.rs` checks, for this workflow:

- its exact `on:`, `permissions: {}` and `cache-mode: none` at workflow level, and every job
  declaring its own permissions and no cache;
- `build-candidate` and `collect` have `permissions: {}` and read no secret or token;
- `build-candidate` neither downloads nor depends on another job, and deletes the
  expected-result paths (`ExpectedNotDeleted`: a step running exactly `rm -rf
  tests/crosscheck/golden tests/crosscheck/baseline tests/crosscheck/selftest`, before any
  `cargo` step);
- no job with permissions checks out PR code, and PR-code jobs have an environment;

and for every workflow:

- every download is by one job-output artifact id from this run into `${{ runner.temp }}/`, with
  the digest check on, and a PR-code job's artifact is not decompressed;
- no `cargo` or `rustup` runs after a download or `git fetch` in the same job;
- privileged jobs (any job that can write, plus `plan` and `evaluate`) and every gate job other
  than `build-candidate` and `coverage-candidate` run only allowlisted commands, so no BASE job can
  fetch and check out PR code, and they never touch the candidate outside xtask;
- a download of a PR-code job's artifact follows a step that checks that id is digits only;
- jobs run on GitHub-hosted `ubuntu-` runners, and none calls a reusable workflow;
- no workflow with an untrusted trigger writes the cache, every job that can write has
  `cache-mode: none`, and only this workflow may write commit statuses, judged from the effective
  permissions (a job's own, else the workflow's; none at all counts as write);
- outside this workflow and `crosscheck-approve.yml`, no job that can write issues or pull
  requests runs in a workflow with a `pull_request*` or comment trigger;
- every action is pinned by commit SHA.

**What builds the judge.** The BASE jobs build and run one binary, `tc-gate` (`crates/gate`),
which links only three workspace crates: `tc-gate` itself (the guard and the gate jobs),
`tc-judge` (`crates/judge`: the driver protocol, plan and results, the comparator, tolerance,
inventory, records and baseline rules) and `tc-canon` (`crates/canon`: the canon codec). Each is
protected as a whole directory, so no unprotected file is compiled into the judge: per-file
protection inside a crate cannot work, since safe code anywhere in a crate can add an inherent
method that shadows a trait method the judge calls. Each crate root and binary carries
`#![forbid(unsafe_code)]`, so nothing in them runs before `main` without review, none is a
proc-macro, and their manifests and build scripts are inside the protected directories; the
workspace `Cargo.toml`, `.cargo/` and `rust-toolchain.toml` are protected too. A guard test reads
the crate graph of `tc-gate` from `cargo metadata` and checks all of this. rustup reads a legacy
`rust-toolchain` file before `rust-toolchain.toml`, and that file can name a toolchain by path, so
it is protected too. Every BASE job of the gate and approve workflows runs `test ! -e
rust-toolchain` before it installs the toolchain (the workflow lint requires it), since a
toolchain picked that way would build the gate itself; `plan` and `evaluate` also refuse a
checkout that holds one. `deps-check` allows
`tc-gate` no internal dependency but `tc-judge` and `tc-canon`. `tc-crosscheck` and `tc-core`
re-export the comparator and the codec under their old paths.

**Required checks:** `ci` and the commit status `crosscheck/gate`. When branch protection
requires the status (PLAN M0-17), it pins the source to GitHub Actions (`integration_id` 15368),
so no other app can satisfy it.

### 14.3 Approvals bound to commits

Approvals are commit statuses, not labels, so they bind to an exact SHA.

- A maintainer approves with a PR comment `/crosscheck approve inventory <head-sha>` or
  `/crosscheck approve regression <head-sha> <set-hash>`. The BASE-code workflow
  `crosscheck-approve.yml` (`issue_comment`) checks that the commenter has `maintain` or `admin`
  permission and that `<head-sha>` is the PR's current head, then sets the status
  `crosscheck/approval-inventory` or `crosscheck/approval-regression` **on that SHA**. Its
  description is `base <base-sha>` or `base <base-sha>, set <set-hash>`: the base SHA at approval
  time and, for regressions, the hash of the approved regression record set (shown in the gate
  report). Its target URL is the comment. xtask reads the comment by id through the API, so no
  comment text reaches a script. A 403 on the commenter's role, which may be a rate limit, fails
  the run instead of being taken for a non-maintainer.
- **Statuses point at comments.** Readers (the guard and `evaluate`) take the newest status of each
  approval context on the head, and count it only if the workflow account set it as `success`,
  its target URL is exactly the comment's URL, the comment is on this PR and was never edited
  (GraphQL `lastEditedAt` is null; a reaction is not an edit), its command names this head and
  this context, the
  description is exactly what that command produces, and its author holds `maintain` or `admin`
  now. A comment or role that answers 403 or 404 approves nothing; other API failures are errors.
  **Editing the comment voids the approval.**
- **Approving does not re-run the gate.** The maintainer re-runs all jobs of the PR's latest gate
  run (`docs/maintainers.md`).
- **Pushes invalidate.** A new push creates a new head SHA, which has no approval status.
- **Base updates re-run.** The gate re-runs when the base moves (branch protection requires branches
  to be up to date). An inventory approval on an unchanged head stays valid; a regression approval
  stays valid only if the re-run produces **the same** regression set hash.
- Approvals never cover each other: an inventory approval never approves a regression.

### 14.4 Bootstrap profile and negative probes

- The required gate must pass on a healthy PR. Its protected inventory holds the **positive**
  self-test corpus, and since M1-21 the L4 fixtures (§14.5). The corpus: synthetic items that the stub candidate (`tc eval`, kind
  `selftest`) answers correctly. The corpus lives in `tests/crosscheck/selftest/` (protected):
  `inventory.toml` lists the item names, `tolerance.toml` the tolerance (4 ULPs), and each item
  has `inputs/<name>.json` (`{"terms": […]}`) and `expected/<name>.json` (`count`, `sum` and
  `product`, folded left to right). `plan` stages every input under `inputs/selftest/`;
  `evaluate` loads the corpus from its BASE checkout and compares every answer at L1. An empty
  inventory, a repeated name or a missing expected output fails the load, and so the run.
- **Negative probes** run in a separate workflow, `gate-selftest.yml` (BASE code; nightly, on
  every change on `main` to gate code, any crate, the workspace manifests or
  the toolchain, and on demand): `tc-gate selftest --candidate <probe_candidate> --work
  <dir>`. It builds a synthetic repository under `<dir>` from the checkout's self-test corpus and
  comparator source, plus one L4 fixture (a `main` base, a plain head changing an unprotected
  file, a swap head), and
  serves a synthetic GitHub in memory, so no probe touches the network. The candidate is the
  `probe_candidate` binary, which answers BASE's expected outputs, skewed by a given number of
  ULPs. For L4 items it answers as `--l4 <answers>` says (`healthy`, `flip`, `proposed-off`,
  `proposed-skewed` or `goldens`) from the staged inputs at `--inputs <dir>`. `collect` runs on the host through the real session code; the real sandbox is exercised
  by `gate_docker`, which the nightly and manual runs also run. It drives the same
  `guard`/`plan`/`collect`/`evaluate` code over a **healthy control**, correct answers on the
  plain head that must pass, and controlled probes whose expected outcome is **rejected**:
  - **5-ULP probe:** a probe candidate off by 5 ULPs on one key → record FAIL;
  - **malformed-artifact probe:** truncated, extra-item, duplicate-item and wrong-plan-hash
    `results.json` → rejected by validation;
  - **stale probe:** a plan whose head or base no longer matches → no status;
  - **comparator-swap probe:** a synthetic PR head whose comparator source accepts everything. The
    guard must refuse it without an approval; with a valid approval status on that synthetic SHA
    it reaches evaluation → still FAIL, and the report shows the comparator hash and the verified
    BASE commit. This proves the guard and approval path. It cannot prove that the running build
    is BASE's: that is guaranteed by the workflow, which `workflow_lint` holds (`evaluate` builds
    xtask from its BASE checkout and never checks out or fetches PR code);
  - **judge-not-at-base probe:** correct answers evaluated from a checkout of the swap head
    instead of BASE → rejected;
  - **dirty-judge probe:** answers 5 ULPs off, evaluated from a BASE checkout whose comparator
    source was rewritten to accept everything, as a build script could → rejected.

  Eight more probes cover the L4 ratchet, for 19 runs in all with the control. Each must end in
  a gate failure with exactly the ratchet blockers listed, unless noted:

  - **l4-flip:** an answer that turns a passing record into a failing one → stale baseline and
    unapproved regressions;
  - **loose-tolerance:** a head that loosens the tolerance, without an inventory approval. Its
    answers are healthy in the `regression` run and 5 ULPs off, within the loosened tolerance,
    in the `proposed` run → unapproved inventory changes only;
  - **golden-edit:** a head that edits a golden, without an approval. Its answers match BASE's
    golden in the `regression` run and the edited one in the `proposed` run → unapproved
    inventory changes only;
  - **stale-baseline:** a head whose committed baseline is not the `proposed` run's → stale
    baseline;
  - **data-only:** a head that changes only the game data and commits the baseline the
    `proposed` run moved to, without an approval → unapproved inventory changes only;
  - **golden-reader:** a candidate that answers from any `golden.json` among its staged inputs
    finds none → stale baseline and unapproved regressions;
  - **proposed-mismatch:** a `proposed.json` that is not the plan's → rejected;
  - **plan-mismatch:** a plan without the inventories' L4 items → rejected.

  `gate-selftest` passes only if the control passes and every probe is rejected as expected. It must be green before branch
  protection requires the gate (PLAN M0-17), and a failure opens an issue.

### 14.5 Eval kinds and the protected inventory

The protected inventory includes the game data, `data/`: a change to its identity is an inventory
change (§9.6).

The gate selects only items whose **eval kind** BASE's driver supports (`driver/kinds.toml`, a
protected path). An item joins the protected inventory when both hold:

1. its eval kind is merged into BASE; and
2. its producer has passed `repro` (§10).

Until then the producing task proves its records with a separate, non-gating acceptance check
(`cargo xtask crosscheck run --kind <k>` in `ci`), and the gate does not select them. When a kind
joins or leaves BASE's `kinds.toml`, the next gate run lists the records it brings in or takes out
as scope changes (§9.6), which need an inventory approval. The first gate run that selects
`l4-oracle` needs one.

For `l0-numerics` and `l0-helpers` that check is `cargo xtask crosscheck run --kind <kind>`, after
`cargo xtask harness run gen_numerics`; `--target wasm32` runs the same scoring as `wasm32-wasip1`
under Node's built-in WASI, with the repository preopened. It scores every case of the kind under
the contract of §8.1 and prints one line per `fn`: cases, bit-exact, excepted, the largest ULP
distance and the failed ids. A helper without an implementation is listed as unimplemented, and
fails the `l0-helpers` run like a failed case. Either run also fails, before scoring counts, when
the corpus does not match `numerics_inventory.toml`: an inventoried function, operator or
`string.format` conversion with no case, a corpus `fn` the inventory does not list, an
unimplemented `fn` that is not a `[[defined]]` helper, or a `fn`'s case ids not strictly
increasing. At 0ed218c5 every primitive and every helper is bit-exact on the corpus. Two primitives
needed PoB's own code paths:

- `math.log` and `^`/`math.pow` call the C library, which in the image is musl 1.2.4 with Arm's
  optimized-routines `log`, `log2` and `pow`. `pob_math` ports those; the `libm` crate's fdlibm
  versions differed by up to 2 ULPs on about 6% of the `pow` cases.
- `string.format`'s `%.Nf` in the image's LuaJIT prints some numbers below 2^-506 from limbs that
  its decimal conversion overwrote, not as `0`: `%.0f` of the smallest subnormal is `906459072`.
  Measured in the image, every value from 2^-506 up prints correctly, the largest affected value
  found is `0x1.fffffffffffffp-507`, and which smaller values are affected depends on the mantissa
  and the precision (`%.0f` of 2^-k stays `0` up to k = 560). Upstream LuaJIT later guards this
  case; `pob_math` follows the image.

| Eval kind | Joins the protected inventory |
|---|---|
| `selftest` | M0-19 |
| `l0-numerics` | after M0-15 |
| `l0-helpers` | after M1-05 |
| `l0-moddb` (all records) | after M1-09 (`L0-M1`), all since M2-06 |
| `l4-oracle` (setup-mods, outputs) | M1-21 |
| `l1-parser`, `l2-parser` | after M2-07, M2-34 |
| `l3` | after M2-29 |
| `injected` | after M3-02 |
| `l4-parser`, `l5` | after M3-16, M3-19 |

### 14.6 Residual limit and consequences

**Residual limit, stated plainly.** The candidate is arbitrary PR code. Inside its sandbox it can
still return fabricated values (for example expected numbers copied into source under another
name). No black-box parity gate prevents that. **Code review of every PR remains mandatory.** The
gate guarantees that the judge, the selection, the expected values, result collection and result
identity are not under the PR's control.

- Changes to the comparator, guard, schemas, driver, eval kinds or workflows take effect only
  **after** merge, and `gate-selftest` re-proves them.
- Live, pin-bump and drift jobs follow the same split: a credential-free job runs the oracle, and a
  separate BASE-code job validates identity and artefacts, then opens a PR or issue, or pushes to
  `scoreboard`.
- **`crosscheck-live`** (`schedule`, nightly, and `workflow_dispatch`; workflow-level
  `permissions: {}`) is that split for live mode (§11):
  - `live` (`permissions: {}`, no token, no secret) runs `cargo xtask crosscheck live --out` and
    uploads `live.json` unarchived. The report (`tc_judge::live::LiveReport`, `live-report.v1`) is
    one JSON line: `schema`, `commit`, `pob` (`commit` and the image digest) and `fixtures`, one
    `{id, verdict}` per active L4 fixture in id order, with `files` for a `drift`. It holds no
    oracle error text.
  - `report` (`contents: read`, `issues: write`; on `main` only, after `live` whatever its
    outcome unless the run was cancelled) checks that the artifact id is digits only, builds `tc-gate` from the same commit and runs `tc-gate live-report`. It reads
    `live.json` as untrusted data and accepts it only from a clean checkout of the run's commit,
    and only if the report names that commit, the pin of its `harness/pob.lock.toml` and exactly
    its active L4 fixtures. Unless every fixture matched, it opens the issue
    `crosscheck-live: live PoB differs from the goldens`, or comments on the open one the workflow
    opened, and fails the run. A missing report (the `live` job uploaded none) and a rejected one
    are filed the same way; the issue text is built from validated values only. It is the only
    job that files the issue.
  - `xtask/tests/workflow_lint.rs` pins the triggers, `permissions: {}` at workflow level and on
    `live`, exactly these two jobs with these permissions, no secret or token in `live` or the
    workflow-level `env` in any expression form, an unarchived upload and a download with
    `skip-decompress: true`, the legacy toolchain check before `report` installs the toolchain,
    and the `report` condition `!cancelled() && github.ref == 'refs/heads/main'`.
- `crosscheck-scoreboard` is pinned by `xtask/tests/workflow_lint.rs`: exactly the triggers
  `schedule` and `workflow_dispatch`, `contents: read` for
  `score` and `contents: write` for `append`, and `append` runs only on `main`
  (`if: github.ref == 'refs/heads/main'`) in the `scoreboard` environment. `score` runs the
  candidate in the sandbox with a token that cannot write; `append` is the only writer (§9.8).

## 15. Data dump v0 (`harness/lua/dump_data.lua`)

The raw input of the data pipeline (ADR-0002 §1, scope v0 in §6). It is regenerated on demand and
never committed: `cargo xtask harness run dump_data` writes it under `.cache/harness/dump_data/`.
Every file is one canon document in the nested form (§3.3), or one per line for `.jsonl`.

| File | Content |
|---|---|
| `constants.json` | `data.misc`, every table that `Data/Misc.lua` returns under its `data.*` name, `data.weaponTypeInfo` and `data.unarmedWeaponData` from `Modules/Data.lua`, with PoB's in-memory values, and `data.characterMeleeSkills` with each default attack's gem resolved as `Data.lua` resolves it, named by its `data.gems` id, or `false` where none resolves |
| `enums.json` | `ModFlag`, `KeywordFlag`, `SkillType` (`Data/Global.lua`). PoB has no mod-type table, so none is dumped |
| `classes.json` | `{"classes": …}`: `tree.classes` as PoB holds it, keyed by `integerId`, with `startNodeId` and PoB's `ascendancies[0] = {name = "None"}`; the `class.classes` alias of `ascendancies` is left out |
| `high_precision_mods.json` | `highPrecisionMods` and `defaultHighPrecision` |
| `tree.json` | `treeVersion`, PoB's `scaleImage` and `size`, and from `tree.lua`: `min_x`, `max_x`, `min_y`, `max_y`, `constants`, `groups`, `jewelSlots` |
| `nodes/part-NNN.jsonl` | one node per line, ascending by id, split so that no part exceeds 32 MiB |
| `bases.jsonl` | one item base per line, `data.itemBases[id]` as PoB holds it after `Modules/Data.lua` (with its `id` and `implicitLines`), ascending by id, plus `renamedFrom`: the pre-1.0 names `data.renamedBases` maps to its name, ascending, when it has any |
| `uniques.jsonl` | one unique item per line, `{"text": …, "type": …}`: its text and the name of its `data.uniques` list (`axe`, …, `race`, `generated`, `new`), by list name and then in PoB's list order |
| `rares.jsonl` | one rare template per line, `{"text": …}`, in `data.rares` order |
| `item_mods.jsonl` | one item mod per line, `{"id": …, "mod": …, "set": …}`: every `data.itemMods` set but `Runes` (`Item`, `Flask`, `Charm`, `Jewel`, `Corruption`, …), by set and then id |
| `runes.jsonl` | one rune or soul core per line, `{"name": …, "slots": …}`: `data.itemMods.Runes[name]`, its mod per slot kind, ascending by name |
| `skills.jsonl` | one skill per line, `data.skills[id]` as PoB holds it after `Modules/Data.lua` (with its `id`, `modSource` and processed mods), ascending by id. Each `statMap` holds only its own stats, without the `_grantedEffect` back-reference PoB sets on it; the stats its metatable copies in from `data.skillStatMap` on first read are not in it. Functions are `$fn` markers keyed `skill:<id>/<path>` |
| `gems.jsonl` | one gem per line, `data.gems[id]` after `setupGem`, ascending by id. PoB's `grantedEffect`, `grantedEffectList` and `additionalGrantedEffects` hold skill tables; the record leaves them out and has `grantedEffectIds`, the ids of `grantedEffectList` in its order |
| `skill_stat_map.jsonl` | one stat per line, `{"map": …, "stat": …}`: `data.skillStatMap[stat]`, ascending by stat. Its mods are templates whose `value` is optional: flag mods (`flag`) and skill-data mods (`skill`, `LIST`) carry theirs, as do a few with a fixed value; the others have none, and the skill's stat value supplies it (374 of the 1,087 mods at the pin have a `value`) |
| `config_defaults.json` | the config tab of a new build after `ConfigTab:BuildModList`: `player` and `enemy` (its mod lists in insertion order), `enemyLevel`, and the active set's `inputs` (the options' default states) and `placeholders` (design note 0003 §5.3). Its mods are at `/player/*` and `/enemy/*`, which datagen round-trips like the node mods; the manifest's `mod_paths` names only the node files |
| `config_options.jsonl` | one entry of the config tab's option list (`Modules/ConfigOptions.lua`, as `ConfigTab` reads it) per line, in PoB's order: a section header (`section`, `col`), a label (`label` and show rules, no `var` or `type`) or an option. Functions (`apply`, a computed `tooltip`, `tooltipFunc`) are `$fn` markers keyed `configOption:<var>/<path>`; a `var` that repeats adds `#<n>` from its second option on (`configOption:<var>#2/apply`). A section or label holds no function |
| `manifest.json` | schema `dump-data-manifest.v0`, below |

**Node line.** `tree` is the node exactly as `TreeData/<ver>/tree.lua` gives it; the script
re-reads that file, because PoB changes the loaded tables in place (it splits `stats`, replaces
`group` with a table and overwrites the `id` of attribute and variant options). PoB's computed fields keep
PoB's names: `id`, `type`, `x`, `y`, `angle`, `linkedId`, `sd`, `mods` (one entry per stat line:
`list`, `extra`, `combined`), `modList`, `modKey`, `unknown`, `extra`, `keystoneMod`, and `options`
(the same stat fields for each option of a switchable, attribute or multiple-choice variant node,
read without inheriting the parent's).

**Order.** `modList` keeps PoB's `AddMod` order: the mods of each fully parsed line in line order,
then the class-start `Condition:ConnectedTo<Class>Start` mods. ModDB sums run in insertion order
and exactness depends on it, so it is not re-sorted. The §3.5 sort applies to comparison artefacts
such as `mods.json`, not to dump inputs whose order is significant. `sd`, the per-line `mods` and
each parser result in `mods[i].list` keep PoB's order too. `linkedId` is a **set**, sorted
ascending (see the nondeterminism note below).

**Per-line entries.** `mods[i]` records PoB's parse of stat line `i`:

- `list` is present when the parser matched, and `extra` is the unparsed remainder.
- An entry with both is a partial parse, which PoB keeps out of `modList`: 294 entries at the pin,
  163 of them with a non-empty `list`.
- An entry with `extra` and no `list` is a line the parser did not match (253 at the pin).
- `{"$t":"empty"}` is a line for which the parser returned neither (9 at the pin).
- `{"combined":true,"list":{"$t":"empty"}}` is a line that PoB joined to an earlier line, whose
  combined text then parsed (19 at the pin).
- When no combination parses, `list` and `extra` are those of PoB's last combination attempt,
  so `extra` can hold text from the following lines.

A node with any unmatched line is `unknown` (217 at the pin); one with any partial parse is
`extra` (283).

**Mod paths.** `manifest.json` declares where mods are in a node line, as typed paths (§3.4) in
which `*` matches any one key: `/keystoneMod`, `/modList/*`, `/mods/*/list/*`,
`/options/*/modList/*` and `/options/*/mods/*/list/*`. `xtask model-roundtrip` (design note 0001
§6) converts every mod at these paths.

<!-- example: id=dump-manifest schema=dump-data-manifest.v0 owner=M1-01 -->
```json
{"counts":{"bases":1910,"classes":10,"config_options":675,"functions":568,"gems":1244,"item_mods":10515,"minions":641,"nodes":5422,"rares":118,"runes":318,"skill_stat_map":1015,"skills":1842,"uniques":443},"files":[{"path":"constants.json","records":1},{"path":"enums.json","records":1},{"path":"classes.json","records":1},{"path":"high_precision_mods.json","records":1},{"path":"tree.json","records":1},{"path":"nodes/part-000.jsonl","records":5422},{"path":"bases.jsonl","records":1910},{"path":"uniques.jsonl","records":443},{"path":"rares.jsonl","records":118},{"path":"item_mods.jsonl","records":10515},{"path":"runes.jsonl","records":318},{"path":"skills.jsonl","records":1842},{"path":"gems.jsonl","records":1244},{"path":"skill_stat_map.jsonl","records":1015},{"path":"minions.jsonl","records":641},{"path":"config_defaults.json","records":1},{"path":"config_options.jsonl","records":675}],"mod_paths":{"nodes":["/keystoneMod","/modList/*","/mods/*/list/*","/options/*/modList/*","/options/*/mods/*/list/*"]},"schema":"dump-data-manifest.v0","tree_version":"1_0"}
```

**Not dumped, deliberately:** rendering fields (`overlay`, `sprites`, `targetSize`, `rsq`, `size`
per node, asset handles), `nodesInRadius` and `attributesInRadius` (they hold references back to
nodes), and the legion (timeless jewel) nodes, which are v2 scope (ADR-0002 §6).

**PoB quirks, dumped verbatim:**

- `keystoneMod.source` is `"Tree<id>"` with no colon (`PassiveTreeClass:ProcessStats`), unlike the
  `"Tree:<id>"` of every other node mod.
- Lines PoB cannot parse stay as they are, in the per-line shapes above.
- 14 connection targets are not nodes of the tree (PoB logs `missing node`): 950, 5162, 10889,
  16732, 24665, 26353, 28429, 35715, 39383, 45406, 50198, 51916, 54579 and 62386. They stay in
  `tree.connections` and, as in PoB, are absent from `linkedId`.

**PoB nondeterminism (normative).** LuaJIT seeds its string hash per process
(`g->str.seed = lj_prng_u64`), so `pairs()` order over a table holding a string key can change
between runs of the same PoB:

- `PassiveTreeClass:PassiveTree` sets `self.nodes.root = nil`, which gives the node table a string
  slot, and builds `linkedId` by `pairs()` over it. PoB's `linkedId` order, and with it the
  tie-break between equal-length paths in PoB's pathing, therefore varies between processes. The
  dump writes `linkedId` sorted. Comparisons of pathing results must not assume PoB's tie order,
  and our engine uses a documented deterministic tie rule.
- `scan()` in `Modules/ModParser.lua` iterates its pattern tables with `pairs()`; a line whose best
  candidates tie on index, end index and pattern length gets whichever PoB visits first. The L1
  v0 generator (§8.3) checks `specialModList` for the lines of tree `0_5` and finds no such tie;
  ties in the other pattern-scanned lists (`formList`, the pre-flag, tag, skill-name and flag
  lists) are found by the generators of M2-03 and M2-04 and scored by the tie rule of §8.4. Until
  then a `repro` difference in a node's `mods` is investigated as a possible tie.
- `mergeStatSet` (`Modules/CalcActiveSkill.lua:87`) adds a skill's stat mods in `pairs()` order
  over stat ids. `calcs.perform` adds items, buffs and debuffs to the actor ModDbs in `pairs()`
  order over slot and buff names (`Modules/CalcPerform.lua:1678`, `:3366`, `:3380`). It also keeps
  the first non-Vaal guard skill that `pairs()` reaches (`:3343`). Mod order inside those layers
  therefore varies between processes, and a few builds get seed-dependent results. §7.6 gives the
  canonical order of state captures and the treatment of such results.

## 16. Parser dump (`harness/lua/dump_parser.lua`)

`cargo xtask harness run dump_parser` writes the pattern tables of `Modules/ModParser.lua`, which
it reaches through `debug.getupvalue` on `parseMod`, to `.cache/harness/dump_parser/`, in nested
canon form (§3.3). Design note 0007 §3.1 gives the record shapes; this section gives the files
and the rules they hold to.

| File | Records | Content |
|---|---|---|
| `patterns.jsonl` | 7,874 | `{list, pattern, value}` per entry of the 19 lists, ascending by list name and then pattern bytes |
| `locals.json` | 1 | the module locals the functions read: `conquerorList`, `gemIdLookup`, `triggeredGemIdLookup` |
| `globals.json` | 1 | `{data, reads}`: the `data` fields no other file carries, and where each field read is |
| `functions.jsonl` | 1,728 | `{key, site, last_line, source_digest, upvalues}` per recorded function, ascending by key |
| `manifest.json` | — | schema `dump-parser-manifest.v0`: per-list `counts` and the `files` above |

- **Function keys.** `parser:<list>/<pattern>[/<path>]` for a function in a table, with the
  pattern and path escaped as canon keys (§3.2); `<owner key>/upvalue:<name>` for a closure a
  recorded function captures; `local:<name>` for a helper all functions share, recorded once.
  Every `$fn` marker matches exactly one record by key and site, and every record one marker;
  datagen fails otherwise.
- **Digests.** `source_digest` is the first 16 hex digits of the SHA-256 of the source lines
  `linedefined..last_line`, whitespace runs collapsed to one space and the ends trimmed. A
  handler bound to a digest is unbound when PoB edits its source, including a helper or closure
  it captures, since those are records of their own.
- **`data` reads** are found in the source text as `data.<field>`. The dump fails if a recorded
  function uses the `data` token any other way (an alias, an index with `[`, a call argument, a
  return value, a table item, a declaration), unless its site is on the dump's reviewed list of
  sites that declare a `data` of their own (20 at 868135ae: parseMod's loop variable and the
  radius jewel functions' parameter). A new such site fails the dump until it is reviewed.
- **Tests.** `cargo xtask harness run test_dump_parser` checks these guards on synthetic
  closures (`lib/parser_functions.lua`): helper cycles, a name holding several functions, one
  function under two helper names (refused) and each use of `data`.
- **Determinism.** Every file is byte-identical across runs (the Docker test runs the dump
  twice). `data.gemForBaseName`, which PoB fills in `pairs()` order (§15), is cut to the
  `… support` names, each of which the dump asserts exactly one gem claims.

Datagen copies the patterns, locals and globals files to `data/pob-<sha8>/parser/` and the
function records into the functions file, and lists the parser files in the manifest's `parser`
section, apart from the `files` the web app fetches.
