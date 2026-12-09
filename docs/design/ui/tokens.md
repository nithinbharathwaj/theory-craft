# Design tokens

[`tokens.json`](tokens.json) is the single source of truth. `pnpm tokens:build` (M1-25) turns it into
`apps/web/src/styles/tokens.css`. Components use the CSS custom properties only, never raw hex values.

- **Format.** W3C Design Tokens draft: `$value`, `$type`, `{alias}` references.
- **CSS names.** The path is joined with `-` and prefixed with `--tc-`. For example,
  `color.surface.raised` becomes `--tc-color-surface-raised`, and `space.4` becomes `--tc-space-4`.
- **TypeScript.** The build also emits `tokens.ts`. PixiJS needs numbers, not CSS variables, so the
  tree reads colours from there as `0xRRGGBB`.
- **One theme.** The app is dark only. The game is dark, and one theme halves the testing.
  `forced-colors` is supported instead (see [a11y-contrast.md](a11y-contrast.md)).

## The look in one paragraph

Deep warm blacks, not blue-greys. Aged gold is the only accent and is used sparingly: headings,
the active tab, the allocated path, the focus ring. Bronze marks uniques and ascendancy. Rarity and
stat colours follow the game's conventions so players read them instantly. Surfaces are flat and
crisp, with a faint grain and a vignette for mood, sharp 4px corners, gold hairlines in place of
heavy frames, and one gothic accent (a 45° chamfered corner) on item cards and panel headers.
Motion is quick and purposeful. Nothing is skeuomorphic, and we never copy the game's UI chrome.

## Colour

### Primitives

The colours were sampled from the game art exported with PoB: tooltip and header backgrounds
(`#100000` to `#201010`), rare and unique separators (`#c09040`, `#c06040`), and the allocated
connector art (`#f0d080`).

| Ramp | Steps | Role |
|---|---|---|
| `ink` | 50 `#ede6d8` → 950 `#090807` | Warm charcoal neutrals: text and surfaces |
| `gold` | 50 `#f8edcc` → 900 `#22190d` | Accent, allocation, focus, data marks |
| `bronze` | 200 `#e6a77a` → 900 `#26150c` | Unique items, ascendancy, flavour text |
| `blood` | 300 `#f2786a`, 500, 800 | Negative state, deallocation |

Primitives are not used directly in components; use the semantic tokens below.

### Surfaces (lightest text sits on the darkest surface)

| Token | Hex | Use |
|---|---|---|
| `surface.canvas` | `#090807` | Tree canvas, app backdrop |
| `surface.base` | `#110f0e` | Page |
| `surface.sunken` | `#0d0b0a` | Input interiors, code wells |
| `surface.raised` | `#181513` | Panels, cards, sidebar |
| `surface.overlay` | `#211d1a` | Tooltips, menus, dialogs, palette |
| `surface.hover` | `#2a2521` | Hovered rows |
| `surface.selected` | `#2e261b` | Selected rows, active tab well |

Each step is a small, even lift in lightness. Depth comes from the step plus `elevation`, not from borders.

### Text

`text.primary` for values and body, `text.secondary` for labels, `text.muted` for meta and
placeholders, `text.accent` (gold) for display headings and links, `text.onAccent` on gold buttons.
Every text token passes AA on every surface; most pass AAA.

### Rarity, mods and stats

| Group | Tokens | Rule |
|---|---|---|
| `rarity.*` | normal, magic, rare, unique, gem, currency | Item and gem names only. The card header also prints the rarity as a word. |
| `mod.*` | explicit, implicit, enchant, rune, fractured, desecrated, corrupted, unsupported, flavour | Item modifier lines. `unsupported` always comes with a "Not supported" tag. |
| `stat.*` | life, mana, es, spirit, rage, str, dex, int, armour, evasion, physical, fire, cold, lightning, chaos | **Labels only.** Values stay `text.primary`. |

