# Screen: Planner file import

Importing a GGG BuildPlanner `.build` file (design note
[0037](../../notes/0037-ggg-build-planner-files.md), task I4 `m7-05e-planner-import-web`). There
are two parts: picking the file, which reuses the [Import](import.md) screen, and a new review step
at `/import/planner`, where the player checks what came in and sets the character level before
the build is created.

Everything here is limited to what the engine's import gives (`tc_build::planner::{draft,
Draft::finish, PlannerImport, Warnings}`, wired by `tc_wasm::import_planner`). Anything else is
marked **Later**.

## Purpose

- **User:** a player with a `.build` file. They got it from the game's `BuildPlanner` folder, from
  poe.ninja, or from a friend. Most of them have no Path of Building code.
- **Question it answers:** "Did my planner build come in, and what didn't?"
- **Leads to:** **Open build**, which creates the build and opens it at `/b/:id`. A player who
  doesn't like what they see can choose another file instead.
- **Why the review step exists:** a planner file always loses something (items, gem levels,
  levelling stages, character level; note 0037 §6), and it often has passives or gems this tree
  doesn't know. Those warnings can't be shown later: the build is saved as PoB XML, and
  recalculating it can't find the unknown ids again. The step is also where the character level is
  set (note 0037 §10 Q2). The level defaults to 1, so a player who only presses Enter gets
  PoB's result.

## Entry points

| Where | What the player does | What happens |
|---|---|---|
| Import screen, **Open file…** | Picks a `.build` or `.json` file, or a `.xml` / `.txt` file that sniffs as planner JSON | The planner flow starts at once (see Flow). The code area isn't filled: the file isn't text to edit. |
| Import screen, drag and drop | Drops such a file anywhere on the Import panel (currently only on the code area) | Same as Open file. |
| Import screen, paste | Pastes text that sniffs as planner JSON (rule 2 below) into the code area | The caption shows the planner caption ([import.md](import.md#import-flow)), and **Import build** runs the planner flow with the text's UTF-8 bytes. |
| Start page, drag and drop | Drops a `.build`, `.json`, `.xml` or `.txt` file anywhere on the page | The page drop overlay (see Layout) shows while dragging. On drop, the app goes to `/import` with the file. A planner file starts the flow at once; an XML or code file has its text filled in, as a paste on Start does. Routing is the rule below. |
| Start page, Import card | Follows the card | `/import`, as today. The card copy now mentions planner files (see Copy). |
| Command palette | Runs **Import planner file…** (group Commands, context ".build") | The OS file picker opens straight from the palette's Enter or click, so the picker still has the user activation. The input lives in `PaletteButton`, not in the palette, which unmounts. Picking a file goes to `/import` with it and starts the flow. Cancelling does nothing, and focus goes back where it was before the palette opened. |
| Keyboard `Ctrl O` / `⌘ O` on Import | Opens the picker | As Open file (the existing shortcut). |

**How a file is routed** (one function, `fileKind(file, firstBytes)`, in `features/import`):

1. A name ending in `.build` or `.json` (any case) is a planner file.
2. A name ending in `.xml` or `.txt` is sniffed: the first byte that isn't a BOM, whitespace, or
   part of a `//` or `/* */` comment decides. `{` or `[` means planner (dkjson reads both roots,
   note 0037 §2.1), `<` means XML, and anything else is a code. XML and code text is read into
   the code area.
3. Any other extension is refused with the "wrong type" error. Today such a drop is ignored, and
   nothing at all happens.

**Paste uses the same sniff** (rule 2) on the pasted text, in `detectFormat`.

The picker's `accept` becomes `.build,.json,.xml,.txt,application/json,text/plain,application/xml`.
iOS maps extensions to file types, and `.build` has none. If the iOS check finds that `.build`
files are greyed out, drop `accept` under `(pointer: coarse)` and rely on routing. **Manual
check, not covered by e2e.**

## Flow

```
pick / drop / paste  →  size check  →  read bytes  →  engine.importPlanner(bytes)
      (Import)          (no read)      (Uint8Array)    draft → import_tree → finish
                                                              │
                     error banner on Import  ◄── fault ───────┤
                                                              ▼
                              /import/planner  (review: name, level, warnings)
                                                              │ Open build
                                                              ▼
                        plannerXml(result, name, level)  →  importBuild({format:"xml"})
                                                              │
                     error banner on review  ◄── fail ────────┤
                                                              ▼
                                         /b/:id  +  toast "Imported {name}"
```

