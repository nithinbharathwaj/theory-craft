# Screen: Start (home)

Route `/`. The first screen anyone sees, and the place to choose between starting a new build and
importing one. It replaces the Import screen as home; Import moves to `/import`
([import.md](import.md)). Recent builds join in M4-08.

## Purpose

- **User:** a first-time visitor, a player with a Path of Building code, or a returning user.
- **Question it answers:** "How do I start?", and later "Where are my builds?"
- **Leads to:** the [New build](new-build.md) flow, the [Import](import.md) screen, an example
  build, or a recent build.

## Hierarchy

1. **Two choices:** New build (primary) and Import a build (secondary), side by side, equal in
   size. New build is primary because it is the path with no prerequisites.
2. **Recent builds** (M4-08), when there are any. Until then, the examples.
3. The early-version notice.

## Layout

### Wide and medium (768px and up)

```
┌──────────────────────────────────────────────────────────────────────────────┐
│ [tc] theory-craft                                                     About │ top bar 56
├──────────────────────────────────────────────────────────────────────────────┤
│                        (aurora backdrop behind everything)                   │ 72
│           (Free) Source-available build planner for Path of Exile 2 eyebrow pill │
│           Plan your build              title-hero 52/56, "your build" in gradient text│
│           Start a new character from a class, or bring in…   lead            │ 40
│           ┌────────────────────────────┐ ┌────────────────────────────┐      │
│           │ (W)(D)(H)(M)(M)(R)(S)(W)   │ │ [clipboard]                │      │ ChoiceCard
│           │ New build                  │ │ Import a build             │      │ min-height 236
│           │ Choose a class and an …    │ │ Paste a Path of Building … │      │
│           │ Class · Ascendancy · …  [Start a new build →] │ Or press Ctrl V… [Import a build →]
│           └────────────────────────────┘ └────────────────────────────┘      │ 40
│           Recent builds                                        View all     │ M4-08
│           [BuildCard] [BuildCard] [BuildCard]                               │
│           Or open an example                                    label        │
│           [(med) Monk  Level 50 · example] [(med) Mercenary …] [(med) Witch …] │
│           (i) Early version. theory-craft calculates …  What's supported     │ Banner
│           Class art © Grinding Gear Games, from Path of Building's … About │ caption
├──────────────────────────────────────────────────────────────────────────────┤
│ Engine ready · Tree 0_5 · PoB 0ed218c5                About · Support the project │ status bar 28
└──────────────────────────────────────────────────────────────────────────────┘
```

- **Page (2.1):** the aurora Backdrop with the glass-chrome top and status bars. The column is
  960px (2.1; was `size.startMax` 880px), centred, with 72px top padding, 48px bottom padding and
  a 40px gap between sections.
- **Hero (2.1):** an eyebrow pill (a glass pill with a 1px edge: a small `effect.gradient.accent`
  badge "Free" in `text.onAccent` 12/700, then "Source-available build planner for Path of Exile 2"
  in 13px `text.secondary`), 16px, the title in `title-hero` with "your build" in GradientText, 16px,
  the lead at 17/26 in `text.secondary`, at most 60ch.
