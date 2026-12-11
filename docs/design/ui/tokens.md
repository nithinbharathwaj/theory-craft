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
- **Version.** `$version` 2.1.0 ("Ember glass") adds an effects layer on top of the 2.0 refresh:
  the gold-to-ember gradient, a cool arcane accent for glows, glass surfaces, an animated backdrop
  and hover motion. 2.0 token names and values are kept (one value changes: `font.size.4xl`), so
  2.1 is additive. See [Modern effects](#modern-effects).

## The look in one paragraph

**2.1.** A dark, modern interface lit by embers. Behind everything a slow, low-contrast aurora
(ember, arcane violet and a little gold) drifts on the canvas. Panels are tinted glass with a 1px
edge that catches light on top; the chrome that floats over content (top bar, footer, toasts,
palette) is frosted. The accent is a **gold-to-ember gradient** and still means "active or
chosen". Arcane violet is the cool counterpoint and only ever glows: in the backdrop and in the
ring that turns around a hovered card. Cards answer the pointer: they rise, a soft light follows
the cursor, the art zooms and drifts, and a gradient ring traces the edge. Numbers count to their
new value. All of it switches off with reduced motion, and none of it carries meaning on its own.

**2.0** (still the base):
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

### What 2.1 adds, and why

The maintainer's verdict on the 2.0 art mockups was "still old fashioned". 2.0 fixed the
structure (sans headings, sentence case, flat graphite panels) but stayed static and flat. 2.1
keeps every 2.0 decision and adds the depth and response that make a 2026 app feel alive.

| 2.0 | 2.1 | Why |
|---|---|---|
| Flat `surface.base` page with one faint glow on Start | An animated aurora on `surface.canvas` behind every screen except the tree (`effect.aurora`) | Depth and atmosphere without texture; it moves too slowly to notice while reading |
| Opaque `surface.raised` panels, 1px neutral border | Tinted glass panels (`effect.glass.panel`), a 1px gradient edge lit from the top (`effect.gradient.edge`) and an inner highlight | Layering reads as depth; the edge light replaces a flat grey line |
| Opaque top bar and footer | Frosted chrome (`effect.glass.chrome`, `backdrop-filter`) | Content scrolls visibly under the bar, as in current OS and game launchers |
| Solid gold primary | Gold-to-ember gradient with a hover sheen, a press scale and a glow | The one place the accent is loud, it should feel lit |
| Cards in a grid never move | Cards rise 4px, light follows the pointer, the art zooms 6% and drifts, a gradient ring turns around the edge; optional 3D tilt | The class and ascendancy choice is the most "game" moment in the app |
| Static 1px stepper connectors | Gradient connectors that fill between steps; step changes use View Transitions | Progress is felt, not just shown |
| Values swap; meters jump | Values count up; meters tween and glow at the cap; KPI tiles grow a sparkline | Change is visible at a glance |
| One accent | Gold-to-ember plus arcane violet for glows only | A cool counterpoint makes the warm accent read as light, not as brown |

## Colour

### Primitives

| Ramp | Steps | Role |
|---|---|---|
| `ink` | 50 `#f5f3f0` → 950 `#0f0d0c` | Graphite neutrals (OKLCH chroma 0.0045, hue 75): text and surfaces |
| `gold` | 50 `#ffefd4` → 900 `#2b1f0d` | Ember gold (OKLCH hue 78): accent, selection, focus, data marks |
| `bronze` | 200 `#e6a77a` → 900 `#26150c` | Unique items, ascendancy rings on the tree, flavour text |
| `blood` | 300 `#f2786a`, 500, 800 | Negative state, deallocation |
| `ember` (2.1) | 100 `#ffdac1` → 900 `#291508` | The far end of the accent gradient and the warm glows. Never text on its own; 300 to 500 carry `text.onAccent` inside the gradient |
| `arcane` (2.1) | 200 `#d2c1ff` → 900 `#18102a` | Decoration only: the backdrop and the hover ring. Never text, state or data |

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

### Glass and backdrop floors (2.1)

Text never sits on a translucent colour the contrast script cannot see. Each glass surface and
the backdrop has an **opaque floor**: the brightest it can ever be, worked out by compositing at
its alpha over the brightest thing that can be behind it and rounding towards lighter. The
floors are in `contrast.surfaces`, so every text role is checked on them at 4.5:1.

| Token | Hex | Worst case it stands for |
|---|---|---|
| `backdrop.floor` | `#3d2a2a` | The canvas with all three aurora blobs at peak alpha on the same pixel, plus the noise at its peak |
| `glass.panelFloor` | `#26201f` | `effect.glass.panel` (ink.800 at 0.78) over `backdrop.floor` |
| `glass.panelSpotFloor` | `#342c28` | `panelFloor` with the hover spotlight at its brightest |
| `glass.chromeFloor` | `#302f2d` | `effect.glass.chrome` (ink.850 at 0.90) over pure white: anything may scroll under the top bar |
| `glass.floatFloor` | `#2d2b29` | `effect.glass.float` (ink.800 at 0.94) over pure white: toasts and popovers float over anything |

**Opacity floors are rules, not suggestions.** Lowering a glass alpha, raising an aurora alpha
or the noise opacity, or placing panel glass over content (instead of over the backdrop) needs a
new floor and a passing contrast run. Panel glass is for the backdrop only; anything that floats
over content uses chrome or float glass.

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
| `font.size.4xl` | 52 | The Start page title only (40 before 2.1) |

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

### 2.1 effect tokens

| Group | Tokens | Use |
|---|---|---|
| `effect.glass` | `panel`, `sunken`, `chrome`, `float`, `blur`, `highlight` | Glass surfaces; see [the floors](#glass-and-backdrop-floors-21) |
| `effect.gradient` | `accent`, `accentHover`, `accentActive`, `text`, `edge`, `ringSelected`, `ringActive`, `meter`, `progress`, `sheen`, `shimmer`, `hairline` | Every gradient in the app. The hex stops are token values; a test checks that (see the delivery plan) |
| `effect.glow` | `focus`, `accent`, `selected`, `cap`, `current` | Coloured shadows. Each decorates a state that also has a non-colour cue |
| `effect.aurora` | `ember`, `arcane`, `gold`, `noiseOpacity` | The backdrop |
| `effect.spotlight` | `fill`, `edge`, `art` | The pointer light on cards; reads `--mx` and `--my` |
| `effect.hover` | `liftCard`, `liftChoice`, `artZoom`, `parallaxPx`, `tiltDeg`, `perspective` | Hover motion limits |
| `elevation.lift` | | Hovered cards; an ember under-glow under a deep shadow |

`effect.backdrop` (2.0's one faint glow) is superseded by the aurora and is no longer used.

## Motion

| Token | Value | Use |
|---|---|---|
| `duration.fast` | 90ms | Hover colour, press, selection change, outgoing step |
| `duration.base` | 140ms | Tooltip and delta chip enter, check badge |
| `duration.moderate` | 200ms | Drawers, tab indicator slide, incoming step, stepper connector |
| `duration.slow` | 280ms | Value count-up after a committed change |
| `duration.deliberate` | 420ms | Page fades, search pulse half-period, stepper connector fill |
| `duration.countUp` (2.1) | 640ms | Values counting up, meters tweening |
| `duration.sheen` (2.1) | 700ms | One sheen sweep on a primary button |
| `duration.ring` (2.1) | 4000ms | One turn of the hover ring |
| `duration.shimmer` (2.1) | 1400ms | One skeleton shimmer pass |
| `easing.glide` (2.1) | expo-out | Lifts, tilt return, count-ups, connector fills, view transitions |
| `easing.standard` / `enter` / `exit` | | Default, entering, leaving |
| `easing.emphasized` | slight overshoot | Delta chips only |
| `motion.tree.*` | | Inertia, zoom step and animation, fly-to; see [tree-style.md](tree-style.md) |

Hover motion (2.1): ChoiceCards rise 3px and ArtOptionCards and BentoTiles 4px, over
`duration.slow` with `easing.glide`; see [components.md](components.md#5-effects) for each
effect. 2.0's "cards in a grid never move" rule is replaced.

**Reduced motion** (`data-motion="reduce"` on `<html>`) sets every duration above `fast` to 0.
`data-motion` is the single source of truth: it holds Settings → "Reduce motion" when the user
chose, else `prefers-reduced-motion`, so an explicit choice beats the system setting in both
directions. The `@media (prefers-reduced-motion: reduce)` copies apply only to
`:root:not([data-motion])`, as a fallback when the inline script has not run. Opacity fades stay but
are capped at 90ms. There is no inertia, no overshoot, no pulsing, no rise on hover and no step
slide. Zoom and fly-to jump. Count-ups swap instantly. 2.1 adds: the aurora is still; no tilt,
parallax, art zoom, sheen or press scale; the hover ring and the skeleton shimmer are static
(`animation: none`, never a 0ms infinite loop); view transitions are skipped. Colour, border and
opacity changes stay, so hover and selection are still visible. Tests run with reduced motion on.

**Reduced transparency** (`data-glass="off"`, from Settings → "Reduce transparency" when the
user chose, else `prefers-reduced-transparency`) replaces every glass surface with its opaque
fallback and hides the aurora and the noise (`surface.base` behind everything). As with motion,
the user's choice wins, and the media query applies only to `:root:not([data-glass])`.

**Runtime variables in tokens.** A token whose value reads a variable that is not itself a token
(the spotlights read `--mx` and `--my`, `effect.gradient.ringActive` reads `--tc-angle`) is
declared on `*, ::before, ::after` instead of `:root`, so it resolves on the element that uses
it. A token test fails if a `:root` declaration reads such a variable.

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

## Modern effects

A short guide to the 2.1 layer. Component-level specs, with every state and the reduced-motion
behaviour, are in [components.md](components.md#5-effects). The order they ship in is in
[delivery-2.1.md](delivery-2.1.md).

| Effect | Where | How | Off when |
|---|---|---|---|
| Aurora backdrop | Behind every screen but the tree canvas | 3 radial blobs, each a compositor layer, `transform` drift over 64 to 80s; static noise above | Reduced motion (still), reduced transparency or forced colours (hidden) |
| Glass | Panels (tint), chrome and floating layers (frosted) | Translucent fill, `effect.gradient.edge` border via a masked pseudo-element, `effect.glass.highlight` | Reduced transparency, no `backdrop-filter` support (`@supports`), forced colours |
| Spotlight | Glass cards, art cards, bento tiles | One passive `pointermove` listener, rAF-throttled, writes `--mx`/`--my` on the hovered card only | Coarse pointers (no hover); forced colours |
| Lift, art zoom, parallax | ChoiceCard, ArtOptionCard, BentoTile (identity) | `transform` on the card and its `<img>`; the shadow is a pre-rendered pseudo-element faded with `opacity` | Reduced motion |
| 3D tilt (optional) | ChoiceCard, ArtOptionCard | `perspective` + `rotateX/Y` from the same listener, at most 4° | Reduced motion, coarse pointer, Settings → "Tilt cards" off |
| Hover ring | ArtOptionCard (hover, selected + hover) | `conic-gradient(from var(--tc-angle))` on a masked pseudo-element; `@property --tc-angle` animated | Reduced motion (static ring) |
| Sheen and press | Primary button | A gradient band translated across once on hover; `scale(0.97)` on press | Reduced motion |
| Count-up and sweep | KPI tiles, stat rows, bento figures | rAF tween with `easing.glide`; the accessible name holds the final value at once | Reduced motion (swap) |
| Meter glow | ResistanceMeter at cap | `effect.glow.cap` on the fill | Forced colours |
| Step and route transitions | New build steps, route changes | View Transitions API; fallback is a CSS fade-and-rise on the new content | Reduced motion (90ms fade only) |
| Skeleton shimmer | Loading states | A gradient band translated across each block | Reduced motion (static block) |

### Performance budget

Target: 60fps on a mid-range laptop (integrated GPU, 1440×900, DPR 1 to 2) while hovering across
the class grid with the aurora running. Rules:

1. **Animate only `transform` and `opacity`.** The aurora, lift, tilt, parallax, art zoom, sheen,
   shimmer and connector fills all do. Nothing animates `box-shadow`, `filter`, `width` or
   `background-position`. The two exceptions repaint one small element: the hover ring's
   `--tc-angle` (one card at a time) and the meter fill's `width` on a committed change.
2. **No blur over the backdrop.** Panel glass is a tint without `backdrop-filter`: the aurora has
   no detail to blur, and a blur over a moving layer is recomputed every frame. Only the chrome
   strips (top bar 56px, status bar 28px, flow footer 72px) and floating layers use
   `backdrop-filter`, at 20px.
3. **No huge blurred layers.** The aurora blobs are radial gradients, soft by construction; no
   `filter: blur()` on large elements. The noise is static and normally blended (a blend mode
   over the moving aurora would repaint the viewport every frame).
4. **One pointer listener** for every card, passive and rAF-throttled. It caches the hovered
   card's rect on enter, writes at most four custom properties per frame on that card only, and
   does nothing for touch or pen.
5. **`will-change`** only on the three aurora blobs. Cards get it implicitly while transformed.
6. **No effect libraries.** CSS (`@property`, `conic-gradient`, masks, `backdrop-filter`, View
   Transitions) plus about 60 lines of TypeScript for the pointer handler and the count-up.
7. The tree route hides the aurora (`display: none`), so PixiJS has the GPU to itself.
8. Pause what cannot be seen: CSS animations stop in background tabs on their own; the count-up
   uses rAF, which does the same.

The prototype holds these rules; check them in a PR with the Performance panel (no long
"Paint" or "Layerize" bars while hovering) before merging the effects slice. A long task is over
8 ms. `pnpm perf:hover` checks it headlessly (it needs a running preview server); see [delivery-2.1.md](delivery-2.1.md#16-effects-acceptance).

## Changing tokens

1. Edit `tokens.json`.
2. Run `node docs/design/ui/scripts/contrast.mjs --write docs/design/ui/a11y-contrast.md`. It must exit 0.
3. A new text colour goes in `contrast.textRoles`. A new coloured fill with text on it goes in
   `contrast.componentPairs`. A new control boundary or data mark goes in `contrast.nonText`.
4. Screenshot baselines will change; the PR needs the `update-snapshots` label.
