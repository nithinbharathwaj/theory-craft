# Screen: Import

Route `/import`. Shipped in M1-26 as the home screen at `/`; in the 2.0 refresh home becomes the
[Start](start.md) screen, which links here, and recent builds move there.

## Purpose

- **User:** a player with a PoB build code or XML.
- **Question it answers:** "How do I get my build in?"
- **Leads to:** a successful import opens the build on the Tree tab. In M1, before the tree exists,
  it opens `/b/:id`, the [build overview](build-overview.md).

## Hierarchy

1. **The paste box** and the **Import build** button. Nothing competes with them.
2. Other ways in: open a file, try an example.
3. The privacy note and the early-version notice.

## Layout

### Wide and medium

```
              ← Start                                        link, body-strong
              Import a build                                 title-screen (28/36)
              Paste a Path of Building code or XML, or open a planner file. …     lead
              ┌───────────────────────────────────────────────┐
              │ Build code or XML                             │  label, body-strong
              │ ┌───────────────────────────────────────────┐ │
              │ │ Paste a Path of Building code or XML      │ │  Code area, 200px
              │ │                                           │ │
              │ └───────────────────────────────────────────┘ │
              │ Path of Building code detected   1,204 chars  │  caption row
              │ [ Import build ]  Open file…   Try an example ▾│  primary lg · ghost · ghost
              └───────────────────────────────────────────────┘
              (i) Early version. theory-craft calculates …    │  Banner
```

- A centred column 720px wide, with 40px top padding, over the aurora Backdrop (2.1).
- The form sits in a glass Panel (2.1: `effect.glass.panel`, the gradient edge, 16px radius, 24px
  padding) with no header: the screen title above it names it. The early-version Banner sits under the Panel, 20px
  below.
- The code area is 200px tall, resizable vertically. Import build is `primary` `lg`; Open file and
  Try an example are `ghost` `lg`.
- 1.x's game-art atmosphere behind the panel is dropped: every screen shares the aurora
  Backdrop in both asset and fallback modes, so these screens look the same with or without the
  art package.
- **2.1 states:** the code area's focus adds the focus halo and a soft ember glow; while a file
  is dragged over it, its border is dashed `border.accent` on an opaque `accent.subtle` fill.
  During an import, the three progress steps show a gradient-filled check badge as each one
  finishes; "Try an example" opens a float-glass Menu of the examples with medallions.

### Narrow

One column with 16px padding. The title drops to 22/28. The buttons stack full width, with Import
first. The Panel loses its border and padding (the form sits directly on the page).

## Data

