# theory-craft

A free, source-available build planner for Path of Exile 2. It runs in your browser.

**[Open theory-craft](https://nithinbharathwaj.github.io/theory-craft/)**

[![Parity scoreboard](https://img.shields.io/badge/parity-scoreboard-c8a45c)](https://nithinbharathwaj.github.io/theory-craft/scoreboard)

<!-- Screenshots go here: docs/screenshots/start.png, tree.png, build.png, calcs.png -->

## What it does

- Imports a Path of Building code or XML. Builds stay in your browser.
- Calculates with its own Rust engine, compiled to WebAssembly.
- Checks its results against Path of Building Community (PoE2), at a pinned commit. The
  [parity scoreboard](https://nithinbharathwaj.github.io/theory-craft/scoreboard) shows the latest
  nightly score on the test builds.
- Free, with no ads and nothing paywalled.

theory-craft is in early development. The scoreboard covers its test builds, not every mechanic:
for unsupported modifiers and mechanics, the app shows a diagnostic. [docs/PLAN.md](docs/PLAN.md)
is the roadmap.

<!-- Support link: none is configured yet. -->

## Command line

Inside a checkout, `cargo run -p tc-cli -- calc <xml|code|fixture-id>` calculates a build. See
[docs/cli.md](docs/cli.md).

## Contributing

Start with [CONTRIBUTING.md](CONTRIBUTING.md). The
[architecture decisions](docs/adr/README.md) and [engineering standards](docs/standards/) explain
the design. Report problems in
[GitHub issues](https://github.com/nithinbharathwaj/theory-craft/issues).

## Credits

- [Path of Building Community (PoE2)](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2),
  the reference implementation and data source (MIT licence).
- Grinding Gear Games, creators of Path of Exile 2. Path of Exile 2, its game data and its art are
  their property.

theory-craft is a fan-made tool, not affiliated with or endorsed by Grinding Gear Games.

Parts of this project were developed with the help of Claude (Anthropic).

## Licence

The code is under the [Elastic License 2.0](LICENSE) (source-available). Versions released before
this change remain available under the MIT licence. Game data and art are not covered by
theory-craft's licence. Third-party notices are in [NOTICE](NOTICE).
