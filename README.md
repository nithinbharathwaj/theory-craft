# theory-craft

A free, source-available build planner for Path of Exile 2.

## Status

Early development: the workspace skeleton and project tooling are in place; see docs/PLAN.md for the roadmap and progress (finished tasks are marked Done). Start with:

- [docs/PLAN.md](docs/PLAN.md), the plan
- [docs/adr/README.md](docs/adr/README.md), the architecture decisions
- [docs/standards/](docs/standards/), the engineering standards
- [CONTRIBUTING.md](CONTRIBUTING.md), how to contribute

## Command line

`tc calc <xml|code|fixture-id>` calculates a build; `tc diff <fixture-id>` compares an L4
fixture with Path of Building and points to the stages that diverge. Run them inside a checkout.
See [docs/cli.md](docs/cli.md).

## What makes it different

- One Rust engine for web and desktop.
- Results verified against Path of Building by the crosscheck suite.
- A modern UI in the spirit of Path of Exile 2.
- Free, no ads, nothing paywalled.

## Credits

- [Path of Building Community](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2),
  the reference implementation and data source.
- Grinding Gear Games, creators of Path of Exile 2.

theory-craft is a fan-made tool, not affiliated with or endorsed by Grinding Gear Games.

Parts of this project were developed with the help of Claude (Anthropic).

## Licence

[Elastic License 2.0](LICENSE) (source-available). Versions released before this change remain
available under the MIT licence. Third-party notices are in [NOTICE](NOTICE).
