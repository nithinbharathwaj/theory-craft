# Delivery: the 2.0 refresh and the 2.1 effects layer

How the refreshed UI ships on top of the existing web stack (M1-25 and M1-26: `apps/web` with the
shell, the engine worker and mock, the build store, the stats sidebar, Import, the build page and
About). The mock engine named here was replaced by the real engine in M1-26 (#216) and removed
later; this page keeps the original plan. The stack still uses the 1.x tokens, so these tasks bring in 2.0 and 2.1 together.

Each task is one PR of 1,000 changed lines or fewer (generated files and screenshot baselines
excluded), in this order. A task names what it depends on; tasks without a dependency between
them can run in parallel. The specs are [tokens.md](tokens.md), [components.md](components.md),
[class-art.md](class-art.md) and the [screens](screens/).

## Before the first task

The web stack must sit on a `main` that has `crates/wasm/tests/samples/` (commit 20f99c1, "check
in the contract samples the web schemas follow"). Merge the M1-25 and M1-26 PRs first, or rebase
the stack onto current `main`. Task 5 needs the samples; the others do not.

## Tasks

### 1. Tokens 2.1 in the app

- `scripts/tokens.ts`: emit the reduced-motion overrides under `:root[data-motion="reduce"]`,
  and again under `@media (prefers-reduced-motion: reduce)` scoped to `:root:not([data-motion])`
  as the no-JS fallback (`data-motion` is the single source of truth; the user's choice beats
  the system). Declare tokens that read non-token variables (`--mx`, `--my`, `--tc-angle`) on
  `*, ::before, ::after`, not `:root`.
- A Vitest check that every `#rrggbb` inside an `effect.gradient.*`, `effect.aurora.*`,
  `effect.glow.*` or `elevation.lift` string is the value of some `color.*` token (so gradients
  cannot drift from the palette), and that every `color.glass.*` and `color.backdrop.*` floor is
  listed in `contrast.surfaces`.
- `index.html`: the inline script that sets `data-motion`, `data-glass` and `data-tilt` on
  `<html>` before first paint (stored setting first, else the media queries; tilt off on coarse
  pointers).
- `styles/base.css`: `@property --tc-angle`, the focus halo (`effect.glow.focus`), `[hidden]`
  wins over component display rules, `body` transparent over `html`'s `surface.canvas`.
- Regenerate `tokens.css` and `tokens.ts`; run `pnpm tokens:contrast`.
- **Tests:** the new token tests; the existing token tests.
- **Acceptance:** `tokens.css` has every 2.1 token; reduced motion zeroes the long durations
  under both selectors; no `:root` token reads a variable that only exists on components; the contrast check exits 0. Screenshot baselines change (label
  `update-snapshots`).
- **Size:** about 300 lines.

### 2. Backdrop, glass and the shell chrome

Depends on 1.

- `ui/fx/Backdrop.tsx` (+ CSS module): the three aurora blobs and the noise, mounted once in the
  Shell outside the route outlet; hidden on routes that opt out (the tree, later).
- `ui/glass.module.css`: `glass`, `glassChrome`, `glassFloat`, the masked gradient edge
  (`ring`), the highlight, and the fallbacks (`@supports`, `[data-glass="off"]`, forced colours).
- `stores/preferences.ts`: `reduceMotion`, `reduceTransparency`, `tiltCards` (each `"system" |
  boolean`), persisted in `localStorage`, applied to `<html>` data attributes, and following the
  media queries while on `"system"`.
- Shell: the top bar and status bar on glass chrome with the hairline edges; the brand tile on
  `effect.gradient.accent`.
- **Tests:** preference resolution (system vs stored, media query change events); the Backdrop
  renders nothing under forced colours (CSS presence test) and is `aria-hidden`.
- **Acceptance:** Playwright `shell-wide` and `about` baselines in both suites; axe clean.
- **Size:** about 500 lines.

### 3. Primitives: Button, Chip, Banner, Skeleton, Toast

Depends on 2.

- Button 2.1: the primary's gradient, hover cross-fade, sheen, press scale, glow, disabled and
  forced-colours forms; the arrow nudge.
- Chip (new primitive in `ui/`): filter and quick-pick forms (`aria-pressed`), selected glow.
- Banner: opaque status fills (no glass).
- Skeleton: blocks and lines with the shimmer band; static under reduced motion.
- Toast and its region (`ui/toast/`): float glass, status icon, the 5s timer that pauses on hover
  and focus, persistent warnings and errors, at most 3, `role="status"` or `role="alert"`; a
  `toast()` function in a small store.
- **Tests:** Button states (busy keeps width and `aria-busy`; disabled ignores clicks); Toast timer
  with fake timers (pauses on hover and focus, warnings persist, stack capped at 3); Chip
  `aria-pressed`.
- **Size:** about 700 lines.

### 4. Pointer effects and CountUp

Depends on 2.

- `ui/fx/pointerFx.ts`: the single passive, rAF-throttled listener ([PointerFx](components.md#pointerfx-lift-tilt-and-parallax)),
  installed once by the Shell. Cards opt in with `data-fx="spot tilt parallax"`.
- `ui/fx/fx.module.css`: Spotlight (fill, edge, art), Lift with the pre-rendered `elevation.lift`
  pseudo-element, Tilt, Parallax and zoom, HoverRing with `ring-spin`; every reduced-motion and
  forced-colours rule.
- `ui/fx/countUp.ts` and `useCountUp(value, format)`: tween from the shown value, cancel on a new
  value, swap under reduced motion, never on first render.
- **Tests:** with a fake rAF and synthetic pointer events: only the hovered card gets custom
  properties; leaving resets them; touch and pen are ignored; reduced motion writes only `--mx`
  and `--my`; tilt is clamped to `effect.hover.tiltDeg`. CountUp: easing end value exact, cancel
  and restart from the shown value, instant under reduced motion.
- **Size:** about 450 lines.

### 5. Web contract test against the engine samples

Depends on "Before the first task". Independent of 1 to 4. The payload shape is owned by
`tc-wasm` ([design note 0005 §3](../notes/0005-wasm-root.md)); the web side follows it.

- `engine/wasmPayload.ts`: strict zod schemas for exactly what the worker receives:
  - `RawCalculation = { output: Record<string, number | boolean | {"$f": …} | {"$t": "empty"}>,
    diagnostics: RawDiagnostic[] }`, where `RawDiagnostic` is the union of `Unsupported
    {mechanic}`, `ModLine {origin: {kind: "Custom", block} | {kind: "TreeNode", node}, line,
    problem}` and `PrunedNodes {nodes}`, each with `invocation`;
  - `RawEngineError = { source: "data" | "build" | "calc", error }`, reusing `BuildErrorSchema`
    and `CalcErrorSchema` and adding the `data` errors.
- `engine/adapt.ts`: `toCalcResult(raw, totalMs)`: decodes the `$f` markers (`NaN` and the
  infinities become a diagnostic and `undefined`, never a number on screen), and maps diagnostics
  to the UI's `Diagnostic` (`ModLine` → `unparsed-mod` warning with the line in the message;
  `Unsupported` → `unsupported-mechanic` warning; `PrunedNodes` → an info diagnostic naming the
  count). Error payloads map through `describeImportFailure` to the Import copy.
- `engine/wasmSamples.test.ts` reads every `crates/wasm/tests/samples/*.json` (Node `fs` from the
  repo root, so the test sees new samples without edits):
  - each `result-*.json` parses with `RawCalculation`, adapts, and the adapted result passes
    `CalcResultSchema`;
  - each `error-*.json` parses with `RawEngineError` and produces non-empty user copy;
  - a file with any other prefix fails the test, so a new sample has to be classified;
  - every numeric key of `OutputSchema` (the keys the sidebar reads) is present in
    `result-clean.json`, so a renamed engine key fails here, not on screen;
  - the schemas are strict: a new field in a sample fails the test, and the `tc-wasm` change
    that adds it updates the schema in the same PR.
- **Size:** about 500 lines.

### 6. Class art build step (Rust)

Depends on nothing in this list. Goes to the Rust programmer.

- `cargo xtask class-art` and `--check` as [class-art.md §2](class-art.md#2-decode-crop-and-encode-rust-cargo-xtask-class-art):
  decode, crop by the focus map, encode the card (320, 480) and medallion (96, 192) WebPs, write
  the content-addressed `manifest.json`, enforce the budget, print the hashes.
- **Size:** about 800 lines.

### 7. Art fetch, manifest loader and ClassMedallion

Depends on 1; the visual-assets suite also needs 6.

- `apps/web/art.lock.json`; `scripts/fetch-locked.ts` factored out of `fetch-fonts.ts` and used
  by `pnpm art:fetch`; `pnpm art` runs the fetch and the xtask.
- `ui/art/manifest.ts`: load `art/pob-<sha8>/manifest.json` once, expose
  `artUrl(kind, name, variant)`; `game art` setting; fallback when missing.
- ClassMedallion (all sizes, monogram fallback, never a broken image) and the art credit
  caption.
- CI: cache the built art by the lock file's hash for `visual:assets`. The Pages build fetches and builds art fresh, with no cache.
- **Tests:** manifest lookup and fallback; medallion falls back on image error.
- **Size:** about 600 lines.

### 8. Classes, the new-build XML and createBuild

Depends on 5 only if the real engine is wired in by then; otherwise on nothing.

[new-build.md, Data](screens/new-build.md#data): `EngineImpl.classes()`, the class list read from the engine's data, `newBuildXml` (byte-stable, with snapshot tests for a Witch with
Infernalist and with "Decide later") and the store's `createBuild`.

- **Size:** about 700 lines.

### 9. Start screen and routes

Depends on 3, 4 and 7.

- Routes: Start at `/`, Import moves to `/import`, `/new/*` reserved.
- Start: the eyebrow, the hero with GradientText, two ChoiceCards (glass, Spotlight, Lift,
  Tilt, the fanned medallion stack), the example links, the notice, the credit caption, paste to
  import.
- **Tests and screenshots:** `start`, `start-hover-new` (reduced motion), `start-focus-import`,
  `start-narrow`; e2e: a pasted fixture code lands on `/import` with the format caption.
- **Size:** about 600 lines.

### 10. New build components: Stepper, FlowFooter, ArtOptionCard

Depends on 3, 4 and 7.

- Stepper with the gradient connectors; FlowFooter on glass chrome; ArtOptionCard with its
  layers, ring, glow, spotlight, parallax and tilt, its fallback, "Decide later" and every state
  in the table; the plain OptionCard.
- `ui/fx/navigate.ts`: navigation wrapped in `startViewTransition` with the CSS fallback, and the
  `view-transition-name`s on the persistent chrome.
- **Tests:** ArtOptionCard as a native radio (arrow keys, one tab stop, accessible name), image
  error → monogram, forced-colours rules present; Stepper accessible names.
- **Size:** about 800 lines.

### 11. New build flow: the three steps

Depends on 8 and 10.

- `/new/class`, `/new/ascendancy`, `/new/details`: URL state, validation, Back, Cancel,
  double-click to advance, the summary card, Create with its busy and failure states, the toast,
  focus on each step's `h1`.
- **Screenshots and e2e:** every row of new-build.md's tables, in both suites.
- **Shipped as two PRs:** the step views and their rules, then the routed flow.
- **Size:** about 900 lines.

### 12. Stats sidebar 2.1

Depends on 3 and 4.

- Glass panel; KpiTile count-up, change sweep and Sparkline (session history kept per build in
  the store, last 12 committed values, not persisted); ResistanceMeter gradient, tween and cap
  glow; Skeleton loading.
- **Tests:** sparkline hidden under 2 points; history appends only on committed results;
  `aria-valuetext`; count-up does not run on first render.
- **Size:** about 600 lines.

### 13. Build overview bento

Depends on 7 and 12.

- BentoGrid and BentoTile; the identity tile (art with the horizontal scrim, parallax),
  Resistances (verdict and bento meters), Pools (below 1024px), Attributes, Defences,
  Diagnostics and Coming next; skeleton loading; the Edit character link.
- **Screenshots:** `build-new`, `build-imported`, `build-imported-capped`, `build-loading`,
  `build-hover-identity`, `build-new-narrow`.
- **Size:** about 800 lines.

### 14. Command palette (M1 scope)

Depends on 3.

- The combobox dialog on float glass with the scrim, its three M1 groups (Commands, Examples,
  Classes), matched-character highlighting, pointer and keyboard selection, focus return, and the
  top-bar Search button with its `Ctrl K` hint. The full search over nodes, items, gems and stats
  arrives with those screens.
- **Tests:** combobox ARIA (`aria-activedescendant` follows arrows), Esc and scrim close and
  return focus, no-results copy, `Ctrl K` toggles.
- **Size:** about 600 lines.

### 15. Import 2.1

Depends on 3.

- The glass panel, the code area's focus glow and drag state, the progress steps with gradient
  check badges, the examples Menu.
- **Size:** about 400 lines.

### 16. Effects acceptance

Depends on all of the above.

- Playwright: every screen with reduced motion (the baselines), plus a forced-colours pass
  (`emulateMedia({ forcedColors: "active" })`) and a reduced-transparency pass, each with axe.
- A manual performance check recorded in the PR: Chrome Performance panel, 1440×900, 4× CPU
  throttle, hovering across the class grid for 5 seconds with the aurora running: no dropped
  frames on a mid-range laptop and no long Paint or Layerize tasks (see
  [the budget](tokens.md#performance-budget)).
- **CI:** the `web-art` job caches the art (keyed on `art.lock.json`), runs `pnpm art`, then
  `e2e/art.spec.ts` with `TC_EXPECT_ART=1`.
- **`pnpm perf:hover`** (in `apps/web`) records the same hover check headlessly in Chromium
  (1440×900, 4× CPU throttle, 5s). Start a server first: `TC_BASE_PATH=/theory-craft/ pnpm build && pnpm preview` (port 4173, the default `--url`; a build without `TC_BASE_PATH` serves at `/`, where the router does not match). It reports
  dropped frames and Paint and Layerize tasks over 8 ms (long tasks). Exit codes: 0 within budget,
  1 over budget, 2 no frames recorded. Any other failure (server not running, page not loaded) also exits 1, so read the output before treating 1 as over budget.
- **Result:** headless runs report dropped frames. They come from the two backdrop-blur strips
  (top bar and status bar) under CPU compositing. The manual GPU check is still pending.
- **Size:** about 400 lines plus baselines.

## Order at a glance

```
1 ─┬─ 2 ─┬─ 3 ─┬─ 9 ── (with 4, 7)
   │     │     ├─ 14
   │     │     ├─ 15
   │     │     └─ 12 ── 13 (with 7)
   │     └─ 4 ─── 10 ── 11 (with 8)
   └─ 7 (needs 6 for the assets suite)
5 (after the rebase)    6 (Rust)    8
16 last
```
