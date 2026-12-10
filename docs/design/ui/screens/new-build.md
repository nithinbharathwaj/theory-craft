# Screen: New build

Routes `/new/class`, `/new/ascendancy` and `/new/details`. A short stepped form that creates a
character from scratch and opens it in the build view. It replaces Path of Building's approach,
where a new build opens straight into the full editor with every tab and control on screen.

## Purpose

- **User:** a player starting a character from nothing: planning before a league starts, trying a
  class they have not played, or checking what a class starts with.
- **Question it answers:** "What does this class and ascendancy start with?"
- **Leads to:** a calculated build open at `/b/:buildId`, with the stats sidebar showing that
  character's base stats.

## Hierarchy

1. **The one question of the step** (its title) and the choices for it. Nothing else competes.
2. **Progress:** where I am, what is left, and that the last step is optional.
3. **The running summary** in the footer ("Witch · Infernalist") and the next action.

## The flow

| # | Route | Title | Control | Required | Default |
|---|---|---|---|---|---|
| 1 | `/new/class` | Choose a class | ArtOptionCard radio group, one card per class | yes | none selected |
| 2 | `/new/ascendancy?class=witch` | Choose an ascendancy | ArtOptionCard radio group: the class's ascendancies, then "Decide later" | yes (a card or "Decide later") | none selected |
| 3 | `/new/details?class=witch&ascendancy=infernalist` | Name and level | Input (build name) and level field | no | name: "{Ascendancy} build", or "{Class} build" when deciding later; level: 1 |

The steps follow the order the game asks: class, then ascendancy, then everything else. Step 3 is
labelled "optional" in the stepper because both of its fields have defaults; it is still shown,
because it is where the build is created and where the choices are confirmed.

### URL and state

- The choices live in the URL, so the browser's Back and Forward buttons move between steps, a
  refresh keeps the choices, and a step can be linked. Values are slugs of the names: lower case,
  spaces to `-`, everything else removed (`Blood Mage` → `blood-mage`, `Acolyte of Chayula` →
  `acolyte-of-chayula`). `ascendancy=later` means "Decide later". Level is `level=1` (only on step 3).
- The build name is not in the URL. It lives in the flow's component state for the session.
- On load, slugs are resolved against the class data:
  - an unknown or missing `class` sends you to `/new/class` (`replace`), with the info Banner
    "That class isn't in this version's game data. Choose a class to continue.";
  - an unknown `ascendancy` sends you to `/new/ascendancy?class=…` with the same banner, worded
    for the ascendancy;
  - an invalid `level` is replaced by 1 without a message.
