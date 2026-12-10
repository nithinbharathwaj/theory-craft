# Design tokens

[`tokens.json`](tokens.json) is the single source of truth. `pnpm tokens:build` (M1-25) turns it into
`apps/web/src/styles/tokens.css`. Components use the CSS custom properties only, never raw hex values.

- **Format.** W3C Design Tokens draft: `$value`, `$type`, `{alias}` references.
- **CSS names.** The path is joined with `-` and prefixed with `--tc-`. For example,
  `color.surface.raised` becomes `--tc-color-surface-raised`, and `space.4` becomes `--tc-space-4`.
- **TypeScript.** The build also emits `tokens.ts`. PixiJS needs numbers, not CSS variables, so the
  tree reads colours from there as `0xRRGGBB`. Every colour token is therefore an opaque `#rrggbb`.
- **One theme.** The app is dark only. The game is dark, and one theme halves the testing.
  `forced-colors` is supported instead (see [a11y-contrast.md](a11y-contrast.md)).
- **Version.** `$version` 2.0.0 is the refresh described below. Token names from 1.x are kept
  wherever the role is the same, so components change by value, not by name.

## The look in one paragraph

A calm, modern dark interface with one warm accent. Surfaces are graphite with a faint warm tint,
layered by small, even steps in lightness and separated by 1px borders and soft shadows. Ember gold
is the only accent, and it means "this is active or chosen": the primary button, the selected card,
the current step, the active tab, the allocated path, the focus ring. App chrome is set in one
sans-serif, in sentence case, with tight titles. The game's flavour comes from the content, not the
chrome: Cinzel names the game's things (classes, ascendancies, items, passives) and nothing else,
and game art appears where the game is (the tree, item headers). No grain, no gold hairlines, no
chamfered panels, no uppercase headings.

### What changed from 1.x, and why

| 1.x | 2.0 | Why |
|---|---|---|
| Umber blacks (`#110f0e`, visibly brown) | Graphite with a faint warm tint (`#181715`) | Brown plus gold read as an old forum skin; a near-neutral base lets the one accent carry the warmth |
| Aged gold `#c3913f` fill, `#a57731` lines | Ember gold `#d99f36` fill and lines, `#f9c87b` text | Cleaner and a little brighter; still the allocated-path art's colour at the light end |
| Cinzel for every heading, in small capitals | The sans for all headings; Cinzel only for names of game things | Headings in Cinzel were the strongest "old" cue, and they are slower to scan |
| Uppercase tracked overlines on every group | Sentence-case 12px labels; uppercase only in table group headers | Calmer, and easier to read |
| 4px corners, chamfered panels, gold hairlines | 6px controls, 10px panels and cards, 14px dialogs; 1px neutral borders | Softer modern geometry; the chamfer stays only on item cards |
| Grain on every surface, vignette on the app | No grain; vignette on the tree canvas only; one faint glow on Start and New build | Texture added noise without information |
| Gold ring in every popover's shadow | Neutral 1px border plus a soft shadow | Gold is kept for "active or chosen" |
| Controls 28 / 32 / 40px | 28 / 36 / 44px | Larger default targets; the primary flow buttons meet 44px on every pointer |

## Colour

### Primitives

| Ramp | Steps | Role |
|---|---|---|
| `ink` | 50 `#f5f3f0` → 950 `#0f0d0c` | Graphite neutrals (OKLCH chroma 0.0045, hue 75): text and surfaces |
| `gold` | 50 `#ffefd4` → 900 `#2b1f0d` | Ember gold (OKLCH hue 78): accent, selection, focus, data marks |
| `bronze` | 200 `#e6a77a` → 900 `#26150c` | Unique items, ascendancy rings on the tree, flavour text |
| `blood` | 300 `#f2786a`, 500, 800 | Negative state, deallocation |

The ink and gold ramps were stepped in OKLCH, so equal steps look equal, and converted to sRGB.
Primitives are not used directly in components; use the semantic tokens below.

