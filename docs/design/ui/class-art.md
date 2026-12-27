# Class and ascendancy art

The class and ascendancy cards in the [New build](screens/new-build.md) flow, the medallions on the
[Start](screens/start.md) page and the flow footer use Path of Exile 2's own illustrations. This file
says where the art comes from, how the build turns it into small WebP files, what the app does when
the art is missing, and how it is credited.

The art is Grinding Gear Games' property. It is **never committed** to this repository: the build
fetches it from Path of Building at the pinned commit, checks it, and converts it. This follows
[ADR 0004](../../adr/0004-frontend-stack-and-visual-direction.md) (game art may be reused; credit,
no implied officialness, assets outside the licensed code).

## Source

At the pinned commit `0ed218c5477844352ee8b1465ae895a64245a6e1` of
[PathOfBuildingCommunity/PathOfBuilding-PoE2](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/tree/0ed218c5477844352ee8b1465ae895a64245a6e1/src/TreeData/0_5):

| File | Bytes | sha256 | What it holds |
|---|---:|---|---|
| `src/TreeData/0_5/ascendancy-background_1500_1500_BC7.dds.zst` | 42,800,999 | `2de9093a60deb120e1b0cba7ef231910b6ec6a87fcd8065330861f4eb9eebc7f` | The art. A zstd-compressed DDS texture array: 35 layers of 1500×1500 BC7, 11 mip levels each. Every layer is one round illustration (the disc drawn behind the ascendancy tree in the game). |
| `src/TreeData/0_5/tree.json` | 2,052,797 | `9839df342fa3a52fa7dd7c8bc790919f606ab85d52d9d6984249ad73e57fa7ec` | The classes and ascendancies (`classes`), and the map from art name to layer: `ddsCoords["ascendancy-background_1500_1500_BC7.dds.zst"]`, e.g. `"ClassesWitch": 34`. |

Raw URLs have the form
`https://raw.githubusercontent.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/0ed218c5477844352ee8b1465ae895a64245a6e1/src/TreeData/0_5/<file>`.
After zstd the DDS is 105,159,748 bytes, sha256
`da2ed65a6b0427d07c3215bcf561d9b71289d3e895216b2d290554ec363a19e4`.

**Name to layer.** Each class in `tree.json`'s `classes`, and each of its `ascendancies`, has
`background.image`, which is `"Classes" + name`
(`ClassesWitch`, `ClassesBlood Mage`, `ClassesAcolyte of Chayula`). That name keys `ddsCoords`, whose
value is the **1-based** array layer. The layer order is not alphabetical (Abyssal Lich is 13, Lich
is 14), so it must always be read from `tree.json`.

| Layer | Name | Layer | Name | Layer | Name |
|---:|---|---:|---|---:|---|
| 1 | Acolyte of Chayula | 13 | Abyssal Lich | 25 | Smith of Kitava |
| 2 | Amazon | 14 | Lich | 26 | Sorceress |
| 3 | Blood Mage | 15 | *Marauder (placeholder)* | 27 | Stormweaver |
| 4 | Chronomancer | 16 | Martial Artist | 28 | Tactician |
| 5 | Deadeye | 17 | Mercenary | 29 | *Templar (placeholder)* |
| 6 | Disciple of Varashta | 18 | Monk | 30 | Titan |
| 7 | Druid | 19 | Oracle | 31 | Warbringer |
| 8 | *Duelist (placeholder)* | 20 | Pathfinder | 32 | Warrior |
| 9 | Gemling Legionnaire | 21 | Ritualist | 33 | Spirit Walker |
| 10 | Huntress | 22 | Ranger | 34 | Witch |
| 11 | Infernalist | 23 | *Shadow (placeholder)* | 35 | Witchhunter |
| 12 | Invoker | 24 | Shaman | | |

The four classes not yet in PoE2 (Duelist, Marauder, Shadow, Templar) have a grey placeholder
silhouette. They are not in `tree.json`'s `classes`, so they are never exported.