- Entering `/new` redirects to `/new/class`.
- `edit=<buildId>` (from the build overview's **Edit character**) opens the flow on an existing new
  build: the choices are pre-filled from it, the primary on step 3 reads "Save changes", and saving
  recalculates that build instead of creating one. See
  [build-overview.md](build-overview.md#edit-character).

### Next, Back and Cancel

| Action | Behaviour |
|---|---|
| **Next** (footer primary, or `Enter` anywhere in the step's form) | Validates the step. If valid, pushes the next step's URL. If not, shows the step's error message and moves focus to the first option (or the invalid field). |
| **Back** (footer, steps 2 and 3) | Goes to the previous step's URL with the current choices. It uses `navigate(-1)` when the previous history entry is that step, so history does not grow; otherwise it pushes. |
| **Stepper markers** | Completed steps are links to that step. The current step is `aria-current="step"`. Later steps are plain text; they never skip validation. |
| **"Start" link** (top left of the content) and **Cancel** (top bar) | Go to `/`. Nothing is saved, and there is no confirmation: at most three choices are lost. |
| **Double-click** on an OptionCard | Selects it and runs Next. A pointer shortcut only; the keyboard path is select, then `Enter`. |
| **`Esc`** | Does nothing in the flow (it only closes overlays, as everywhere else). |

- **Selecting does not advance.** Choosing a card only selects it and updates the footer summary.
  Changing a setting must not change the context on its own (WCAG 3.2.2), and arrow keys move the
  selection through a radio group, so advancing on selection would skip steps.
- **Changing the class** on step 1 after an ascendancy was chosen clears the ascendancy. The level
  is kept. The name is kept if you typed it; if it is still the default, it follows the new choice.
- **Create build** (step 3 primary):
  1. The button enters its busy state; Back and the inputs become read-only.
  2. The app builds the XML (see [How a new build is represented](#how-a-new-build-is-represented))
     and calls `Engine.calculate` with it, exactly as an import does.
  3. **Success:** navigate (push) to `/b/:buildId`. Toast: "Created {name}". Browser Back returns
     to step 3 with the values intact; creating again makes a second build.
  4. **Failure:** an error Banner above the form, with focus moved to it (see States). The values
     stay.
  - If the engine is still starting, the click is queued and runs when it is ready, as on Import.

### Validation

| Field | Rule | Message (below the field or group, `status.negative`, alert icon) |
|---|---|---|
| Class | One option chosen | "Choose a class to continue." |
| Ascendancy | One option chosen, including "Decide later" | "Choose an ascendancy, or Decide later." |
| Build name | Trimmed. Empty becomes the default. Control characters are removed. At most 80 characters. | "Use 80 characters or fewer." |
| Level | A whole number from 1 to 100 | Empty, not a whole number, or out of range: "Enter a whole number from 1 to 100." |

- Errors show after Next or Create is pressed, never while typing. Once shown, an error clears as
  soon as the field becomes valid.
- The group or field gets `aria-invalid="true"` and `aria-describedby` pointing at the message.
  The message is not a live region; focus moving to the field is what announces it.
- Next and Create are never disabled for validation. A disabled button cannot explain itself.

## Layout

### Wide and medium (768px and up)

```
┌──────────────────────────────────────────────────────────────────────────────┐
│ [tc] theory-craft                                                    Cancel │ top bar 56
├──────────────────────────────────────────────────────────────────────────────┤
│              ← Start                                         link, body-strong
│              New build   (1) Class ──── (2) Ascendancy ──── (3) Details optional   label + Stepper, one row
│                                                                             │ 24
│              Choose a class                                  title-screen (28/36)
│              Your class sets your starting attributes and …  lead (16/1.55)
│                                                                             │ 20
│              ┌────────┐ ┌────────┐ ┌────────┐ ┌────────┐                    │
│              │    (○) │ │    (○) │ │    (○) │ │    (○) │  ArtOptionCard grid │
│              │  art   │ │  art   │ │  art   │ │  art   │  4 columns, 16 gap  │
│              │▓▓▓▓▓▓▓▓│ │▓▓▓▓▓▓▓▓│ │▓▓▓▓▓▓▓▓│ │▓▓▓▓▓▓▓▓│  5:6, 228×274       │
│              │ Druid  │ │Huntress│ │Mercen. │ │ Monk   │  text on the scrim  │
│              │ Str+Int│ │ Dex    │ │ Str+Dex│ │ Dex+Int│                     │
│              │ Str 11…│ │ Str 7… │ │ Str 11…│ │ Str 7… │                     │
│              └────────┘ └────────┘ └────────┘ └────────┘                    │
│              ┌────────┐ … second row                                        │
│              Art © Grinding Gear Games. theory-craft is a fan-made tool, …   caption
├──────────────────────────────────────────────────────────────────────────────┤
│              (med) Witch                               [ Next: Ascendancy → ] FlowFooter 72
│                    Next, pick an ascendancy…                                │
└──────────────────────────────────────────────────────────────────────────────┘
```

At 1440×900 both rows of class cards fit above the footer.

- **Page:** a full-height grid (`height: 100dvh; grid-template-rows: auto 1fr auto`): the top bar,
  the scrolling content, and the FlowFooter as the last row. The footer is therefore always visible
  and never covers content. The aurora Backdrop (2.1) behind glass-chrome top bar and footer. No status bar on flow routes. The
  top bar shows the brand and a ghost **Cancel** button only.
- **Column:** `size.flowMax` (960px) centred, 24px side padding, 24px top padding, 32px bottom
  padding.
- **Footer actions:** step 1 has only the primary (there is nothing to go back to inside the flow;
  "Start" and Cancel leave it). Steps 2 and 3 have Back and the primary.
- **Vertical rhythm:** "Start" link → 16 → the label and the Stepper on one row (24px apart; the
  label wraps above the Stepper when the row is too narrow) → 24 → title → 8 → lead → 20 → group →
  16 → art credit caption. This keeps both rows of class cards above the footer at 1440×900.
- **Grid:**
  - Step 1: `repeat(4, 1fr)`, gap `space.4`. Eight classes make two rows of ArtOptionCards
    (228×274 at `size.flowMax`).
  - Step 2: `repeat(4, 1fr)`. "Decide later" is always the last card, the same size as the others.
  - From 768 to 1023px both grids use 3 columns; the cards are the same.
- **Step 3:** two columns, `minmax(0, size.formMax) 1fr` with a 32px gap. Left: the form, in a
  glass panel (16px radius, 24px padding). Right: a summary card (glass, 16px radius, 24px
  padding, with the chosen card art faded in from the right at 35% behind the content, masked to
  nothing by its left edge; text sits on the left over glass only): a `lg` ClassMedallion, the class and
  ascendancy in `name-lg` ("Witch · Infernalist"), the build name in `title-small` under it, then a
  `<dl>` of Class, Ascendancy and Level. Below 1024px the summary card is hidden; the footer summary
  says the same.

### Narrow (below 768px)

```
┌───────────────────────────────┐
│ [tc] theory-craft      Cancel │ top bar 48
├───────────────────────────────┤
│ ← Start                       │
│ New build                     │
│ (1) Class ── (2) ── (3)       │ only the current label is shown
│ Choose a class                │ title-screen at 22/28 
│ Your class sets your …        │ body
│ ┌────────────┐ ┌────────────┐ │
│ │        (○) │ │        (○) │ │ ArtOptionCard, 2 columns,
│ │    art     │ │    art     │ │ 8px gap, about 175×210
│ │▓▓▓▓▓▓▓▓▓▓▓▓│ │▓▓▓▓▓▓▓▓▓▓▓▓│ │
│ │ Druid      │ │ Huntress   │ │ name 16/20
│ │ Str 11 · … │ │ Str 7 · …  │ │ attribute line 12/16
│ └────────────┘ └────────────┘ │
│ …                             │
├───────────────────────────────┤
│ [      Next: Ascendancy     ] │ FlowFooter 64 + safe area
└───────────────────────────────┘
```

- 16px side padding. The grid becomes two columns of ArtOptionCards with an 8px gap; the focus
  line is hidden (the attribute line still bolds the highest attribute). Eight classes are four
  rows; the page scrolls under the footer.
- The Stepper keeps all three markers but shows only the current step's label.
- The FlowFooter drops its summary. Back is a 44×44 icon button ("Back"); the primary button fills
  the rest. On step 1 the primary fills the whole width.
- Step 3 is one column. The level field and name field are full width.
- On-screen keyboards: the viewport meta sets `interactive-widget=resizes-content`, so the
  full-height grid shrinks and the footer rides above the keyboard on step 3. Browsers without it
  keep the footer at the bottom of the layout viewport, under the keyboard, and the field stays
  visible because only the content row scrolls.

## Steps in detail

### Step 1: Choose a class

- One OptionCard per class, ordered alphabetically by name (as PoB's class dropdown), so the order
  does not depend on the data file's ids.
- **Card content** (ArtOptionCard, see [components.md](../components.md#optioncard)):
  1. the class's card art (see [class-art.md](../class-art.md)), or the monogram fallback;
  2. on the scrim, the class name in `name` (Cinzel 18/24);
  3. the focus line in `body-strong`, `text.secondary`: the attribute or attributes equal to the
     class's highest base attribute, written out ("Intelligence", "Strength and Dexterity");
  4. the attribute line in `dense`, `text.muted`: "Str 7 · Dex 7 · Int 15", with the highest
     values in `text.primary` at 600. The order is always Str, Dex, Int.
- No descriptions of play style. They would be our editorial claims about the game; the attribute
  line is data and stays correct when the game changes.
- **Footer summary** while a class is selected: a `sm` ClassMedallion, the class name in `name` at
  16px, and the caption "Next, pick an ascendancy or decide later". With nothing selected: the
  caption "Pick a class to continue" alone.

### Step 2: Choose an ascendancy

- Context label above the stepper: "New build · Witch".
- One OptionCard per ascendancy of the class, in PoB index order (index 1 upwards), then the
  "Decide later" card. PoB's index 0 ("None") is never shown as a card; "Decide later" stands for it.
- **Card content:** the ascendancy's card art, the name in `name`, and a `dense` caption:
  "{Class} ascendancy", or "Alternative form of {name}" when the data has `replaces` (today:
  Abyssal Lich, the alternative form of Lich). Alternative forms are listed as ordinary choices,
  as PoB's ascendancy dropdown lists them.
- **"Decide later" card:** the same size as the art cards, dashed `border.default` outline,
  transparent fill, no art; centred: the `circle-dashed` icon, the title "Decide later" in
  `title-small` (sans: it is not a game name) and the caption "Start without one. You can add it
  from the build."
- **A class with no ascendancies** (possible after a game update): only "Decide later" is shown, it
  is pre-selected, and the lead reads "The {Class} has no ascendancies in this version."
- **Footer summary:** the ascendancy's medallion (the class's with "Decide later"), "Witch ·
  Infernalist" in `name` 16px, caption "Next, name your build and set a level"; with "Decide later",
  "Witch" and the same caption.

### Step 3: Name and level

- Context label: "New build · Witch · Infernalist" (or "New build · Witch").
- **Build name:** Input `lg` (44px), label "Build name", value pre-filled with the default and fully
  selected on focus, so typing replaces it. Hint: "Leave it as is, or call it something you'll
  recognise." `maxlength` is not set (it truncates silently); the rule is checked on Create.
- **Character level:** a Number input `lg`, 96px wide, with −/+ stepper buttons, label "Character
  level". `inputmode="numeric"`. Arrow keys step 1, Shift+arrows and PageUp/PageDown step 10,
  Home/End go to 1 and 100. Next to it, quick-pick Chips "1", "50", "90" and "100"; the chip
  matching the value is selected.
- **Mock engine** (`EngineInfo.kind === "mock"`): an info hint under the level field: "The mock
  engine only has results for level 1, 50 or 90 without an ascendancy, and level 1 with one."
- **Footer:** the summary "Witch · Infernalist" with the caption "Level 1 · Ready to create"; Back;
  primary **Create build**.

## Data

### What exists

Class data comes from PoB's tree data through tc-data:

- the file `data/pob-<sha8>/classes.<hash>.json` (record `classes`, keyed `#<integerId>`);
- the typed model `tc_data::Class` and `tc_data::Ascendancy` in `crates/data/src/class.rs`.

At the pinned commit there are 8 classes and 23 ascendancies. Witch has 4 (Infernalist, Blood
Mage, Lich, and Abyssal Lich as the alternative form of Lich); Ranger and Druid have 2; the others
have 3. Every ascendancy start node has no stats, so choosing an ascendancy only allocates an empty
start node.

### What the UI needs

The engine exposes the list through a new `EngineImpl.classes(): Promise<Reply<ClassInfo[]>>`,
so the list always comes from the same data the engine calculates with. The mock engine serves a
JSON file that `build-fixture-data.ts` writes from the classes data file.

```ts
interface ClassInfo {
  readonly id: number; // tc_data Class.id (PoB integerId): XML classId and classInternalId
  readonly name: string; // card title, slug, XML className
  readonly base: { readonly str: number; readonly dex: number; readonly int: number }; // focus and attribute lines
  readonly startNode: number; // XML nodes
  readonly ascendancies: readonly AscendancyInfo[]; // PoB index order, index 0 left out
}

interface AscendancyInfo {
  readonly index: number; // tc_data Ascendancy.index: XML ascendClassId
  readonly internalId: string; // tc_data Ascendancy.internal_id ("Witch1"): XML ascendancyInternalId
  readonly name: string; // card title, slug, XML ascendClassName
  readonly startNode: number; // XML nodes
  readonly replaces: string | null; // "Alternative form of {replaces}" caption
}
```

| UI need | tc-data field | Data file path |
|---|---|---|
| Class id | `Class::id` | `classes.#N.integerId` |
| Class name | `Class::name` | `classes.#N.name` |
| Base attributes | `Class::base` | `classes.#N.base_str`, `base_dex`, `base_int` |
| Class start node | `Class::start_node` | `classes.#N.startNodeId` |
| Ascendancy index | `Ascendancy::index` | the `#K` key under `ascendancies` |
| Ascendancy internal id | `Ascendancy::internal_id` (on `main`) | `ascendancies.#K.internalId` |
| Ascendancy name | `Ascendancy::name` | `ascendancies.#K.name` |
| Ascendancy start node | `Ascendancy::start_node` | `ascendancies.#K.startNodeId` |
| Alternative form | `Ascendancy::replaces` | `ascendancies.#K.replace` |

`replaceBy` is not used. `background.image` (the art name, `ClassesWitch`) is used only by the
build-time art step, not by the UI.

### Art

Card and medallion images come from the art manifest (`art/pob-<sha8>/manifest.json`), keyed
`class:{ClassInfo.name}` and `ascendancy:{AscendancyInfo.internalId}`. Where the art comes from, how
it is built, its size budget, loading and fallback are in [class-art.md](../class-art.md). The flow
never waits for art: the cards, their text and validation work the same in fallback mode.

### How a new build is represented

A new build is the minimal PoB2 build XML for an empty character. It goes through the same
`Engine.calculate({ format: "xml", text })` path as an import, so the engine needs nothing new:
the M1 setup stage already resolves the class and ascendancy ids and takes the allocated nodes from
the spec's node list, and the M1 stages calculate base attributes, per-level life and mana, spirit
and resistances from there.

```ts
interface NewCharacter {
  readonly classId: number;
  readonly ascendancy: string | null; // AscendancyInfo.internalId; null is "Decide later"
  readonly level: number; // whole number, 1 to 100
}

function newBuildXml(character: NewCharacter, classes: readonly ClassInfo[], treeVersion: string): string;
```

`newBuildXml` is a pure function in `apps/web/src/features/new-build/buildXml.ts`. Its output is
byte-stable (LF line ends, two-space indent, attributes in this order), because the mock engine
looks results up by its hash:

```xml
<?xml version="1.0" encoding="UTF-8"?>
<PathOfBuilding2>
  <Build level="1" className="Witch" ascendClassName="Infernalist" characterLevelAutoMode="false" mainSocketGroup="1" targetVersion="0_1" viewMode="TREE"/>
  <Tree activeSpec="1">
    <Spec treeVersion="0_5" classId="1" classInternalId="1" ascendClassId="1" ascendancyInternalId="Witch1" secondaryAscendClassId="nil" masteryEffects="" nodes="32699,54447">
      <Sockets/>
      <Overrides/>
    </Spec>
  </Tree>
  <Skills activeSkillSet="1">
    <SkillSet id="1"/>
  </Skills>
  <Items activeItemSet="1">
    <ItemSet id="1"/>
  </Items>
  <Config activeConfigSet="1">
    <ConfigSet id="1"/>
  </Config>
</PathOfBuilding2>
```

- `nodes` is the class start node plus the ascendancy start node, sorted ascending, as PoB's
  `PassiveSpec:Save` writes them. With "Decide later": `ascendClassName="None"`,
  `ascendClassId="0"`, `ascendancyInternalId=""` and only the class start node.
- `classId` and `classInternalId` are both the class's `integerId`, as PoB writes them today.
- `treeVersion` comes from `EngineInfo.treeVersion`.
- `characterLevelAutoMode="false"` is required: tc-build rejects automatic level mode.
- No `URL` element: tc-build refuses specs that would make PoB read the legacy URL.
- Attribute values are XML-escaped, although no class or ascendancy name needs it today.
- **The build name is not in the XML.** PoB keeps a build's name as its file name. The name is
  stored on the build record (`LoadedBuild.name`; the IndexedDB library from M4-08).

The build store gains one action next to `importBuild`:

```ts
createBuild(request: NewCharacter & { readonly name: string }): Promise<NewBuild | undefined>;
```

It renders the XML, calls `engine.calculate`, and stores a `LoadedBuild` with
`origin: "new"`, `name`, and `character: { className, ascendancyName, level }` so the build view
can show the identity without parsing XML. It resolves to `undefined` when a later import or
create started before it finished (that one wins), and rejects with a `NewCharacterError` for a
level outside 1 to 100 or a class or ascendancy that is not in the data; that rejection leaves
a running engine marked ready. Imported builds get the same `character` field once
the engine reports it (see [build-overview.md](build-overview.md#data)).

### Stats for a new build before the real engine

The mock engine answers only for inputs whose hash it has a golden for, and no golden exists for
our template. The recommendation is to keep the mock unchanged and extend its data:

1. **Reuse the 24 class goldens that already exist.** `tests/crosscheck/golden/L4/` has
   `empty-<class>-l1`, `-l50` and `-l90` for all 8 classes: no ascendancy, no tree, items, skills
   or config. `build-fixture-data.ts` reads each `empty-*` fixture's `character` line from
   `tests/crosscheck/fixtures/L4/<id>.toml`, renders `newBuildXml` for it, and adds that hash to
   the golden's `hashes` in `mock/fixtures.json`. A new Witch at level 1, 50 or 90 with "Decide
   later" then shows PoB's exact numbers with no change to the mock's code.
2. **Add 23 fixtures `empty-<class>-<ascendancy>-l1`**, one per ascendancy, written like
   `empty-witch-l1.toml` with `ascendancy` set. A maintainer regenerates the goldens. They:
   - give every class-and-ascendancy pair at level 1 a PoB result in the mock;
   - add crosscheck coverage that is missing today: only one fixture
     (`tree-orphan-notable-warrior-l50`) has an ascendancy, so ascendancy resolution in setup
     (M1-17) is barely tested.
   The fixtures go into the `M1-17` slice and need an inventory approval like any fixture.
3. **Do not derive results.** The mock does not reuse a class result for a different ascendancy or
   level, even though ascendancy start nodes carry no stats. A combination without a golden fails
   with `Unsupported`, and step 3 shows "The mock engine has no result for a level {n} {Ascendancy
   or Class} yet. Try level 1, 50 or 90 without an ascendancy, or level 1 with one." The level hint
   (above) says the same before you press Create.

Generating goldens for every level was considered and rejected: 31 class-and-ascendancy
combinations (8 without an ascendancy, 23 with one) × 100 levels is 3,100 goldens of about 550 KB
each, for a stand-in that the WASM engine (M1-23) replaces.

**When the real engine is wired in** (`impl.ts` swaps to the WASM engine), the same template is
calculated for any class, ascendancy and level. Acceptance for that swap: an e2e test creates each
class at level 1 with "Decide later" and with each ascendancy, and the sidebar equals the matching
`empty-*` golden.

## States

| State | What shows |
|---|---|
| **Loading class data** | The title and lead render. The group shows 8 OptionCard skeletons in the final grid (`aria-busy="true"`, hidden label "Loading classes…"). Next has `aria-disabled="true"` and the tooltip "Loading classes…". |
| **Class data failed to load** | An error Banner in place of the grid. Title: "Couldn't load the class list." Body: "Check your connection, then try again." Action: **Try again**. Cancel still works. |
| **No classes in the data** (a data bug) | EmptyState: title "No classes found", body "This version's game data has no classes. That's a bug; please report it.", action **Report a problem** (the issue tracker, new tab). |
| **Nothing selected, Next pressed** | The step's validation message (see Validation). |
| **Engine starting** | The flow works. Create shows its busy state and runs when the engine is ready (as Import). |
| **Engine unavailable** | On step 3, an error Banner above the form: "The calculation engine isn't running, so the build can't be created." Action: **Reload**. The choices stay in the URL, so a reload returns here. |
| **Create failed** | An error Banner above the form, focused: "The build couldn't be calculated." with the specific engine message as the body (the same mapping as Import's `describeImportFailure`). Actions: **Try again**, **Copy error details**. |
| **Mock has no result** | The Create-failed banner with the mock message from Data step 3. |
| **Unknown slug in the URL** | Redirect and info Banner (see URL and state). |
| **Class with no ascendancies** | See step 2. |
| **Art loading** | Cards show their fallback surface and text at once; each image fades in when decoded. Selection and Next work immediately. |
| **One image failed** | That card uses the monogram fallback; nothing else changes. |
| **No art** (fallback mode, art off, forced colours) | Every card uses the monogram fallback and the art credit caption is hidden. Same layout and sizes. |
| **Art for a new class or ascendancy is missing** (data newer than the art) | That card alone uses the fallback. |
| **Permission denied, partial data** | Not applicable: there are no accounts, and the class data loads whole or not at all. |

## Copy

- Top bar: **Cancel**. Content link: "Start". Context label: "New build", "New build · Witch",
  "New build · Witch · Infernalist".
- Stepper labels: "Class", "Ascendancy", "Details" plus the caption "optional". Accessible name of
  the list: "Steps". Each marker's accessible name: "Step 1 of 3, Class, completed" / "current" /
  "not started".
- Step 1 title: "Choose a class". Lead: "Your class sets your starting attributes and where you
  begin on the passive tree."
- Step 2 title: "Choose an ascendancy". Lead: "An ascendancy adds its own small passive tree on top
  of the {Class}'s. You can pick one now or decide later."
- Step 3 title: "Name and level". Lead: "Both are optional. You can change them later."
- Buttons: "Next: Ascendancy", "Next: Details", "Create build", "Back".
- Card captions: "{Class} ascendancy", "Alternative form of {name}", "Decide later" / "Start without
  one. You can add it from the build."
- Art credit (steps 1 and 2, asset mode only): "Art © Grinding Gear Games. theory-craft is a
  fan-made tool, not affiliated with or endorsed by Grinding Gear Games." and the link "About".
- Default build name: "{Ascendancy} build" or "{Class} build".
- Toast on success: "Created {name}".
- `<title>`: "Choose a class · New build · theory-craft" (and the matching step title).

## Keyboard and screen readers

| Keys | Action |
|---|---|
| `Tab` | "Start" link → completed step links → the option group (one tab stop) → footer Back → footer primary. On step 3: name → level → level stepper → quick-pick chips → Back → Create. |
| Arrow keys in a group | Move the selection to the next or previous card (native radio behaviour; the grid order is the reading order). |
| `Space` | Select the focused card |
| `Enter` | Next (step 1 and 2), Create (step 3), from anywhere in the step's form |
| `Alt ←` / browser Back | Previous step |

- Each step is one `<form>`. The options are native `<input type="radio">` elements, visually
  hidden inside each card's `<label>`, in a `<fieldset>` whose `<legend>` is visually hidden and
  repeats the step title. Native radios give arrow keys, a single tab stop and the right
  announcements without custom ARIA.
- The step title is the page's `h1`. On every step change, focus moves to it (`tabIndex=-1`) and
  `document.title` updates. That is the announcement; there is no extra live region.
- The Stepper is an `<ol aria-label="Steps">`; the current item has `aria-current="step"`.
- The footer is a `<div role="group" aria-label="Step actions">` after the form in the DOM, so the
  reading order matches the visual order. Its primary is `<button type="submit" form="{formId}">`,
  so the browser's implicit submission (`Enter` on a radio or an input) runs Next or Create even
  though the button sits outside the `<form>`. Back is `type="button"`.
- A card's accessible name is the radio's label: "Witch. Intelligence. Strength 7, Dexterity 7,
  Intelligence 15." The art and medallions have `alt=""` and are `aria-hidden`: the name is already
  in the label, and a description of the painting would only slow the list down.
- The art credit caption follows the fieldset in the DOM, so it is read after the choices, before
  the footer.

## Motion

- Changing step (2.1): a View Transition (see
  [components.md](../components.md#transitions-routes-and-steps)). The outgoing content fades out
  over 90ms; the incoming content fades in and rises 10px over 280ms with `easing.glide`, and its
  cards enter in a 30ms stagger. The top bar, stepper and footer keep their view-transition names
  and do not cross-fade; the stepper's connector fills over `duration.deliberate`. Browsers
  without View Transitions get the same fade-and-rise as a CSS animation.
- Hovering a card: lift, spotlight, art zoom and parallax, the turning ring and optional tilt (see
  ArtOptionCard).
- Selecting a card: the still gradient ring, the ember glow and the check badge appear over
  `duration.fast`; the badge scales from 0.6 to 1 over `duration.base`.
- Reduced motion: fades only, at `duration.fast` or less; no rise, scale, stagger, lift, tilt,
  zoom or ring rotation.

## Playwright screenshots

| Name | Viewport | State |
|---|---|---|
| `new-class` | 1440×900 | Step 1, nothing selected |
| `new-class-selected` | 1440×900 | Step 1, Witch selected, keyboard focus on it |
| `new-class-error` | 1440×900 | Next pressed with nothing selected |
| `new-ascendancy` | 1440×900 | Step 2 for Witch, Infernalist selected |
| `new-ascendancy-later` | 1440×900 | Step 2 for Druid, "Decide later" selected |
| `new-details` | 1440×900 | Step 3, defaults |
| `new-details-error` | 1440×900 | Level "0" and Create pressed |
| `new-create-failed` | 1440×900 | Mock with no result (level 37) |
| `new-loading` | 1440×900 | Engine stubbed to hold `classes()` |
| `new-class-narrow` | 390×844 | Step 1, Monk selected |
| `new-details-narrow` | 390×844 | Step 3 |
| `new-class-image-error` | 1440×900 | `visual:assets`: one card's image request fails (route intercepted) and shows the fallback |

Every row is taken in both suites: `visual:fallback` (required from M1; monogram cards) and
`visual:assets` (with the class art from the CI cache).

**E2E (mock engine):**

- For each class: Start → New build → pick the class → Decide later → Create gives sidebar values
  equal to `empty-<class>-l1`.
- Witch → Infernalist → level 1 → Create equals `empty-witch-infernalist-l1` (once that fixture
  exists).
- Back from step 3 keeps the choices; changing the class clears the ascendancy.
- axe has no violations on every step, and the `forced-colors` pass shows the selected card by its
  outline and check badge.

## Delivery

The flow can ship in M1, on the mock engine, in four slices:

1. **Tokens and components:** the 2.0 tokens and the restyled primitives, plus ChoiceCard,
   OptionCard (art and plain variants), ClassMedallion, Stepper and FlowFooter
   (`apps/web/src/ui/`), with Vitest tests for their states, including image error and fallback.
2. **Class art pipeline** ([class-art.md](../class-art.md)): `art.lock.json`, `pnpm art:fetch`
   (shared with the fonts' fetch code), `cargo xtask class-art` with its budget and `--check`, the
   manifest loader, the credit lines, and the `visual:assets` run of the flow screenshots. The
   flow can ship before this slice in fallback mode.
3. **Engine contract and data:** `EngineImpl.classes()`, the mock's class JSON, `newBuildXml`, the
   store's `createBuild`, and the fixture script's template hashes for the existing `empty-*`
   goldens.
4. **Screens:** the Start page, the three steps, and the build view's identity header, with the
   screenshots and e2e tests above.

The 23 ascendancy fixtures are a separate crosscheck task (fixture TOMLs, golden regeneration by a
maintainer, inventory approval).