- **Choices:** two ChoiceCards (glass, Spotlight, Lift, optional Tilt; see
  [components.md](../components.md#choicecard)) in a 2-column grid with a 20px gap. The New build card's top row is
  the stack of the class medallions the art has (`size.emblem.stack`, 56px; see
  [components.md](../components.md#choicecard)): the game's own art says "pick a character" before
  any words do. Import keeps its `clipboard-paste` tile, because it is an action, not a class.
- **Recent builds** (M4-08): a 3-column grid of BuildCards (see Data), at most 6, with "View all"
  linking to the library.
- **Examples:** a wrapping row of example links: glass pills (48px tall, pill radius, the glass
  edge and Spotlight; on hover they rise 2px with `elevation.2`, still under reduced motion). Each
  has a 32px ClassMedallion, the class in `body-strong` and "Level {n} · {what it shows}" in
  `text.muted` 12px. Opening one imports it, as "Try an example" did.
- **Notice:** the info Banner "Early version" (M1 until the parser lands in M2), not dismissible.
- **Art credit:** a `caption` line in `text.muted` under the notice, shown only when class art is
  loaded (see [class-art.md](../class-art.md#credit-and-disclaimer)).

### Narrow (below 768px)

- 16px side padding, 32px top padding, 28px between sections.
- The hero title drops to 28/36.
- The ChoiceCards stack, New build first. Each card's action button becomes full width under the
  text, and the paste tip is hidden (no hardware keyboard is assumed).
- Recent builds become a list of 64px rows. Examples become full-width rows.
- The medallion stack shows the first 5 classes, so it never wraps.

## Components

ChoiceCard, ClassMedallion, Button, Banner, Kbd, BuildCard (M4-08); see
[components.md](../components.md).

## Data

| Element | Source | Format |
|---|---|---|
| Choices | static | — |
| Choice card medallions | art manifest ([class-art.md](../class-art.md)) | The classes that have a medallion in the manifest, in the class step's order; 192px files. A class without one is left out, because the art pin can lag the data pin until M4-01. Fallback (no class has one): one 48px `plus` tile, not monograms. |
| Recent builds (M4-08) | IndexedDB library | Name; ClassMedallion (ascendancy if any); "Witch · Infernalist · Level 92"; "Edited 2 hours ago" (relative, with the absolute local date and time in a tooltip). The 6 most recent. |
| Examples | `samples/index.json` (bundled CC0 fixtures) | The class's medallion, the class name and "Level {n} · example". The label comes from the fixture, Each entry has `id`, `label`, `code`, `className` and `level`; `build-fixture-data.ts` writes the last two from the fixture's character table. |
| Status bar | engine info | As in [shell.md](shell.md) |

## Interactions

- **Each ChoiceCard is one link** (`<a>`), not a card with a button inside. The button-shaped
  element in the card is presentational (`aria-hidden`), so there is one tab stop and one accessible
  name per card. New build goes to `/new/class`; Import goes to `/import`.
- **Paste to import:** when focus is not in a text field, `Ctrl V` / `⌘ V` on the Start page reads
  the clipboard paste event. If the text is detected as a build code or XML (the Import screen's
  `detectFormat`), the app navigates to `/import` with the text filled in and the format caption
  shown. It does not import on its own; Import is still one press. Anything else is ignored.
- Opening an example runs the Import flow with that code and lands in the build view.
- **Drop to import:** dragging a file over the page shows the File drop overlay; dropping a
  `.build`, `.json`, `.xml` or `.txt` file opens `/import` with it (see
  [planner-import.md](planner-import.md#entry-points)).

## States

| State | What shows |
|---|---|
| **First visit** (no library) | Choices, examples and the notice. No Recent section. |
| **Returning** (M4-08) | Recent builds above the examples, which collapse into one line: "Or open an example: Monk · Mercenary · Witch". |
| **Library loading** (M4-08) | Three BuildCard skeletons |
| **Library unavailable** (IndexedDB blocked) | Info Banner under the choices: "This browser isn't letting us save builds, so they'll be gone when you close the tab. Export the code to keep it." |
| **Examples failed to load** | The examples row is replaced by the caption "Examples couldn't be loaded." |
| **Engine starting or unavailable** | The page works. The status bar shows the engine state. Both flows handle the engine themselves. |
| **Pasted text is not a build** | Nothing happens. A paste is not an error. |
| **Class art missing or loading** | The New build card shows one `plus` tile until the medallions are ready (no half-loaded stack: the stack appears when every medallion in it has decoded, or stays a tile if any fails; classes without a medallion are left out of the stack, not shown as monograms). Example links show monogram medallions. The credit caption is hidden. |

## Copy

- Eyebrow: badge "Free", text "Source-available build planner for Path of Exile 2".
- Title: "Plan your build" ("your build" in gradient text). Lead: "Start a new character from a class, or bring in a build from
  Path of Building."
- New build card: title "New build", body "Choose a class and an ascendancy, then set a level. Three
  short steps, and you can change any of it later.", meta "Class · Ascendancy · Details", action
  "Start a new build".
- Import card: title "Import a build", body "Paste a Path of Building code or XML, or open a saved
  file or a game planner (.build) file. Builds stay in this browser.", tip "Or press Ctrl V on this page" (`⌘ V` on macOS), action
  "Import a build".
- Examples label: "Or open an example".
- Art credit: "Class art © Grinding Gear Games, from Path of Building's game files. theory-craft is
  a fan-made tool, not affiliated with or endorsed by Grinding Gear Games." and the link "About".
- Recent (M4-08): "Recent builds", "View all"; card menu "Open", "Duplicate", "Export code",
  "Delete…". The delete confirmation says "Delete Lightning Deadeye? This can't be undone." with
  the buttons **Delete** (danger) and **Cancel**. `Enter` on a card opens the build; `Shift F10` or
  the menu button opens the card menu.
- Notice: title "Early version", body "theory-craft calculates attributes, life, mana, spirit,
  energy shield, armour, evasion and resistances so far. Anything it can't read is listed under
  Diagnostics.", link "What's supported".
- `<title>`: "theory-craft · build planner for Path of Exile 2".

## Keyboard and screen readers

| Keys | Action |
|---|---|
| `Tab` | New build card → Import card → recent builds → examples → notice link |
| `Enter` on a card | Follow it |
| `Ctrl V` / `⌘ V` | Paste a build code to import it (see Interactions) |
| `n` | New build (single-key shortcut; off in text fields and when shortcuts are off) |
| `i` | Import |

- The title is the page's `h1`; each card's title is an `h2` inside the link.
- Focus is not moved on load; it starts at the top of the document.

## Playwright screenshots

| Name | Viewport | State |
|---|---|---|
| `start` | 1440×900 | First visit (fallback) |
| `start-hover-new` | 1440×900 | Pointer over New build (reduced motion: spotlight and edge light, no lift) |
| `start-focus-import` | 1440×900 | Keyboard focus on Import |
| `start-narrow` | 390×844 | First visit |
| `start-with-recent` | 1440×900 | Three seeded builds (M4-08) |

E2E: pasting a fixture code on Start lands on `/import` with the text filled and "Path of Building
code detected" shown; New build reaches `/new/class`.
