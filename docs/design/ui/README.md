# theory-craft UI design system

The spec behind every frontend task. Implementations reference these files, and changes to the look
start here.

| File | What it decides |
|---|---|
| [tokens.json](tokens.json) | Every colour, type, spacing, radius, elevation, effect, motion, z-index and breakpoint value (machine-readable) |
| [tokens.md](tokens.md) | Why the tokens are what they are, and how to use them |
| [typography.md](typography.md) | Fonts, licences, loading, type roles, numerals |
| [components.md](components.md) | Core components and their states |
| [tree-style.md](tree-style.md) | The passive tree in asset and fallback modes: states, edges, glow, LOD, performance |
| [class-art.md](class-art.md) | Class and ascendancy art: source files at the PoB pin, build-time decode and WebP export, size budget, loading, fallback, credit |
| [asset-package.md](asset-package.md) | The asset package: tree, gem and UI art from the data pin, manifest, reproducible build, release, lock, fetch and fallback |
| [a11y-contrast.md](a11y-contrast.md) | WCAG 2.2 contrast of every token pair (generated) and the colour rules |
| [scripts/contrast.mjs](scripts/contrast.mjs) | The contrast check |
| [delivery-2.1.md](delivery-2.1.md) | How the 2.0 and 2.1 refresh ships: ordered tasks, each one PR |
| [screens/](screens/) | [Shell](screens/shell.md), [Start](screens/start.md), [New build](screens/new-build.md), [Import](screens/import.md), [Planner file import](screens/planner-import.md), [Build overview](screens/build-overview.md), [Stats sidebar](screens/stats-sidebar.md), [Tree](screens/tree.md), [Calcs](screens/calcs.md), [Items](screens/items.md), [Skills](screens/skills.md), [Config](screens/config.md), [About](screens/about.md) |

**Ground rules**

- The look is a modern dark interface lit by embers (tokens 2.1, "Ember glass"; see
  [tokens.md](tokens.md#the-look-in-one-paragraph)): an animated aurora, glass panels, a
  gold-to-ember accent and responsive hover. Gold (and its ember gradient) means "active or
  chosen"; arcane violet only glows. Every effect has a reduced-motion and a forced-colours
  form, and text contrast is checked on the worst case of every glass surface. The game's
  flavour comes from its content: Cinzel names the game's things, and game art appears where the
  game is.
- Starting is a choice, not a wall of controls: the Start screen offers New build or Import, and a
  new build is a three-step form (class, ascendancy, details) that lands in the build view.
- Game art is the primary look when the asset package is present. The procedural fallback must look
  finished on its own, because it is what tests and most contributors see.
- Classes and ascendancies are shown with the game's own art, fetched from Path of Building at build
  time and never committed ([class-art.md](class-art.md)). Icons are for UI actions only.
- Nothing carries meaning by colour alone, and every text pair passes AA.
- No PoE2 logo, no ads, no accounts, no payments. There is one "Support the project" link.
- "Path of Exile 2" appears only descriptively, and the GGG credit and disclaimer live on About.
