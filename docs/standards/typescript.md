# TypeScript and web standards

Reviewers audit every `apps/web` PR against this document. ADR-0004 sets the stack, and the design
system lives in `docs/design/ui/`.

## Toolchain

- Use TypeScript `strict`, with `noUncheckedIndexedAccess` and `exactOptionalPropertyTypes`.
- ESLint (typescript-eslint strict and React hooks rules) and Prettier must pass.
- `pnpm -r typecheck lint test` must be green.
- Do not use `any`. Use `unknown` plus narrowing at the boundaries. A `// @ts-expect-error` needs a
  linked reason.

## Structure

- Use a feature-folder layout: `src/features/<screen>/` holds the components, hooks, local state and
  tests for that screen. Shared UI lives in `src/ui/`, and shared logic in `src/lib/`.
- **The engine boundary.** Only `src/engine/` talks to the worker. Components consume typed
  `CalcResult` DTOs through hooks. They never import the WASM module, and never index by PoB key
  strings outside the generated key constants.
- State: Zustand stores per domain (`build`, `ui`, `library`). Derived data comes from selectors.
  Components get no prop-drilling deeper than two levels.
- **Styling** uses design tokens only (`tokens.css` CSS variables).
  - Raw hex colours, magic spacing values and ad-hoc fonts are not allowed in components.
  - Motion uses the token durations and respects `prefers-reduced-motion`.
- **Asset URLs** are built from `import.meta.env.BASE_URL` plus the manifest. Never use absolute
  `/…` paths, because GitHub Pages serves the project under a base path.

## Components

- Components are small and focused. If a component needs a "section" comment, split it.
- Use the shared components from `src/ui/` before creating new ones. Apply the rule of three, as in
  `rust.md`.
- Accessibility:
  - semantic HTML;
  - labelled controls;
  - keyboard paths for every action;
  - visible focus;
  - colour is never the only signal;
  - dark theme only (v1); Windows `forced-colors` must remain usable (system colours, visible
    borders and focus).
- Icons come from Lucide (ISC). Fonts are the files named in `docs/design/ui/typography.md`; the
  Adobe "Source" fonts are shipped unmodified (never subset).
- The tree renderer (PixiJS) is isolated in `src/features/tree/render/`. React owns state, and the
  renderer receives immutable snapshots.

## Errors and resilience

- Handle worker failures (panic, timeout, request budget exceeded) in `src/engine/`. The UI shows a
  diagnostic and the app keeps working.
- Treat all imported text (build codes, XML) as untrusted. It goes only to the engine, never into
  `innerHTML`.

## Testing standard

- **Vitest** covers logic, selectors, formatters and the engine client, including the timeout and
  respawn paths.
- **Testing Library** covers component behaviour (queries by role or label, not by test ids where
  avoidable).
- **Playwright e2e** covers user flows. Values are asserted against crosscheck goldens, not
  hand-typed numbers.
- **Visual regression** uses `toHaveScreenshot` in the pinned Playwright container: fallback mode
  from M1, asset mode as well once the asset package and tree renderer land (M4). The
  effects suite (`e2e/effects.spec.ts`) compares baselines only when `TC_VISUAL=1`.
- **Accessibility:** `@axe-core/playwright` on every screen; no serious or critical violations; a
  `forced-colors: active` emulation pass on every screen. `expectAxeClean` (`e2e/axe.ts`) waits for
  finite animations to finish before it runs axe.
- **Performance:** hover-delta and tree frame-time budgets as defined in PLAN M4.
