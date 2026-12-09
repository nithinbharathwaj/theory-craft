# Screen: Import (home)

Route `/`. It is the first screen anyone sees. Shipped in M1-26; the build library is added in M4-08.

## Purpose

- **User:** a player with a PoB build code or XML, or a returning user.
- **Question it answers:** "How do I get my build in?" and "Where are my saved builds?"
- **Leads to:** a successful import opens the build on the Tree tab. In M1, before the tree exists,
  it opens `/b/:id`, which shows the stats sidebar and the Diagnostics panel.

## Hierarchy

1. **The paste box** and the **Import** button. Nothing competes with them.
2. **Recent builds** from this browser.
3. Other ways in (open a file, try an example), plus the privacy note.

## Layout

### Wide and medium

```
              ┌───────────────────────────────────────────────┐
              │   PLAN YOUR BUILD                  (display-hero, 48)
              │   A build planner for Path of Exile 2.        │  text.secondary
              │                                               │
              │  ┌─────────────────────────────────────────┐  │
              │  │ Paste a Path of Building code or XML    │  │  Code area, 160px
              │  │                                         │  │
              │  └─────────────────────────────────────────┘  │
              │  [ Import build ]  Open file…   Try an example│  primary · ghost · ghost
              │  ⓘ Builds stay in this browser. Nothing is uploaded.   caption
              │                                               │
              │  RECENT BUILDS                         View all│  overline
              │  ┌──────────────┐ ┌──────────────┐ ┌───────┐  │
              │  │Lightning     │ │Infernalist   │ │ …     │  │  cards, 3 cols
              │  │Deadeye       │ │minions       │ │       │  │
              │  │Ranger · Lv 92│ │Witch · Lv 88 │ │       │  │
              │  │Edited 2h ago │ │Edited 3d ago │ │       │  │
              │  └──────────────┘ └──────────────┘ └───────┘  │
              └───────────────────────────────────────────────┘
```

- A centred column 720px wide in a `surface.raised` Panel with a chamfered header, on the vignetted
  backdrop.
- **Asset mode:** behind the panel, the `BGTree` art at 12% opacity, blurred, as atmosphere. It is
  decorative (`aria-hidden`) and leaves contrast unchanged, because the panel is opaque.
- **Fallback:** a slow-drawn procedural constellation (dots and arcs in `tree.edge`) at the same
  opacity. It is static under reduced motion.

### Narrow

One column with 16px padding. The hero drops to `display-title` (24). The buttons stack full width,
with Import first. Recent builds become a list of `compact` rows.

## Data

| Field | Source | Format |
|---|---|---|
| Pasted text | user | Detected: a PoB code (URL-safe base64 + deflate), or XML starting with `<PathOfBuilding2` |
| Recent builds | IndexedDB library (M4-08) | Name, class · ascendancy, "Lv 92", "Edited 2 hours ago" (relative, with the absolute local date and time in a tooltip), the 6 most recent |
| Example builds | bundled CC0 fixtures | 3 examples, labelled by class |

## Import flow

1. **Paste.** The format is detected on input, and the caption under the box shows "Path of Building
   code detected" or "XML detected". There is no import yet.
2. **Import** (button or `Ctrl Enter`). The button enters its loading state and the box goes read-only.
   Steps show inline under the button as a three-step list: "Decoding" → "Reading build" →
   "Calculating", each with a check when done.
3. **Success.**
   - The app navigates to `/b/:id/tree` (or `/b/:id` in M1), and the build is saved to the library.
   - A toast says "Imported Lightning Deadeye".
   - If there are warnings, the toast says "Imported with 3 warnings" with the action **View**.
4. **Failure.** The box stays filled and focus moves to an error banner above it, with the exact
   problem and the next step (see Copy).

## States