1. **Size check.** A file over `MAX_PLANNER_BYTES` (16 MiB, equal to `Limits::max_planner_bytes`)
   is refused before it is read. An empty file (0 bytes) is refused too.
2. **Read.** `file.arrayBuffer()`. The file is passed as bytes, not as `file.text()`: the engine
   handles the BOM and invalid UTF-8 itself, and the `replaced_invalid_utf8` warning only means
   something when the bytes arrive untouched.
3. **Engine.** `Engine.importPlanner(bytes)` runs the native `tc_wasm::import_planner` in the
   worker: decode, draft, `import_tree` (one rebuild pass), `finish`. There is no user choice
   between draft and finish (see Later), so it is one call. The Import screen shows its step list
   while it runs: "Reading file" → "Matching passives and gems". The steps are checked together
   when the call returns, as in the Import flow, because there are no progress events.
4. **Review.** The app navigates to `/import/planner` with `{ fileName, result }` in router
   history state. The state is JSON and survives a reload of the tab. A deep link or a new tab
   has no state, so the route redirects to `/import` without a message.
5. **Open build.** TS writes the build XML with `lib/planner/plannerXml.ts`, using the result and
   the chosen name and level. `importBuild({ format: "xml", text })` then calculates and saves it.
6. **Success.** The app navigates to `/b/:id`. A success toast says "Imported {name}". The review
   already listed the warnings, so the toast has no "View" action.

## Hierarchy (review step)

1. **The verdict:** the build's identity (medallion, name, class and ascendancy) and one sentence
   saying whether everything matched.
2. **What needs a look:** one row per kind of warning, each collapsed to a single line with a
   count.
3. **What came in:** passives, skill groups and notes, as counts.
4. **The one choice:** build name and character level, then **Open build**.
5. Below the panel: the fixed list of what planner files never carry.

There is no chart. These are a few small counts, and a labelled list reads faster than tiles or
bars. Status colour appears only on icons, and every icon comes with a word.

## Layout

### Import screen changes (wide and narrow)