| Field | Source | Format |
|---|---|---|
| Pasted text | user, or carried over from a paste on Start | Detected: a PoB code (URL-safe base64 + deflate), XML starting with `<PathOfBuilding2`, or planner JSON ([planner-import.md](planner-import.md#entry-points)) |
| Example builds | bundled CC0 fixtures | 3 examples, labelled by class and level |

## Import flow

A GGG planner file (a `.build` or `.json` file, or text that sniffs as planner JSON; opened,
dropped or pasted) takes its own flow, with a review step before the build is created: see
[planner-import.md](planner-import.md).

1. **Paste.** The format is detected on input, and the caption under the box shows "Path of Building
   code detected", "XML detected" or "Planner file (.build) detected" (the text sniffs as planner
   JSON by the rule in [planner-import.md](planner-import.md#entry-points)). There is no import yet.
2. **Import** (button or `Ctrl Enter`). The button enters its loading state and the box goes read-only.
   Steps show inline under the button as a three-step list: "Decoding" → "Reading build" →
   "Calculating". Until the engine is ready the list shows only "Loading engine". The steps carry
   no checks while the list is `aria-busy`; all three are checked together on success. A failure
   removes the list. Per-stage progress waits on engine progress events.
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
| **Arrived with text** (pasted on Start) | The code area is filled and the detected-format caption shows. Focus is on Import build, so `Enter` imports. |
| **File too large** | A dropped or opened file over 16 MiB is refused before it is read, with the "too large" copy ("over 16 MB"). |
| **Error** | A banner with a specific message (see Copy), plus the action **Copy error details** for bug reports. |
| **Partial engine support** | Import succeeds. The warning toast is shown, and the build opens with diagnostics populated. Import never fails just because a mechanic is unsupported. |
| **Assets missing** | The background is the fallback constellation. There is no message here. |
| **Limited import support** (M1 until the parser lands in M2) | An info Banner sits under the action row, always visible and not dismissible. Title: "Early version". Body: "theory-craft calculates attributes, life, mana, spirit, energy shield, armour, evasion and resistances so far, and it only understands some modifiers. Anything it can't read is listed under Diagnostics, and it is never silently ignored." Link: "What's supported" (coverage). After import, the same notice is shown as an info Tag "Limited support" in the sidebar header. |
| **Library unavailable** (IndexedDB blocked, for example in private mode) | Info banner: "This browser isn't letting us save builds, so they'll be gone when you close the tab. Export the code to keep it." Import still works. |

## Copy

- Title: "Import a build". Lead: "Paste a Path of Building code or XML, or open a planner file.
  Builds stay in this browser." Content link: "Start".
- Code area label (visible, above the box): "Build code or XML". Placeholder: "Paste a Path of
  Building code or XML".
- Buttons: "Import build", "Open file…", "Try an example".
- Privacy note: "Builds stay in this browser. Nothing is uploaded."
- Errors:
  - Empty input: "Paste a build code or XML first."
  - Not decodable: "This doesn't look like a Path of Building code. Check that you copied the whole
    code."
  - A PoE1 build: "This is a Path of Exile 1 build. theory-craft only supports Path of Exile 2."
  - Wrong tree version. `{supported}` is the tree of the loaded game data (the engine's tree
    version), never a fixed value; without it, the clause naming it is left out.
    - Active tree older than `{supported}`: "This build uses passive tree {v}, and theory-craft
      currently supports passive tree {supported}. Open it in the current Path of Building, convert
      the tree, then export it again."
    - Active tree newer than `{supported}`: "This build uses passive tree {v}, and theory-craft
      currently supports passive tree {supported}. Support for passive tree {v} is coming."
    - Tree version the build reader refuses (the version is not reported): "This build uses a
      passive tree version theory-craft doesn't support; it currently supports passive tree
      {supported}. If the build is older, open it in the current Path of Building, convert the
      tree, then export it again. If it's newer, support is coming."
    - Another (inactive) tree spec on an unsupported version: "Another passive tree in this build
      uses a tree version theory-craft doesn't support; it currently supports passive tree
      {supported}. Open the build in the current Path of Building, convert or delete that tree, then
      export it again."
  - Too large: "This build is too large to import (over {limit})." `{limit}` is rendered from the
    fault's `max`: 2 MB for a pasted code (`MAX_CODE_BYTES`, `CodeTooLarge`), 16 MB for XML or an
    opened file (`MAX_XML_BYTES`, `XmlTooLarge`).
  - Engine error: "The build was read, but the calculation failed. It has been saved; you can try
    again or report the problem." Actions: **Try again**, **Copy error details**.
- Recent builds and their card menu are specified on [Start](start.md).

## Keyboard

| Keys | Action |
|---|---|
| `Tab` | "Start" link → code area → Import → Open file → Try an example → notice link |
| `Ctrl Enter` / `⌘ Enter` (in the code area) | Import |
| `Ctrl O` / `⌘ O` | Open file |

The code area gets focus on load: arriving here is a request to paste. When the text was carried
over from Start, focus goes to Import build instead.

## Playwright screenshots

| Name | Viewport | State |
|---|---|---|
| `import-empty` | 1440×900 | Empty box (both suites) |
| `import-detected` | 1440×900 | Fixture code pasted, "code detected" caption |
| `import-progress` | 1440×900 | Paused at "Reading build" (engine stubbed to hold) |
| `import-error-poe1` | 1440×900 | PoE1 code pasted → banner |
| `import-error-tree` | 1440×900 | Old tree version → banner |
| `import-narrow` | 390×844 | Empty box |
| `import-no-storage` | 1440×900 | IndexedDB blocked → info banner |
| `import-m1-notice` | 1440×900 | M1 build with the "Early version" notice (M1 acceptance baseline, fallback) |

E2E (M1-26): pasting each code in the `M1-23-smoke` fixture set gives sidebar values equal to the goldens. On the
deployed site (M1-27), a custom-mod fixture matches its golden, and an unsupported line produces an
`unparsed-mod` diagnostic while the limited-support notice is visible.
