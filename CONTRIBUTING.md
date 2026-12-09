# Contributing

Thanks for helping. Start with [docs/PLAN.md](docs/PLAN.md) to find a task, and read
[docs/standards/](docs/standards/) before you write code:

- [Rust](docs/standards/rust.md)
- [TypeScript](docs/standards/typescript.md)
- [Architecture](docs/standards/architecture.md)

## Set up

1. Install [rustup](https://rustup.rs). It reads `rust-toolchain.toml` and installs the pinned
   toolchain and the `wasm32-unknown-unknown` target on first use.
2. Install Docker only if you work on the harness or live crosscheck. Everything else runs without it.

## Verify before you open a PR

Every command must pass:

```sh
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo deny check
cargo xtask deps-check
cargo xtask doc-examples
```

Add the task's own acceptance command from [docs/PLAN.md](docs/PLAN.md). CI runs the same checks
([ADR-0005](docs/adr/0005-repo-ci-quality-gates.md)).

## Rules

1. **One task, stage, handler group or screen per PR.** Start the title with the task ID, for
   example `M0-01: workspace skeleton`. Keep the PR under about 600 changed lines, excluding
   generated files. The guard warns above 600 and fails above 1,000.
2. **Write a short design note first** for a new stage, mechanic family, handler group or screen
   (see [architecture](docs/standards/architecture.md)).
3. **Implement behaviour, not translations.** This is a clean-room rule: do not translate PoB's Lua.
   Name the PoB location that defines the behaviour in a behaviour reference comment (format in
   [ADR-0001 §11](docs/adr/0001-pob-exact-results-clean-room-architecture.md)). Never copy PoB data
   into Rust literals; use `tc-data`.
4. **Never edit locked paths by hand:** goldens, slices, inventory, tolerances, the PoB pin and
   the other paths listed in [crosscheck §1](docs/design/crosscheck.md). Goldens come only from
   `cargo xtask crosscheck regen`. Committed baselines change only through
   `cargo xtask crosscheck --update-baseline`. A maintainer must approve changes to locked paths
   with `/crosscheck approve inventory <head-sha>`, and approves regressions with
   `/crosscheck approve regression <head-sha> <set-hash>`. A new push invalidates the approval
   ([§14.3](docs/design/crosscheck.md)).
5. **Parity must not regress.** Your PR must show that the task's records pass and that no
   previously passing record fails ([ADR-0003](docs/adr/0003-crosscheck-differential-suite.md)).
   The gate does not replace review; every PR is reviewed.
6. **Surface problems as diagnostics.** Unparsed mods and unsupported mechanics produce
   diagnostics and count as non-pass. Never ignore them silently.

## Commit messages

Use [Conventional Commits](https://www.conventionalcommits.org): `type(scope): summary`, for
example `feat(moddb): add MORE mod stacking`. Common types are `feat`, `fix`, `docs`, `test`,
`refactor`, `chore` and `ci`.