**Other art at the pin, and why it is not used.**

- `ascendancy-background_4008_4008_BC7.dds.zst` holds only `BGTree` and `BGTreeActive`, the
  passive tree's own background. It has no class art.
- `src/Assets/*.png` (98 files) are UI pieces: item and passive headers, separators, slot icons and
  orbit rings. There are no class portraits or ascendancy frames.
- Earlier tree versions (`TreeData/0_1` to `0_4`) carry older copies of the same texture array.
  Only the pinned tree version is used.

## What the build makes

For each of the 8 classes and 23 ascendancies (31 items at this pin):

| Output | Crop from the 1500×1500 layer | Exported sizes | Format | Used by |
|---|---|---|---|---|
| **Card** | 900×1080 (5:6) centred on the focal point, default (750, 750). The rectangle's corners are 703px from the centre, inside the 750px disc, so the crop is fully opaque. | 320×384 and 480×576 | WebP lossy, quality 76, no metadata | ArtOptionCard (class and ascendancy steps) |
| **Medallion** | 760×760 square centred on (focal x, focal y − 90): the upper body, so a 32px medallion still reads as a figure | 96×96 and 192×192, with an anti-aliased circular alpha mask | WebP lossy, quality 80; the alpha mask is stored lossless | ClassMedallion (Start, examples, flow footer, details summary, build header) |

- Resampling is Lanczos3 in sRGB. Crops never upscale: the largest export is 0.53 of the source crop.
- **Focal points** live in the art lock file (below) as an optional `focus` map from art name to
  `[x, y]`. It is empty at this pin: the default centre frames every one of the 31 illustrations.
  A future art change that cuts a face off is fixed there, with a screenshot in the PR.
- **Cards must stay on the disc.** A focal point can push the card rectangle past the round
  illustration. The build then fails, naming the item and the focal point: no pixel of a card crop
  may have an alpha below 250. BC7 leaves alpha 254 inside the illustrations; past the disc the
  alpha falls to its anti-aliased edge and then to 0.
- **Sizes chosen for 2× screens.** A wide class card is 228×274 CSS px, so the 480 file is its 2×
  image. A phone card is about 175×210, so 480 also covers 2.7×. The 320 file is for 1× screens.
  A 640 variant was measured (45 KB on average) and dropped: no layout needs it.

### Measured sizes at this pin

| Variant | Count | Total | Smallest | Largest | Average |
|---|---:|---:|---:|---:|---:|
| Card 320 | 31 | 398 KB | 7.5 KB | 21.4 KB | 12.8 KB |
| Card 480 | 31 | 755 KB | 13.2 KB | 43.2 KB | 24.4 KB |
| Medallion 96 | 31 | 92 KB | 2.0 KB | 4.0 KB | 3.0 KB |
| Medallion 192 | 31 | 283 KB | 5.9 KB | 13.2 KB | 9.1 KB |
| **Shipped total** | 124 files | **1,528 KB** | | | |

Measured with `image-webp`'s lossy encoder at the qualities above.

What a visitor downloads at 2×: the Start page's 8 medallions (192) are 70 KB; the class
step's 8 cards (480) are 174 KB; an ascendancy step is at most 104 KB (the Witch's 4 cards).

### Budget (the build fails above it)

| Limit | Value | Now |
|---|---:|---:|
| All shipped art files | 2.0 MB | 1.53 MB |
| One card 480 | 64 KB | 43.2 KB (Spirit Walker) |
| One medallion 192 | 16 KB | 13.2 KB (Spirit Walker) |
| The 8 class cards at 480 | 300 KB | 174 KB |

## The pipeline

Two steps, so that the toolchain stays Rust plus Node and networking stays in one place.

### 1. Fetch and verify (Node, the fonts pattern)

`apps/web/art.lock.json` pins the inputs exactly as `fonts.lock.json` pins the fonts:

```json
{
  "pob": {
    "repo": "PathOfBuildingCommunity/PathOfBuilding-PoE2",
    "commit": "0ed218c5477844352ee8b1465ae895a64245a6e1",
    "treeVersion": "0_5"
  },
  "files": [
    {
      "path": "tree.json",
      "url": "https://raw.githubusercontent.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/0ed218c5477844352ee8b1465ae895a64245a6e1/src/TreeData/0_5/tree.json",
      "sha256": "9839df342fa3a52fa7dd7c8bc790919f606ab85d52d9d6984249ad73e57fa7ec"
    },
    {
      "path": "ascendancy-background_1500_1500_BC7.dds.zst",
      "url": "https://raw.githubusercontent.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/0ed218c5477844352ee8b1465ae895a64245a6e1/src/TreeData/0_5/ascendancy-background_1500_1500_BC7.dds.zst",
      "sha256": "2de9093a60deb120e1b0cba7ef231910b6ec6a87fcd8065330861f4eb9eebc7f"
    }
  ],
  "decoded": { "ascendancy-background_1500_1500_BC7.dds": "da2ed65a6b0427d07c3215bcf561d9b71289d3e895216b2d290554ec363a19e4" },
  "focus": {}
}
```

- `pnpm art:fetch` downloads each file to `.cache/pob-art/0ed218c5/` (already ignored by the
  root `.gitignore`), checks the sha256 and refuses anything else, with the same code as
  `fetch-fonts.ts`. Factor that code into one `scripts/fetch-locked.ts` used by both.
- Every file's `url` must be the raw URL of its `path` at `pob.repo`, `pob.commit` and
  `pob.treeVersion`; `cargo xtask class-art` refuses the lock otherwise, so the source named in
  `NOTICE-ASSETS.md` is the source of every input.
- A file already in the cache with the right hash is not downloaded again. CI caches the directory
  keyed on the lock file's hash, so the 43 MB download happens once per pin bump.

### 2. Decode, crop and encode (Rust, `cargo xtask class-art`)

The decoding lives in `tc-datagen` (`crates/datagen/src/assets/`), so the full asset package of
M4-01 reuses it; `xtask` only wires the paths. The step reads files and writes files; it has no
network access.