- The lead and the planner caption are in [import.md](import.md#copy) (Copy and Import flow);
  they are not restated here. The caption shows when pasted text sniffs as planner JSON.
- While the planner call runs, the step list under the buttons reads "Reading file", "Matching
  passives and gems". The rest follows [import.md](import.md): the button is busy, the box is
  read-only, and the list is `aria-busy`.
- **Panel drop target:** the whole glass Panel accepts a file, not only the code area. While
  dragging, the code area shows its existing dashed `border.accent` and the text "Drop to
  import".

### Start page drop overlay (new; see components.md, File drop overlay)

```
┌──────────────────────────────────────────────────────────────┐
│ ┌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌┐ │
│ ╎                      [file-up 24]                         ╎ │  dashed border.accent 2px
│ ╎            Drop a .build, .json, .xml or .txt file       ╎ │  title-small, text.primary
│ ╎         It opens on the Import screen. Nothing is uploaded.╎ │  dense, text.secondary
│ └╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌┘ │
└──────────────────────────────────────────────────────────────┘
```

- The overlay is fixed over `main`, inset 16px, at `zIndex.popover`, with an opaque
  `accent.subtle` fill (opaque because its text pairs are checked on opaque colours, as for
  Banner), `radius.lg` and a 2px dashed `border.accent`.
- It appears only while a drag carrying `Files` is over the window. It fades in over
  `duration.fast` (no motion under reduced motion).
- It is `aria-hidden`: a drag can't be done from the keyboard, and the picker is the accessible
  path. Forced colours: a `Highlight` dashed border on `Canvas`.

### Review: wide and medium (768px and up)

```
              ← Choose another file                               link, body-strong
              Check the import                                    title-screen (28/36), h1
              From “Lightning Monk [0.4].build”                   lead, text.secondary
              ┌────────────────────────────────────────────────────┐
              │ (med 64)  Lightning Monk                           │ title-panel
              │           Monk · Invoker                           │ text.secondary
              │           Most of the file was matched. 2 things   │ body, verdict
              │           to check.                                │
              │ ── Needs a look ───────────────────────── label ── │
              │ ▸ ⚠ 2 passives aren't connected              Show  │ disclosure rows,
              │ ▸ ⚠ 1 gem isn't recognised                   Show  │ inset wells
              │ ▸ ⓘ The class was guessed from the passives        │
              │ ── What came in ──────────────────────────────────  │
              │   ✓ 118 passives allocated                          │
              │ ▸ ✓ 6 skill groups, 27 gems                  Show  │
              │   ✓ 12 passive notes                                │
              │ ── Details ───────────────────────────────────────  │
              │ Build name  [Lightning Monk_____________________]  │ Input lg
              │ Character level [−][  1 ][+]  (1) (50) (90) (100)  │ Number lg + Chips
              │ Planner files don't include a level.               │ hint
              │ [ Open build ]   Choose another file               │ primary lg · ghost lg
              └────────────────────────────────────────────────────┘
              (i) Not in planner files                             Banner info
                  Items, gem levels and quality, levelling stages…
```

- Same page frame as Import: a centred 720px column, 40px top padding, the aurora Backdrop, and
  the form in a glass Panel (16px radius, 24px padding, no header). The SessionOnlyBanner sits
  above the Panel when storage is session-only.
- **Identity block:** a 64px ClassMedallion (`md`; the ascendancy if there is one, otherwise the
  class), 16px gap, then the build name in `title-panel`. The build name is not a game thing, so
  it isn't set in Cinzel. Under it, "{Class} · {Ascendancy}" in `text.secondary` ("{Class} · No
  ascendancy" without one), then the verdict in `body`. The verdict keeps a leading 16px icon:
  `check` in `status.positive`, `triangle-alert` in `status.warning`, or `circle-alert` in
  `status.negative` when nothing matched.
- **Section labels** ("Needs a look", "What came in", "Details") use the `label` role in
  `text.muted`, with 24px above them and 8px below.
- **Rows** sit in a Panel `inset` well (`surface.sunken`, 1px `border.subtle`, `radius.sm`), with
  rows divided by 1px `border.subtle`. Each row is 44px, with 12px side padding: a 16px status
  icon, the sentence in `body`, and, if the row has detail, a trailing ghost `sm` button "Show
  {n}" / "Hide". The whole row is the disclosure button (`aria-expanded`, `aria-controls`), and
  the chevron rotates 90° (it jumps under reduced motion).
- **Expanded detail:** a list under the row, 12px left inset, at most 50 items, then a ghost `sm`
  button "Show all {n}". Item formats are under Data.
- **Details:** the Build name Input `lg` and the Character level Number input `lg` with quick-pick
  Chips "1", "50", "90" and "100", exactly as in New build step 3
  ([new-build.md](new-build.md#step-3-name-and-level)), with the same validation and messages.
- **Actions:** **Open build** (`primary` `lg`) and **Choose another file** (`ghost` `lg`; it goes
  back to `/import`). While Open build runs, the step list "Writing build" → "Calculating" appears
  under the actions, as on Import.
- **Not in planner files:** an info Banner under the Panel, 20px below it, not dismissible.

### Review: narrow (below 768px)

```
┌───────────────────────────────┐
│ ← Choose another file         │
│ Check the import              │ 22/28
│ From “Lightning Monk….build”  │
│ (med 40) Lightning Monk       │
│          Monk · Invoker       │
│ ⚠ Most of the file was        │
│   matched. 2 things to check. │
│ Needs a look                  │
│ ▸ ⚠ 2 passives aren't         │ rows wrap; min 44px
│     connected to the class…   │
│ ▸ ⚠ 1 gem isn't recognised    │
│ What came in                  │
│   ✓ 118 passives allocated    │
│ Details                       │
│ Build name                    │
│ [Lightning Monk_____________] │ full width
│ Character level               │
│ [−][ 1 ][+]                   │
│ (1) (50) (90) (100)           │ chips wrap under the field
│ [        Open build         ] │ full width
│ [   Choose another file     ] │
│ (i) Not in planner files …    │
└───────────────────────────────┘
```

- One column with 16px padding. The title drops to 22/28. The Panel loses its border and padding,
  as on Import.
- The medallion drops to 40px (`sm`), and the verdict moves under the identity at full width.
- Row sentences wrap instead of truncating. The "Show {n}" text is hidden, and the chevron plus
  the row's own text name the button. Rows stay at least 44px tall (coarse pointer).
- The buttons stack full width, with Open build first. Toasts clear the bottom as everywhere else.
- Drag and drop isn't offered on touch. Open file is the path, and the Start overlay never shows.

## Data

`Engine.importPlanner(bytes: Uint8Array): Promise<PlannerImportResult>`. The worker parses the
`planner-import.v1` JSON with a zod schema in `engine/contract.ts`. The fields the screen uses are
below. Fields marked **I4 adds** are needed beyond note 0037 §4. They come from data the
composition root already holds (`Draft`, `ImportedTree`, `GameData`), so no engine change is
needed.

| Field | Source | Shown as |
|---|---|---|
| `name` | `PlannerImport.name` | Build name default: trimmed, control characters removed, cut to 80 characters. If it is null or empty, the file name without a `.build`, `.json`, `.xml` or `.txt` extension and without a trailing ` [x.y]` (PoB's tree suffix). If that is empty too, or the JSON was pasted (no file name), "Imported build". |
| `class`, `ascendancy` | `PlannerImport.spec` | Class and ascendancy names come from `engine.classes()` by id. The medallion comes from the art manifest. |
| `file_passives` (**I4 adds**) | `draft.spec().nodes.len()` before `finish` | The known passives in the file (first occurrences). "Allocated" = `file_passives − disconnected.length`. |
| `nodes`, `weapon_sets`, `attribute_overrides`, `variant_overrides`, `notes` | `PlannerImport.spec`, `.notes` | Not listed. Written into XML (note 0037 §4). Notes: "{n} passive notes" = `notes` size. |
| `groups[].gems[]` (`name_spec`, `level`, `quality`) | `PlannerImport.groups` | "{groups} skill groups, {gems} gems". Detail: one line per group, "{active name_spec} · {k} supports" ("· no supports"). Levels aren't shown: they are all the natural maximum (see the Banner). |
| `warnings.unknown_passives[]` | `Warnings::unknown_passives` | Detail: one item per distinct text in file order, "`{id}`" in `code`, with "×{n}" after repeats. `"nil"` shows as "An entry with no id", and `"table"` shows as "An entry whose id isn't text". |
| `warnings.unknown_gems[]` | `Warnings::unknown_gems` | As above. Long `Metadata/Items/Gems/…` ids wrap anywhere (`overflow-wrap: anywhere`) and are never truncated, because the player has to match them against the file. |
| `warnings.ascendancy` | `Warnings::ascendancy` (`missing`, `unknown`, `null`) | The class-guess row (see Copy). |
| `warnings.disconnected[]` (**I4 adds** `name`, `kind`, `string_id` per id) | `Warnings::disconnected` and `GameData::node` | Detail in file order: the node name in `body`, a Tag with the kind ("Small", "Notable", "Keystone", "Attribute", "Ascendancy", "Jewel socket"; `class_start`, `ascendancy_start` and `image_only` get no Tag), and the `string_id` in `code` `text.muted`. A node with no name shows "Passive {id}". A node whose note was kept also gets the caption "Note kept". |
| `warnings.replaced_invalid_utf8` | `Warnings::replaced_invalid_utf8` | Info row, no detail. |
| `warnings.unsupported[]` (**I4 adds**) | `ImportedTree::unsupported()` | Warning row. Detail: each id's message from `MECHANIC_MESSAGES` (for example `tree.allocate_from_radius`), so the copy matches Diagnostics. |
| `fileName` | the `File`; `null` for pasted text | Lead "From “{fileName}”", or "From pasted text". Names over 48 characters are cut in the middle, keeping the extension (`Lightning Mo….build`), with the full name in `title` and the accessible name. |

**Counts** use `toLocaleString("en-US")` with singular and plural forms. No times, sizes or
hashes are shown on the review, apart from the size limit in error copy. Unknown passive and gem
rows count distinct ids; "×{n}" in the detail carries the repeats.

**Library record.** Today an imported build has no name and is labelled "Imported from a build
code". I4 extends the import record additively, so older records still parse: an optional `name`
(the chosen build name) and `from: "planner"` (a missing value means a code or XML). With them,
BuildCard and the build overview show the name, and BuildCard's meta reads "Imported from a
planner file". Showing the class, ascendancy and level chips on imported builds is **Later**.

**Drill-down:** none in I4. Opening a disconnected node on the tree is **Later**, once the Tree
screen can focus a node from outside.

## States

### Picking and reading (Import screen)

Every failure shows the Import screen's error banner (`role="alert"`, focused, **Copy error
details**). The code area stays as it was, and nothing is navigated.

| State | Trigger | What shows |
|---|---|---|
| Engine loading | First visit | As on Import: the import is queued and runs when the engine is ready. The step list shows "Loading engine". |
| Reading | `importPlanner` in flight | Button busy, steps "Reading file" → "Matching passives and gems" (`aria-busy`). Open file, the drop target and the examples are disabled. |
| File too large | `file.size > MAX_PLANNER_BYTES` (no read), or `PlannerFault::TooLarge` | Copy: too large |
| Empty file | `file.size === 0` | Copy: empty |
| Can't read file | `arrayBuffer()` rejects (the file moved or permission was revoked) | Copy: unreadable |
| Wrong file type | A dropped or picked file with another extension (routing rule 3) | Copy: wrong type |
| Malformed JSON | `PlannerFault::NotJson` | Copy: not JSON |
| Not a build | `PlannerFault::NotABuild` (the root is a string, number, boolean or null) | Copy: not a build |
| A string too long | `PlannerFault::TextTooLarge { max }` | Copy: text too large |
| Too complex | `TooDeep`, `TooManyEntries`, `BuildError::BudgetExceeded`, `OutOfMemory`, and `CalcError::BudgetExceeded` from `import_tree` | Copy: too complex |
| Weapon set refused | `PlannerFault::WeaponSet` | Copy: weapon set |
| Tree or data problem | `UnsupportedTreeVersion` (from the data, not the file), `CalcError::InvalidBuild` from `import_tree` | Copy: couldn't match |
| Any other fault | A `PlannerFault`, `BuildError` or `CalcError` kind not listed here (`PlannerFault` is `#[non_exhaustive]`; the zod schema keeps an `Other` fallback) | Copy: couldn't match |
| Worker failure | timeout, crash, invalid response | The existing `describeImportFailure` worker copy |
| Unsupported version | Not applicable | Planner format version 1 has no version field, so nothing can be refused for its version. Unknown keys are ignored, as in PoB. If GGG adds a version field, refusing newer versions is **Later**. |

### Review (`/import/planner`)

| State | What shows |
|---|---|
| **Clean** | Verdict with a check: "Everything in the file was matched." No "Needs a look" section. |
| **Partial: unknown passives** | Warning row "{n} passives aren't in this passive tree", with detail. |
| **Partial: unknown gems** | Warning row "{n} gems aren't recognised", with detail. A skill whose active gem is unknown drops its whole group, so the gem row adds the caption "A skill whose main gem isn't recognised is left out with its supports." |
| **Unknown ascendancy** | Warning row "The file's ascendancy isn't one theory-craft knows, so the class was guessed from the passives: {Class}." No detail. Without an ascendancy, the ascendancy's passives can't connect, so they appear in the disconnected row. |
| **Missing ascendancy** | Info row "The file doesn't name an ascendancy, so the class was guessed from the passives: {Class}." |
| **Disconnected** | Warning row "{n} passives aren't connected to the class start, so they weren't allocated", with the node list. If any of them have notes, the caption "Their notes are kept." |
| **Tree rules not modelled** (`unsupported` non-empty) | Warning row "Some passives use tree rules theory-craft doesn't model yet, so which passives stay allocated may differ from Path of Building", with the messages. |
| **Invalid UTF-8** | Info row "Some text in the file wasn't valid UTF-8. Unreadable characters were replaced with �." |
| **Nothing matched** (0 passives allocated from the file, 0 groups) | The verdict, with `circle-alert`: "Nothing in this file was recognised." Open build stays enabled (PoB also creates the empty spec), but it becomes `secondary`, and **Choose another file** becomes the primary and takes focus after the h1. |
| **Opening** | Open build busy, fields read-only, steps "Writing build" → "Calculating". |
| **Validation error** | The New build messages, shown on Open build ("Enter a whole number from 1 to 100.", "Use 80 characters or fewer."). Focus goes to the first invalid field. |
| **Open failed** | An error banner at the top of the Panel, focused, with the `describeImportFailure` calc copy and the actions **Try again** and **Copy error details**. Name and level are kept. |
| **No state** (deep link or new tab) | Redirect to `/import`, without a message. |
| **Library unavailable** | SessionOnlyBanner above the Panel. Open build still works. |
| **Class art missing** | Monogram medallion. No message. |
| **Engine restarted** | If the worker restarted between the steps, the result is plain JSON and still valid. Open build simply runs the calculation again. |
| Permission denied | Not applicable: there are no accounts. |
| AI surfaces | None on this screen. |

The verdict is worded by the most severe row present: nothing matched, then any warning row, then
info rows only. Info rows only still read "Everything in the file was matched.", with the
caption "See 1 item under Needs a look." / "See {n} items under Needs a look." under it.
"{n} things to check" counts warning rows, not ids or info rows: the warnings mockup has two
warning rows and one info row, so it reads "2 things to check".

## Copy

### Entry points

- Import lead and code area caption: see [import.md](import.md#copy).
- Start Import card body: "Paste a Path of Building code or XML, or open a saved file or a game
  planner (.build) file. Builds stay in this browser."
- Start drop overlay: title "Drop a .build, .json, .xml or .txt file", body "It opens on the Import
  screen. Nothing is uploaded."
- Palette command: "Import planner file…", context ".build".
- Steps: "Reading file", "Matching passives and gems"; on review: "Writing build", "Calculating".

### Errors (Import screen banner titles)

`{limit}` is the fault's `max`, written in MB rounded to a whole number, or in KB below 1 MiB.
Tests use small limits, and a 4-byte limit must not read "0 MB".

| Case | Copy |
|---|---|
| Too large | "This file is too large to import (over {limit})." |
| Empty | "This file is empty. Choose a .build file from the game's BuildPlanner folder." |
| Unreadable | "The file couldn't be read. Choose it again." |
| Wrong type | "theory-craft opens .build, .json, .xml and .txt files." |
| Not JSON | "This file isn't valid JSON, so it can't be read as a planner file. Export it again from the planner you used." |
| Not a build | "This file is JSON, but it doesn't hold a build. Choose a .build file from the game's BuildPlanner folder." |
| Text too large | "A name, note or id in this file is longer than {limit}, so it can't be imported." |
| Too complex | "This planner file is too large or complex to import." |
| Weapon set | "A passive in this file uses a weapon set other than 0 to 3, which theory-craft doesn't support. Change it in the planner you used, then export the file again." |
| Couldn't match (also any other fault) | "The file was read, but it couldn't be matched to the passive tree. Reload the page and try again, or report the problem." |

No error message repeats input text: the engine's errors carry none (note 0037 §7), and the file
name isn't put in the banner either.

### Review

- `<title>`: "Check the import · theory-craft". h1: "Check the import". Lead: "From “{fileName}”", or "From pasted text".
  Back link: "Choose another file".
- Verdict: "Everything in the file was matched." / "Most of the file was matched. {n} thing to
  check." / "Most of the file was matched. {n} things to check." / "Nothing in this file was
  recognised."
- Section labels: "Needs a look", "What came in", "Details".
- Came in: "{n} passive allocated" / "{n} passives allocated"; "{g} skill group, {m} gems" (each
  noun singular or plural as counted); "{n} passive note" / "{n} passive notes". A zero count is
  shown, not hidden: "0 skill groups".
- Warning rows: as in States. Disclosure button: "Show {n}" / "Hide"; in long lists, "Show all
  {n}".
- Detail placeholders: "An entry with no id", "An entry whose id isn't text".
- Level hint (replacing New build's): "Planner files don't include a level. Path of Building uses
  1."
- Buttons: "Open build", "Choose another file", and on failure "Try again" and "Copy error details".
- Banner "Not in planner files", body: "Items, gem levels and quality, levelling stages, and the
  author and description aren't imported. Gems are set to their highest natural level with 0%
  quality, and only the final levelling stage is kept. Attribute passives use Strength unless a
  note's colour picks another attribute, as in Path of Building."
- Success toast: "Imported {name}".

## Keyboard and screen readers

| Keys | Action |
|---|---|
| `Tab` (review) | "Choose another file" link → disclosure rows in order → Build name → Level → stepper − / + → level Chips → Open build → Choose another file |
| `Enter` / `Space` on a row | Expand or collapse it |
| `Ctrl Enter` / `⌘ Enter` | Open build, from anywhere on the review |
| `Ctrl O` / `⌘ O` (Import) | Open file (now also takes `.build`) |

- `Ctrl Enter` / `⌘ Enter` and `Ctrl O` / `⌘ O` do nothing while a dialog or the command palette
  is open, when the key was already handled, or on key repeat.
- On arriving at the review, focus moves to the h1, as on every route change (shell). The verdict
  follows the identity in reading order, so it is read next. When nothing matched, the next Tab
  stop after the h1 is Choose another file.
- The identity block is a `<section aria-labelledby>` on the build name, and the verdict is a
  plain `<p>`. It is not a live region: it doesn't change once the page loads.
- Each warning row is a `<button aria-expanded aria-controls>` inside a `<li>`. The status icon
  is `aria-hidden`, and a visually hidden word ("Warning:", "Note:", "Done:") comes before the
  sentence, as in DiagnosticsList. Expanded lists are `<ul>`s labelled by their row.
- When "Show all" expands a list, focus stays on the button, whose label changes to "Hide". The
  list announces nothing.
- Error banners take focus (`tabIndex=-1`) and are `role="alert"`, as on Import.
- The step lists keep the Import pattern: `aria-busy` while running, and "{step}, done" in
  visually hidden text.
- The Start drop overlay is `aria-hidden`. Every drop path has a keyboard equivalent (Open file,
  the palette).
- Contrast: every pair used here (text tokens on `glass.panelFloor` and `surface.sunken`, status
  icons, `text.primary` on `status.infoBg` / `negativeBg`, and `text.primary` on `accent.subtle`
  for the overlay, the same pairs as a selected chip) is already checked in
  [a11y-contrast.md](../a11y-contrast.md).
- Nothing relies on colour: every status has an icon and a word, and the Tag kinds are words.

## Engine gaps

None blocks I4. These limit the copy, and each is worth a small engine change later:

1. `AscendancyWarning::Unknown` doesn't carry the file's ascendancy text, so the row can't say
   which ascendancy was unknown.
2. `Warnings` doesn't say whether the class was inferred from a linked start or fell back to
   `DexClass` because no passive touched a start. Both read "guessed from the passives".
3. `draft` hard-codes `DexClass` as the current class, so the UI can't offer PoB's "current
   class" choice (see Later).
4. `unknown_passives` and `unknown_gems` hold Lua `tostring` text, so a literal id `"nil"` or
   `"table"` can't be told apart from an id-less or non-text entry.
5. `import_planner` is one call with no progress events, so the step list is checked all at once
   (the Import screen's existing rule).

## Later

- Choosing the class to prefer before the import (PoB's "current class"), so Ranger and Huntress,
  which share a start, can be told apart without an ascendancy. This needs an engine input (see
  the gaps). Changing class or ascendancy after the import comes with imported-build editing.
- Keeping the import warnings with the build (shown in Diagnostics after a reload).
- Focusing a disconnected node on the Tree.
- Class, ascendancy and level chips on imported builds in the library and the overview.
- Refusing unknown future format versions, if GGG adds a version field.
- Importing into an existing build (note 0037 §4: not modelled).
- Desktop (Tauri) window-level file drop. The web drop overlay is browser-only.
- Export to `.build` (tasks E1 to E5; its dialog gets its own spec).

## Deferred

- The `planner-review-clean` and `planner-import-progress` screenshots are not yet captured.
- The manual iOS check of the picker's `accept` list is not yet done.

## Playwright screenshots

| Name | Viewport | State |
|---|---|---|
| `planner-review-clean` | 1440×900 | Synthetic fixture with an ascendancy, everything matched |
| `planner-review-warnings` | 1440×900 | Unknown passive, unknown gem, two disconnected nodes, missing ascendancy; disconnected row expanded |
| `planner-review-nothing` | 1440×900 | `{}` file |
| `planner-review-narrow` | 390×844 | The warnings fixture, collapsed |
| `planner-import-error-json` | 1440×900 | A truncated file → "not valid JSON" banner |
| `planner-import-progress` | 1440×900 | Engine stubbed to hold at "Matching passives and gems" |
| `start-drop-overlay` | 1440×900 | A synthetic `dragenter` with `Files` |

E2E: opening each synthetic import fixture through the picker reaches the review with the
expected counts. Open build at level 1 gives a build whose XML loads with `calculateXml`, and
whose spec equals the import result (note 0037 §8 Web). Dropping a `.build` on Start lands on the
review. The palette command opens the picker (mocked `showPicker` / `click`). The fixtures are the
project's own synthetic ones; GGG's example build isn't copied.
