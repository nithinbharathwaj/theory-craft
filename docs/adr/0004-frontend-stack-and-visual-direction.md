# ADR-0004: Frontend stack, engine boundary, visual direction and desktop timing

- Status: Proposed
- Date: 2026-12-09 (revised with the design-system decisions)

## Context

- One UI must serve two targets: the web, with the engine as WASM in a Web Worker, and later a
  desktop app built with Tauri.
- The passive tree has 4,914 nodes in tree `0_5`.
- The user wants the UI to feel like Path of Exile 2: dark, gothic, aged gold and bronze, serif
  display type, and rarity colours. It should also be modern and polished, with open-licensed fonts.
  Reusing PoE2 game art exported by PoB is allowed under the guardrails below.
- The contributor pool is broad, so mainstream tools, testability and documentation depth matter.

## Decision

### 1. Stack

React is decided (user, 2026-12-09).


- **Build and language:** Vite, React 19 and TypeScript with `strict`, managed as a pnpm workspace in
  `apps/web`.
- **Tree:** PixiJS v8 (WebGL2) draws the tree. Everything else is HTML/CSS.
- **State:** Zustand for UI state. The build document is the source of truth and lives in the store.
  The engine is a pure function of the build.
- **Tests:**
  - Vitest and Testing Library for unit tests;
  - Playwright for e2e;
  - Playwright `toHaveScreenshot` for visual regression;
  - `@axe-core/playwright` for accessibility.

### 2. Engine boundary

`apps/web/src/engine/Engine.ts` defines this interface:

```ts
interface Engine {
  load(dataVersion: string): Promise<void>;
  calculate(buildXml: string, opts?: CalcOptions): Promise<CalcResult>; // { output, diagnostics, skillFlags, allocatedNodes, timings }
  diff(buildXml: string, change: BuildChange): Promise<StatDelta>;      // hover deltas
  optimize?(req: OptimizeRequest, onProgress: (p: Progress) => void): Promise<OptimizeResult>;
}
```

- `WasmEngine` runs `crates/wasm` in a dedicated Worker and is reached through Comlink.
- Calls are coarse: one call per recalculation.
- Every request carries one request-wide budget (ADR-0001 §6) from import through parsing, setup,
  evaluation and projection, on top of `tc-build`'s local limits (streaming inflate caps, no DTD or
  external entities, caps on XML depth, node count and field size). Exhaustion returns a typed
  error, which the UI shows as a diagnostic.
- As a backstop, a panic or a calculation longer than 10 s terminates the worker. The worker is then
  respawned and the UI shows a diagnostic. The UI never freezes.
- `TauriEngine` arrives in M6.
- **Hosting is GitHub Pages** (decided by the user, 2026-12-09). No COOP/COEP headers are needed (point 3).

### 3. Optimiser parallelism on the web

- The web uses a **pool of N independent workers**, each with its own WASM instance. Candidate
  evaluation is embarrassingly parallel.
- This works on stable Rust (1.100.1) and on any static host.
- We do **not** use `wasm-bindgen-rayon`. It needs nightly with `-Z build-std` and
  `+atomics,+bulk-memory`, plus COOP/COEP cross-origin isolation. GitHub Pages cannot set those
  headers.
- Native or Tauri uses `rayon`.
- This can be revisited if the memory per worker (data plus engine) exceeds 150 MB.

### 4. Desktop

The Tauri shell moves to **M6, with the optimiser**. Desktop builds ship **unsigned at first**
(decided by the user, 2026-12-09). Code signing is revisited before a wider desktop release. Until then, desktop adds risk (WebKitGTK
rendering, packaging, signing) without helping correctness.

### 5. Visual direction

PoE2 mood, modern execution:

- **Palette:** deep blacks and charcoals, aged gold and bronze accents, and PoE-style rarity text
  colours (normal, magic, rare, unique, gem, currency) defined as our own tokens.
- **Theme:** dark only for v1. Windows `forced-colors` (high contrast) is supported instead of a
  light theme.
- **Type** (decided; details in `docs/design/ui/typography.md`): Cinzel for display headings,
  Source Sans 3 for UI text and numbers (tabular by default), Cormorant Garamond italic for flavour
  text, Source Code Pro for codes. All SIL OFL 1.1. Source Sans 3 and Source Code Pro carry the
  Reserved Font Name "Source", so we ship **Adobe's unmodified WOFF2 files** byte for byte and never
  subset them.
