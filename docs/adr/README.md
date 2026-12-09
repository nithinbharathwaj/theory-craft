# Architecture Decision Records

These records are binding until superseded. To supersede one:

1. Add a new ADR that names the old one.
2. Set the old ADR's status to `Superseded by ADR-NNNN`.

Format: Status, Date, Context, Decision, Consequences, Rejected alternatives. Keep each ADR concise.

| ADR | Title | Status |
|---|---|---|
| [0001](0001-pob-exact-results-clean-room-architecture.md) | PoB-exact results, clean-room architecture | Proposed |
| [0002](0002-data-pipeline-from-pob-lua.md) | Game data generated from pinned PoB2 Lua data | Proposed |
| [0003](0003-crosscheck-differential-suite.md) | Crosscheck: first-class differential suite against PoB2 | Proposed |
| [0004](0004-frontend-stack-and-visual-direction.md) | Frontend stack, engine boundary, visual direction, desktop timing | Proposed |
| [0005](0005-repo-ci-quality-gates.md) | Repository layout, licensing, CI trust model and quality gates | Proposed |

Related documents:

- [`docs/design/crosscheck.md`](../design/crosscheck.md): schemas, protocols and the CI trust model.
- [`docs/standards/`](../standards/): engineering standards and extension recipes.
- [`docs/design/notes/`](../design/notes/): short design notes, one required per new stage or
  mechanic family.