### Surfaces (lightest text sits on the darkest surface)

| Token | Hex | Use |
|---|---|---|
| `surface.canvas` | `#0f0d0c` | Tree canvas, app backdrop |
| `surface.sunken` | `#131210` | Input interiors, code wells, KPI tiles, emblem tiles |
| `surface.base` | `#181715` | Page |
| `surface.raised` | `#1f1d1b` | Panels, cards, sidebar, flow footer |
| `surface.overlay` | `#262422` | Tooltips, menus, popovers, dialogs, palette |
| `surface.hover` | `#2e2c2a` | Hovered rows and controls |
| `surface.selected` | `#322819` | Selected rows, selected option cards, active tab well (gold-tinted) |

Depth comes from the step plus a 1px border, with a shadow only where something floats.

### Borders

| Token | Value | Use |
|---|---|---|
| `border.subtle` | `ink.700` | Dividers inside panels, the top bar and status bar edges, KPI tiles |
| `border.default` | `ink.600` | Panel, card and popover outlines |
| `border.strong` | `ink.500` | Hovered card outline |
| `border.control` | `ink.300` | Inputs, checkboxes, radios, upcoming step markers. Must reach 3:1 (WCAG 1.4.11). |
| `border.controlHover` | `ink.200` | Hovered control |
| `border.accent` | `gold.400` | Selected option card, active tab indicator, checked controls, current step |
| `border.focus` | `gold.100` | The focus ring: 2px solid, 2px offset |

### Text

`text.primary` for values and body, `text.secondary` for labels, `text.muted` for meta and
placeholders, `text.accent` (gold) for links, the active tab and the name on a selected option
card, `text.onAccent` on gold fills. **Headings are `text.primary`, not gold.** Every text token
passes AA on every surface; most pass AAA.

### Rarity, mods and stats

| Group | Tokens | Rule |
|---|---|---|
| `rarity.*` | normal, magic, rare, unique, gem, currency | Item and gem names only. The card header also prints the rarity as a word. |
| `mod.*` | explicit, implicit, enchant, rune, fractured, desecrated, corrupted, unsupported, flavour | Item modifier lines. `unsupported` always comes with a "Not supported" tag. |
| `stat.*` | life, mana, es, spirit, rage, str, dex, int, armour, evasion, physical, fire, cold, lightning, chaos | **Identity marks only:** the 8px square beside a KPI label and the 6px dot beside a stat row. Labels and values stay in text tokens. |