1. **Inputs:** the cached files, checked against `art.lock.json` again (both the `.zst` and the
   decoded DDS hash). The list of classes and ascendancies comes from the same `tree.json`, never
   from the committed game data in `data/`, so the step does not need `data/pob-<sha8>/` to exist
   (see [Relation to the M4-01 asset package](#relation-to-the-m4-01-asset-package)).
2. **zstd → DDS** with `ruzstd` (pure Rust).
3. **DDS header**, parsed by hand (it is 148 bytes) and checked strictly: magic `DDS `, a `DX10`
   extension, `dxgiFormat` 98 (BC7_UNORM), `resourceDimension` 3 (2D), 1500×1500, 11 mips,
   `arraySize` 35, and file length = 148 + 35 × 3,004,560. Anything else fails with a message
   naming the field.
4. **Layer slice.** Array element *n* (0-based, = `ddsCoords` value − 1) starts at
   148 + *n* × 3,004,560; its mip 0 is the first 2,250,000 bytes (375 × 375 blocks × 16 bytes).
   Only mip 0 of the 31 needed layers is decoded.
5. **BC7 → RGBA8** with `bcdec_rs` (pure Rust).
6. **Crop and resize** with `image` (Lanczos3), and the medallion's circular mask, as in
   [What the build makes](#what-the-build-makes).
7. **WebP** with `image-webp`'s lossy encoder (pure Rust, MIT or Apache-2.0). Cards are encoded
   without alpha; a medallion's alpha mask is stored lossless. Every crate of the step is pure
   Rust, so no C compiler is needed.
8. **Write** `apps/web/public/art/pob-0ed218c5/` (gitignored):
   - content-addressed names, `<slug>-card-480.<sha256 first 16 hex>.webp`;
   - `manifest.json` (below);
   - `NOTICE-ASSETS.md` with the credit and disclaimer.
9. **Check the budget** and that every class and ascendancy in `tree.json` has all four files.
   Either failure stops the build.

All new crates must pass `cargo deny` (MIT, Apache-2.0, BSD-3-Clause and Zlib are already allowed).
Check each licence when adding it.

`manifest.json` is keyed by the ids the UI already has (`ClassInfo.name`,
`AscendancyInfo.internalId`), so the UI never builds file names itself:

```json
{
  "pob": "0ed218c5",
  "credit": "Art © Grinding Gear Games",
  "items": {
    "class:Witch": {
      "card": { "320": "witch-card-320.0f3c…webp", "480": "witch-card-480.9a1e…webp" },
      "medallion": { "96": "witch-medallion-96.51bd…webp", "192": "witch-medallion-192.c08a…webp" }
    },
    "ascendancy:Witch1": { "card": { … }, "medallion": { … } }
  }
}
```

**Reproducible.** The same inputs and the same `Cargo.lock` give the same bytes on the same
machine. The xtask prints each output's sha256. `cargo xtask class-art --check` rebuilds in memory
and fails if any file differs from the built directory, so a dependency bump that changes the
output is visible. The hashes are stable per machine but not guaranteed across platforms, because
`image`'s Lanczos3 kernel uses f32 `sin`; `--check` therefore compares local builds only, never
hashes committed or made elsewhere.

### Where it runs

| Context | Art |
|---|---|
| `pnpm dev`, `pnpm test`, Vitest, the `visual:fallback` suite | Not built. The app runs in fallback mode. Contributors never need the art. |
| `pnpm art` (`art:fetch` then `cargo xtask class-art`) | Builds it locally for anyone who wants to see it. |
| The Pages site build in CI | Always built. A failed fetch, hash, decode or budget check fails the build: the deployed site never ships without art by accident. |
| The `visual:assets` screenshot suite | Built, from the CI cache. |

### Relation to the M4-01 asset package

ADR 0004 plans one content-addressed asset package per PoB pin, published as a GitHub Release and
fetched by `pnpm assets:fetch` (PLAN M4-01). Class art comes first and on its own, fetched straight
from Path of Building at the pinned commit, because the package does not exist yet and the
maintainer decided the class cards should not wait for it. The two meet cleanly:

- the decode code (`tc-datagen` `assets`) is the same, so M4-01 adds atlases, not a second decoder;
- the output layout (`art/pob-<sha8>/`, content-addressed names, a manifest) is the one the package
  will use;
- when the package lands, class art can move into it or stay a direct fetch. That choice is an ADR
  0004 amendment, not a UI change.

**The art pin is not the data pin.** `art.lock.json` pins the art on its own, and the art pipeline
reads nothing from `data/`. A game data bump (`data/pob-<sha8>/`, `harness/pob.lock`) leaves the art
at its pin, and moving the art is a separate change to `art.lock.json`. This matters because a data
bump replaces the old `data/pob-<sha8>/` directory, and because newer tree versions (`1_0` and
later) no longer publish `tree.json` or the DDS texture array, only WebP files; moving the art past
`0_5` needs a new source format, which is M4-01 work. Until then the art stays at
`0ed218c5`, whatever the data pin is. The asset package of M4-01 is built from the data pin
instead, because the tree art must match the engine's tree version
([asset-package.md](asset-package.md#pin)); class art stays on its own lock until it moves into
the package. Either way the app takes the art directory from the build, not from the engine.

## How the app loads it

- At start-up the app fetches `art/pob-<sha8>/manifest.json` from the base path. The `<sha8>` is
  the art lock's pin, which the Vite build reads from `art.lock.json` (`__CLASS_ART_DIR__`, `null`
  when `cargo xtask class-art` has not built that directory). It is not `EngineInfo.pobCommit`: the
  art and the game data can come from different pins, and the app does not wait for the engine to
  load the art. If it is missing or
  invalid, or game art is turned off in Settings, the app is in **fallback mode** for class art.
  No message: the About page and the status bar already say "Simplified graphics"
  ([shell.md](screens/shell.md)).
- **Cards:** `<img alt="" decoding="async" loading="lazy" srcset="… 320w, … 480w"
  sizes="(max-width: 767px) 50vw, 228px" width="480" height="576">`. The width and height
  attributes and the card's `aspect-ratio` reserve the space, so nothing shifts when an image
  arrives.
- **Medallions:** `srcset` of the 96 and 192 files with a fixed `sizes` of the medallion's CSS size.
- **Prefetch:** on pointer-enter or focus of the Start page's New build card, add
  `<link rel="prefetch">` for the 8 class cards. On the class step, when a class is selected,
  prefetch its ascendancy cards. Nothing is prefetched with Save-Data on.
- **Save-Data** (`navigator.connection.saveData`) or `prefers-reduced-data: reduce`: treated as
  game art off for these cards. The medallions still load (8 × 3 KB at 1×).
- **Offline (PWA):** an art file is cached after its first view, like the rest of the assets.

### Fallback, loading and errors

| Situation | What the card or medallion shows |
|---|---|
| **Loading** | The card is drawn at once: `surface.sunken` with a faint ember glow, the text block and the indicator. The image fades in over `duration.fast` when decoded (no fade under reduced motion). The text never waits for the image. |
| **One image fails** (`error` event) | That card switches to its fallback for the session: a 88px round monogram tile (Cinzel, `text.accent` on `surface.raised`) above the text. The other cards keep their art. One `assets-missing` info diagnostic is logged, as for any missing asset. |
| **Fallback mode** (no manifest, art off, dev and tests) | Every card and medallion uses the monogram. Medallions show the first letter of the class or ascendancy name; the Start page's stack becomes one 48px `plus` tile. The art credit lines are hidden, because no art is shown; the GGG credit on About stays. |
| **Forced colours** | Art hidden (`display: none` under `forced-colors: active`) and the fallback layout used, because the scrim is removed in that mode and text would sit on the bare image. |
| **A class or ascendancy not in the manifest** (a newer data pin than the art, such as a class the art pin does not have) | Fallback for that item only. The Start page's stack leaves that class out and shows the classes that have a medallion, because the art pin can lag the data pin until M4-01; with none, it shows its `plus` tile. |

## Credit and disclaimer

The exact disclaimer sentence from ADR 0004, "theory-craft is a fan-made tool, not affiliated with or
endorsed by Grinding Gear Games.", appears wherever class art is shown.

| Where | Copy | Style |
|---|---|---|
| Start page, under the Early version notice (asset mode only) | "Class art © Grinding Gear Games, from Path of Building's game files. theory-craft is a fan-made tool, not affiliated with or endorsed by Grinding Gear Games." and the link "About" | `caption`, `text.muted`, link underlined |
| Class and ascendancy steps, under the grid (asset mode only) | "Art © Grinding Gear Games. theory-craft is a fan-made tool, not affiliated with or endorsed by Grinding Gear Games." and the link "About" | `caption`, `text.muted` |
| About → Credits → Grinding Gear Games | "Path of Exile 2 and its game art are the property of Grinding Gear Games. Game art shown in theory-craft (class and ascendancy art, passive tree, gem and slot images) comes from the files published by Path of Building and is used in a free fan tool. theory-craft is not affiliated with or endorsed by Grinding Gear Games." | as today |
| About → Version → Game art | "Class art pob-0ed218c5 · loaded" / "Not loaded (simplified graphics)" | as today |
| `public/art/pob-<sha8>/NOTICE-ASSETS.md` | The About credit, the source repository and commit, and "These images are not covered by theory-craft's licence." | Markdown |

The credit lines sit in normal page flow below the content, never over the art and never as a
watermark on it.