- **Icons:** Lucide (ISC).
- **Effects:**
  - subtle CSS and shader textures, such as noise and vignette;
  - glows on allocated tree paths;
  - motion on hover deltas, which respects `prefers-reduced-motion`;
  - smooth, inertial pan and zoom.
- **Game art may be reused (user decision, 2026-12-09).** This covers the PoE2 images that PoB
  exports: tree node icons, ascendancy art, group backgrounds, mastery art, gem icons, and PoB's UI
  images in `src/Assets/*.png` (item card headers, separators, slot icons, tooltip art). Our own
  tokens, type and effects wrap them.
  - PoB exports **no item art**, so items show the slot silhouette (`icon_<slot>.png`) in asset
    mode and a Lucide-style outline glyph in fallback mode.
  - **Masteries match PoB.** At the pin, tree `0_5` has 371 `isOnlyImage` mastery nodes at group
    centres and 261 notables carrying an `activeEffectImage` (`Classes/PassiveTreeView.lua`
    976–983 and 1053–1066):
    - the group-centre mastery art is static: always drawn, never lit;
    - each notable's `activeEffectImage` is drawn **at the notable's position**, at 15% opacity by
      default and 100% when the notable is allocated or on the hovered path.

  **Guardrails:**
  1. **Credit and disclaimer.** README, NOTICE, the app's About screen and the asset package's
     `NOTICE-ASSETS.md` credit Grinding Gear Games and state: "theory-craft is a fan-made tool, not
     affiliated with or endorsed by Grinding Gear Games."
  2. **No implied officialness.**
     - No PoE2 logo anywhere.
     - "Path of Exile 2" appears only descriptively ("a build planner for Path of Exile 2"), never
       in the product name, icon or title lockup.
     - GGG's UI frames are not used as our brand chrome.
  3. **Assets stay outside the licensed code.**
     - Game images are never committed to the source tree.
     - `cargo xtask assets` builds them from the pinned PoB checkout (amended 2026-12-25, see
       [Amendment: asset package source](#amendment-asset-package-source)): the passive tree's WebP
       atlases with the sprite rectangles of `tree.lua` `spriteCoords`, and its connector PNGs,
       at the **data pin's** tree version (`1_0` at `868135ae`); the `Data/Skills` gem icon arrays
       (BC1 and RGBA8 `.dds.zst`); and the 96 `src/Assets` PNG UI images. The steps are:
       1. zstd → DDS, then BC1/BC7/RGBA8 → RGBA, for the gem icons;
       2. WebP at two scales (tree and gems) or lossless at one (UI images), plus
          `assets-manifest.json` with every sprite's rectangle.
     - The output is a separate, content-addressed package,
       `theory-craft-assets-pob-<sha8>-<sha12>.tar.zst` (the pin's commit and the archive's own
       sha256), with its own `NOTICE-ASSETS.md`. It is published as a GitHub Release asset.
     - `apps/web/assets.lock.json` pins the package by sha256. `pnpm assets:fetch` downloads and
       verifies it, both at build time and in CI (cached).
     - The deployed site serves the assets under `<base path>/assets/pob-<sha8>-<sha12>/`, with
       content-addressed file names (`<name>.<sha256-16>.webp`). URLs are always built from the
       configured base path. We make no promise about cache headers, because GitHub Pages does not
       let us set them; content addressing makes stale caches harmless.
     - A post-deploy smoke test runs against the real Pages site.
  4. **Free app, nothing behind a paywall.**
     - Every feature of the hosted app and the desktop builds is free.
     - The project may be sustained by donations or sponsorship, such as GitHub Sponsors, Ko-fi or
       Patreon. The UI reserves one small, unobtrusive "Support the project" link, in the About
       screen and the footer or menu, that points to an external page.
     - **No ads, ever.** This is a firm user decision (2026-12-09), not a deferral. The only
       monetisation surface is the "Support the project" link.
     - Accounts and in-app payments are out of scope and are not designed.
     - `NOTICE-ASSETS.md` states that the assets are GGG's and are used in a free fan tool. The code
       licence is unchanged.

- **Fallback rendering.** Without the asset package, the UI renders procedural glyphs by node kind
  (small, notable, keystone, mastery, socket, ascendancy) and generic item and gem placeholders. So:
  - contributors and unit or e2e tests never need game art;
  - a missing or failed asset download degrades gracefully.
- **Design system first.** Task M1-24 delivers `docs/design/ui/`:
  - tokens: colour, type, spacing, radius, elevation, effects and motion;
  - core components;
  - the tree visual style. The **primary** spec is asset mode, built on reused PoE2 game art: node
    icons, ascendancy art, group backgrounds, frames and textures. Fallback mode (procedural glyphs)
    is specified second;
  - WCAG 2.2 AA contrast checks for every text/background token pair, run by
    `docs/design/ui/scripts/contrast.mjs` as part of the design-system task itself;
  - screen specs.
  
  Every frontend task references that spec. Tokens are implemented once in
  `apps/web/src/styles/tokens.css`.

### 6. Visual regression

- Playwright screenshots run in the pinned `mcr.microsoft.com/playwright` image, with bundled fonts,
  fixed viewport, fixed device scale factor, animations disabled and seeded data.
- WebGL is rendered with SwiftShader inside the container.
- Baselines live in `apps/web/e2e/__screenshots__/`. Updating them needs the `update-snapshots` label.
- Two suites run:
  - `visual:fallback` uses no assets. It is required from M1.
  - `visual:assets` uses the pinned asset package. It becomes required when the asset package and
    the tree renderer land (PLAN M4-01, M4-03). M1 screens are specified asset-first, but the M1 gate
    checks fallback visuals only.

### 7. Breakdowns

PoB's breakdown strings are not reused. The calcs panel renders our own structured breakdowns from
ModDB `tabulate` results (base, increased, more, override, with sources). That data is typed and can
be tested.

## Amendment: asset package source

2026-12-25, with PLAN M4-01.

- The package is built from the **data pin** (`harness/pob.lock.toml`), not from the class art lock:
  the renderer draws the engine's tree, so its art must come from the same tree version. At
  `868135ae` that is `1_0`, which PoB publishes as WebP atlases plus `tree.lua` `spriteCoords`
  instead of `tree.json` and DDS texture arrays. The `0_5` sources named before are not used.
- The command is `cargo xtask assets`, like `cargo xtask class-art`; the decoding and packing live
  in `tc-datagen` (`tc_datagen::assets`).
- The sprite tables come from `tree.lua` and `SkillAssets.lua`, which are generated, literal-only Lua.
  They are read as data by a reader that accepts only `return` and nested tables of strings, numbers
  and booleans, and fails on anything else. This does not reopen ADR-0002's rejected alternative:
  that rejection is about game data with load-time derived values and evaluated constructors, which
  these image tables do not have.
- Every step after reading uses integer arithmetic, so the archive's sha256 is the same on every
  platform. `apps/web/assets.lock.json` pins it, and the `assets` workflow rebuilds and checks it
  before it publishes the release `assets-pob-<sha8>-<sha12>`.
- The package is named by its own sha256 as well as the pin: release tags are protected from being
  moved or deleted, so a package whose bytes change at the same pin (a codec bump, an encoder change)
  must get a new tag, archive and served directory. The archive holds plain files with no directory,
  so its sha256 does not depend on that name.
- `NOTICE-ASSETS.md` also carries Path of Building's MIT notice, because the tree atlases are
  redistributed from its repository.
- Class art keeps its own lock and pipeline ([class-art.md](../design/ui/class-art.md)) until a
  later change moves it into the package.
- Details: [asset-package.md](../design/ui/asset-package.md).

## Consequences

- The Engine interface is the only seam between the UI and Rust. UI work can proceed against fixture
  `CalcResult`s before the engine covers a mechanic.
- No SharedArrayBuffer means multiple copies of the data in memory during optimisation. The cost is
  memory, not correctness.
- Game art gives an authentic look at low design cost.
- The asset package has its own release cadence: one package per PoB pin. Without the package, the
  UI degrades to procedural glyphs.

## Rejected alternatives

- **git-lfs for game assets.** Public-fork LFS bandwidth quotas apply, and every pin bump adds about
  100 MB of history. It would also blur the line between the licensed code and the game art.
- **Committing transcoded assets to the main repo.** It mixes content outside the code licence into the source tree.
- **Dedicated CDN now.** It needs an account, a cost and an owner. GitHub Release assets as the source,
  served from Pages with content-addressed names, are enough. A CDN can sit in front later without
  design changes.

- **Svelte 5.** It has merit, but React has the larger contributor pool and documentation, and Svelte's testing and
  WebGL ecosystem is smaller.
- **Canvas2D or SVG tree.** It will not render 4.9k nodes plus edges smoothly at 60 fps with glows.
- **wasm-bindgen-rayon now.** See point 3.
- **Tauri in the first milestones.** See point 4.
