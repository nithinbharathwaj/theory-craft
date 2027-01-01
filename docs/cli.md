# The `tc` command line

`tc` is the engine's command-line front end. Build it with `cargo build -p tc-cli`; the binary
is `target/debug/tc`.

`tc calc` and `tc diff` read the theory-craft checkout at or above the current directory: the
nearest directory that has `tests/crosscheck/golden/L4/`. They use its one game data directory,
`data/pob-<sha8>/`, and PoB's own mod parses (oracle mode).

## `tc calc <xml|code|fixture-id>`

Calculates a build. The argument is read as the first of these that applies:

1. A file path. The file holds build XML if its first non-blank character is `<`; otherwise it
   holds a build code.
2. An L4 fixture id (`[a-z0-9][a-z0-9-]*`), such as `empty-warrior-l1`: the fixture's
   `build.xml`. A build code never looks like a fixture id.
3. A build code.

It prints the player's output, one `<typed path> = <value>` line per key in path order (values
in canonical JSON), then one `diagnostic:` line per diagnostic.

## `tc diff <fixture-id>`

Scores an L4 fixture as the crosscheck gate does, then locates what diverges through
`tests/crosscheck/meta/checkpoint_map.toml` (see
[crosscheck.md §7.3](design/crosscheck.md#73-generated-files-and-the-checkpoint-map)). It prints,
in order:

- how many records pass, then each record that does not, with its status, actor and assertion;
- the first diverging reliable checkpoint instance, with its stages, or `none`;
- the candidate stages: each diverging instance at a coupled boundary, and each diverging
  reliable one when no first divergence is named;
- under each divergence, every diverging path with PoB's value, ours and PoB's writers of it
  (`meta/writers.toml`), which point to where PoB defines the behaviour;
- each failing key that no mapped instance locates, with the stages that declare it and PoB's
  writers;
- instances that a row maps to a key the other side lacks, and paths the tolerance cannot score.

When the engine rejects the build or cannot calculate it, every record is `ERROR`, as the gate
scores it, and a note says why attribution was skipped. A fixture no oracle slice lists prints
`no oracle slice scores <id>`. Slices that list the fixture must assert only the player, and
must not list a key as exact in one slice and not in another.

## Exit codes

| Code | Meaning |
|---|---|
| 0 | Success; for `tc diff`, nothing diverges. |
| 1 | The command failed. The message on standard error names what it was doing and why. |
| 2 | Usage error. |
| 3 | `tc diff` found a divergence. |
| 4 | `tc diff` did not compare: no oracle slice scores the fixture. |

`tc eval --protocol 1` is the candidate the crosscheck gate runs in its sandbox
([crosscheck.md §14.2](design/crosscheck.md)); it is not meant to be run by hand.

## `cargo xtask crosscheck pathing`

`cargo xtask crosscheck pathing [--seed <u64>] [--steps <n>]` makes `<n>` seeded allocations,
deallocations and variant switches (default 500, seed 0) from the active L4 fixtures, both with
`tc_build::pathing` and with PoB in the live oracle (needs Docker). It prints one outcome per edit
and, on a mismatch, the ops that led to it; it fails unless every edit matches
([design note 0019 §7](design/notes/0019-tree-pathing.md)).