The values are ours, not the game's. Each one was lifted just enough to pass AA on `surface.hover`
and `surface.selected` (for example, unique moves from the game's `#af6025`, which fails, to `#d98a48`).

In 1.x stat labels were set in their stat colour. In 2.0 the label is `text.secondary` and the
colour moves to a small mark before it. The word still names the stat; the mark lets a PoB player
find "the red one" at a glance; and a column of labels no longer turns into a rainbow. See
[components.md](components.md#statrow).

### Status

`status.positive | negative | warning | info`, each with a `…Bg` for chips and banners. Status colours
are reserved for state: deltas, diagnostics, toasts and validation. Each one always ships with an
icon and a word or sign.

### Tree and chart

`color.tree.*` covers the procedural fallback and the overlays drawn in both modes (glow, path
preview, search match, keyboard cursor); see [tree-style.md](tree-style.md). `color.chart.*` holds the
single-hue data marks: resistance meters, contribution bars, and the ordinal ramp for the node-power
heat map. The app has no categorical chart palette on purpose. Damage types are compared as ranked
bars in one hue, with the type named on each row. The ordinal ramp passes the palette validator
(`--ordinal --mode dark`) on the 2.0 canvas `#0f0d0c`.

## Type

See [typography.md](typography.md). Sizes use `rem` with a 16px root:

| Token | px | Use |
|---|---|---|
| `font.size.xs` | 12 | Captions, labels, meta. **Nothing is smaller.** |
| `font.size.sm` | 13 | Dense rows: sidebar, tables |
| `font.size.md` | 14 | Default UI text |
| `font.size.lg` | 16 | Lead text, small titles, inputs on touch |
| `font.size.xl` | 18 | Panel titles; game names on cards |
| `font.size.2xl` | 22 | Large game names; screen titles on narrow widths |
| `font.size.3xl` | 28 | Screen and step titles; KPI values |
| `font.size.4xl` | 40 | The Start page title only |

Line heights: `tight` 1.15, `heading` 1.25, `snug` 1.35, `normal` 1.45, `relaxed` 1.55. Letter
spacing: `tight` −0.02em, `snug` −0.01em, `normal` 0, `display` 0.02em (Cinzel), `wordmark` 0.04em,
`overline` 0.06em. Every number uses `font-variant-numeric: tabular-nums lining-nums`
(`font.numeric.tabular`) and the UI family.

## Space and size

- Use the 4px grid (`space.*`).
  - **Inside components:** 8px between related items, 12px inside rows and tiles, 16–20px panel
    and card padding.
  - **Between blocks:** 16px between cards in a grid, 20px between panels, 28–40px between page
    sections.
  - **Page padding:** 32px wide, 24px medium, 16px narrow.
- Controls are 28 (`sm`), 36 (`md`, default) or 44px (`lg`) tall. Under `(pointer: coarse)` every
  hit target is at least 44px; the visual element may stay smaller if its hit area is padded.
  Primary flow actions (Next, Create build, the Start page actions) are `lg` on every pointer.
- Column widths: `size.contentMax` 1200 (screens with a sidebar), `size.flowMax` 960 (New build),
  `size.startMax` 880 (Start), `size.formMax` 560 (single-column forms).
- The shell has fixed sizes (`size.topbar`, `size.statusbar`, `size.sidebar`, `size.flowFooter`); see
  [screens/shell.md](screens/shell.md).
- ClassMedallions are 32 (`size.emblem.xs`), 40 (`sm`), 56 (`stack`), 64 (`md`) or 96px (`lg`).
- ArtOptionCards keep a 5:6 aspect ratio (`size.artCard.aspect`): 228×274 at four columns in
  `size.flowMax`.

## Radius and borders

| Token | Value | Use |
|---|---|---|
| `radius.xs` | 2px | Tags, Kbd, meter tracks |
| `radius.sm` | 6px | Buttons, inputs, tooltips, KPI tiles, hovered rows |
| `radius.md` | 10px | Panels, cards, option cards, popovers, menus, banners |
| `radius.lg` | 14px | Dialogs, palette, Start page choice cards, emblem tiles |
| `radius.pill` | 999px | Chips, delta chips, step markers |
| `radius.chamfer` | 6px | Item cards only (see below) |

- Nested corners: an inner element's radius is the outer radius minus the padding between them,
  floored at `radius.xs`.
- `radius.chamfer` is a 45° cut done with `clip-path`, on the top-left and bottom-right corners of
  **item cards only**: it is the one frame that says "this is a game object". Because `clip-path`
  also clips the outline, item cards draw their focus ring on an inner wrapper.
- Borders are 1px. `border.control` and `border.accent` are the only borders that must reach 3:1;
  the others are decorative. A selected card's 2px accent outline is drawn as a 1px border plus a
  1px inset shadow, so selecting never shifts the layout.

## Elevation and effects

| Token | Use |
|---|---|
| `elevation.1` | Panels, cards, tiles: a 1px soft shadow under the border |
| `elevation.2` | Hovered cards, sticky headers, the flow footer (shadow cast upwards) |
| `elevation.3` | Tooltips, menus, popovers, with a 1px `border.default` |
| `elevation.4` | Dialogs, command palette, sheets, with a 1px `border.default` |
| `effect.backdrop` | One faint ember glow at the top of the Start page and the New build flow |
| `effect.artScrim` | Behind the text block of an art card: `ink.950` from 0.92 at the bottom to 0.84 at the top of the text, fading to 0 over 48px above it. `color.art.scrimFloor` is the lightest it can be, and it is in the contrast check. |
| `effect.artIndicator` | A 28px `ink.950` disc at 0.72 behind the radio indicator on art (`color.art.indicatorFloor` at worst) |
| `effect.vignette` | Tree canvas only |
| `effect.noise` | Retired from app surfaces; allowed on the tree canvas only |
| `effect.hairlineGold` | Item card section separators in fallback mode only |
| `effect.glowGold` | Selected gem chip and allocated node in HTML lists (game objects only) |
| `effect.tree.*` | Edge widths, glow strip, halo, dim levels for the tree |

Effects are decoration. Turning them all off (forced colours, or the low-power setting) must
leave every state readable.

## Motion

| Token | Value | Use |
|---|---|---|
| `duration.fast` | 90ms | Hover colour, press, selection change, outgoing step |
| `duration.base` | 140ms | Tooltip and delta chip enter, check badge |
| `duration.moderate` | 200ms | Drawers, tab indicator slide, incoming step, stepper connector |
| `duration.slow` | 280ms | Value count-up after a committed change |
| `duration.deliberate` | 420ms | Page fades, search pulse half-period |
| `easing.standard` / `enter` / `exit` | | Default, entering, leaving |
| `easing.emphasized` | slight overshoot | Delta chips only |
| `motion.tree.*` | | Inertia, zoom step and animation, fly-to; see [tree-style.md](tree-style.md) |

Hovered ChoiceCards (the Start page) rise 1px (`translateY(-1px)`) with `elevation.2` over
`duration.fast`. Cards in a grid (OptionCards) never move on hover; nothing else does either.

**Reduced motion** (`prefers-reduced-motion: reduce`, or the in-app setting) sets every duration
above `fast` to 0. Opacity fades stay but are capped at 90ms. There is no inertia, no overshoot, no
pulsing, no rise on hover and no step slide. Zoom and fly-to jump. Count-ups swap instantly. Tests
run with reduced motion on.

## Iconography

- **Lucide** (ISC licence) for every UI icon, in `currentColor`: 16px at 1.5px stroke in dense
  places (rows, buttons, tags), 20px at 1.75px in toolbars and banners, 24px at 1.75px in emblems
  and empty states.
- **Classes and ascendancies use the game's own art**, never icons: ArtOptionCard and
  ClassMedallion, built from Path of Building's pinned files (see [class-art.md](class-art.md)). In
  fallback mode they show a Cinzel monogram. Lucide icons are for UI actions and states only.
  No GGG logo is used anywhere.
- Icons never carry meaning alone: a word, a tooltip or an `aria-label` always goes with them.

## Layers and breakpoints

- `zIndex`: canvas HUD 5 < sticky 10 (flow footer, sticky headers) < sidebar 20 < top bar 30 <
  drawer 40 < popover 50 < tooltip 60 < dialog 70 < toast 80 < skip link 90. A component that
  positions children (emblems, cards) sets `isolation: isolate` so its children never stack above
  sticky elements.
- Breakpoints (min-width): `sm` 480, `md` 768, `lg` 1024, `xl` 1280, `2xl` 1600. Screen specs use
  three layouts: **narrow** (below `md`), **medium** (`md` to below `xl`) and **wide** (`xl` and up).

## Changing tokens

1. Edit `tokens.json`.
2. Run `node docs/design/ui/scripts/contrast.mjs --write docs/design/ui/a11y-contrast.md`. It must exit 0.
3. A new text colour goes in `contrast.textRoles`. A new coloured fill with text on it goes in
   `contrast.componentPairs`. A new control boundary or data mark goes in `contrast.nonText`.
4. Screenshot baselines will change; the PR needs the `update-snapshots` label.