| State | What shows |
|---|---|
| **Engine loading** (first visit) | Paste works. The Import button shows "Import build" with a loading spinner and the tooltip "Loading the calculation engine…". Clicking queues the import, which then runs automatically. |
| **Empty** (no recent builds) | The Recent section is replaced by a one-line hint: "Your imported builds will appear here." The "Try an example" button is promoted to secondary. |
| **Error** | A banner with a specific message (see Copy), plus the action **Copy error details** for bug reports. |
| **Partial engine support** | Import succeeds. The warning toast is shown, and the build opens with diagnostics populated. Import never fails just because a mechanic is unsupported. |
| **Assets missing** | The background is the fallback constellation. There is no message here. |
| **Limited import support** (M1 until the parser lands in M2) | An info Banner sits under the action row, always visible and not dismissible. Title: "Early version". Body: "theory-craft calculates attributes, life, mana, spirit, energy shield, armour, evasion and resistances so far, and it only understands some modifiers. Anything it can't read is listed under Diagnostics, and it is never silently ignored." Link: "What's supported" (coverage). After import, the same notice is shown as an info Tag "Limited support" in the sidebar header. |
| **Library unavailable** (IndexedDB blocked, for example in private mode) | Info banner: "This browser isn't letting us save builds, so they'll be gone when you close the tab. Export the code to keep it." Import still works. |
| **Loading** (library) | Three card skeletons |

## Copy

- Hero: "Plan your build". Subtitle: "A build planner for Path of Exile 2."
- Code area label (visible, above the box): "Build code or XML". Placeholder: "Paste a Path of
  Building code or XML".
- Buttons: "Import build", "Open file…", "Try an example".
- Privacy note: "Builds stay in this browser. Nothing is uploaded."
- Errors:
  - Empty input: "Paste a build code or XML first."
  - Not decodable: "This doesn't look like a Path of Building code. Check that you copied the whole
    code."
  - A PoE1 build: "This is a Path of Exile 1 build. theory-craft only supports Path of Exile 2."
  - Wrong tree version: "This build uses passive tree {v}. Only {supported} is supported. Open it in
    Path of Building and convert the tree, then export again."
  - Too large (over 2 MB): "This build is too large to import (over 2 MB)."
  - Engine error: "The build was read, but the calculation failed. It has been saved; you can try
    again or report the problem." Actions: **Try again**, **Copy error details**.
- Recent builds: "Recent builds", "View all", card menu "Open", "Duplicate", "Export code", "Delete…".
  The delete confirmation says "Delete Lightning Deadeye? This can't be undone." with the buttons
  **Delete** (danger) and **Cancel**.

## Keyboard

| Keys | Action |
|---|---|
| `Tab` | Code area → Import → Open file → Try an example → recent cards |
| `Ctrl Enter` / `⌘ Enter` (in the code area) | Import |
| `Ctrl O` / `⌘ O` | Open file |
| `Enter` on a card | Open build; `Shift F10` or the menu button opens the card menu |

The code area gets focus on load when there are no recent builds. Otherwise focus stays at the top of
the document; we don't steal focus from screen readers.

## Playwright screenshots

| Name | Viewport | State |
|---|---|---|
| `import-empty` | 1440×900 | First visit, no library (both suites) |
| `import-with-recent` | 1440×900 | 3 seeded builds |
| `import-detected` | 1440×900 | Fixture code pasted, "code detected" caption |
| `import-progress` | 1440×900 | Paused at "Reading build" (engine stubbed to hold) |
| `import-error-poe1` | 1440×900 | PoE1 code pasted → banner |
| `import-error-tree` | 1440×900 | Old tree version → banner |
| `import-narrow` | 390×844 | Empty and with recent |
| `import-no-storage` | 1440×900 | IndexedDB blocked → info banner |
| `import-m1-notice` | 1440×900 | M1 build with the "Early version" notice (M1 acceptance baseline, fallback) |

E2E (M1-26): pasting each code in the `M1-23-smoke` fixture set gives sidebar values equal to the goldens. On the
deployed site (M1-27), a custom-mod fixture matches its golden, and an unsupported line produces an
`unparsed-mod` diagnostic while the limited-support notice is visible.