The values are ours, not the game's. Each one was lifted just enough to pass AA on `surface.hover`
and `surface.selected` (for example, unique moves from the game's `#af6025`, which fails, to `#d98a48`).

### Status

`status.positive | negative | warning | info`, each with a `…Bg` for chips and banners. Status colours
are reserved for state: deltas, diagnostics, toasts and validation. Each one always ships with an
icon and a word or sign.

### Tree and chart

`color.tree.*` covers the procedural fallback and the overlays drawn in both modes (glow, path
preview, search match, keyboard cursor); see [tree-style.md](tree-style.md). `color.chart.*` holds the
single-hue data marks: resistance meters, contribution bars, and the ordinal ramp for the node-power
heat map. The app has no categorical chart palette on purpose. Damage types are compared as ranked
bars in one hue, with the type named on each row.

## Type

See [typography.md](typography.md). Sizes use `rem` with a 16px root. The UI default is 14px
(`font.size.md`), and dense rows use 13px. **Nothing is smaller than 12px.** Every number uses
`font-variant-numeric: tabular-nums lining-nums` (`font.numeric.tabular`) and the UI family.

## Space and size

- Use the 4px grid (`space.*`). Panels have 16px padding, dense rows 8px, and gaps between panels 12px.
- Controls are 28, 32 or 40px tall. Under `(pointer: coarse)`, every hit target is at least 44px; the
  visual element may stay smaller if its hit area is padded.
- The shell has fixed sizes (`size.topbar`, `size.statusbar`, `size.sidebar`); see
  [screens/shell.md](screens/shell.md).

## Radius and borders

- 4px (`radius.sm`) on controls, panels and tooltips; 6px on dialogs and the palette; pill on chips.
- `radius.chamfer` is a 6px 45° cut done with `clip-path`. It goes on the top-left and bottom-right corners of item cards
  and panel headers only. Because `clip-path` also clips the outline, chamfered elements draw
  their focus ring on an inner wrapper.
- Borders are 1px. `border.control` is the only border that must reach 3:1; the others are decorative.

## Elevation and effects

| Token | Use |
|---|---|
| `elevation.1` | Panels: a faint top inner highlight and a tight shadow |
| `elevation.2` | Hovered cards, sticky headers |
| `elevation.3` | Tooltips, menus, popovers (with a gold 1px ring at 28%) |
| `elevation.4` | Dialogs, command palette |
| `effect.noise` | Grain on base, raised and overlay, 3.5% soft-light. One shared SVG tile. |
| `effect.vignette` | App backdrop and tree canvas only |
| `effect.hairlineGold` | 1px separator under panel titles and between item card sections |
| `effect.glowGold` | Hovered item card, selected gem chip |
| `effect.tree.*` | Edge widths, glow strip, halo, dim levels for the tree |

Effects are decoration. Turning them all off (forced colours, or the low-power setting) must
leave every state readable.

## Motion

| Token | Value | Use |
|---|---|---|
| `duration.fast` | 90ms | Hover colour, press |
| `duration.base` | 140ms | Tooltip and delta chip enter |
| `duration.moderate` | 200ms | Drawers, tab indicator slide |
| `duration.slow` | 280ms | Value count-up after a committed change |
| `duration.deliberate` | 420ms | Page fades, search pulse half-period |
| `easing.standard` / `enter` / `exit` | | Default, entering, leaving |
| `easing.emphasized` | slight overshoot | Delta chips only |
| `motion.tree.*` | | Inertia, zoom step and animation, fly-to; see [tree-style.md](tree-style.md) |

**Reduced motion** (`prefers-reduced-motion: reduce`, or the in-app setting) sets every duration
above `fast` to 0. Opacity fades stay but are capped at 90ms. There is no inertia, no overshoot and
no pulsing. Zoom and fly-to jump. Count-ups swap instantly. Tests run with reduced motion on.

## Layers and breakpoints

- `zIndex`: canvas HUD 5 < sticky 10 < sidebar 20 < top bar 30 < drawer 40 < popover 50 <
  tooltip 60 < dialog 70 < toast 80 < skip link 90.
- Breakpoints (min-width): `sm` 480, `md` 768, `lg` 1024, `xl` 1280, `2xl` 1600. Screen specs use
  three layouts: **narrow** (below `md`), **medium** (`md` to below `xl`) and **wide** (`xl` and up).

## Changing tokens

1. Edit `tokens.json`.
2. Run `node docs/design/ui/scripts/contrast.mjs --write docs/design/ui/a11y-contrast.md`. It must exit 0.
3. A new text colour goes in `contrast.textRoles`. A new coloured fill with text on it goes in
   `contrast.componentPairs`. A new control boundary or data mark goes in `contrast.nonText`.
4. Screenshot baselines will change; the PR needs the `update-snapshots` label.
