# Asset package

The game art the app shows in **asset mode**: the passive tree's sprites and connectors, the gem
icons, and Path of Building's UI images. It follows ADR 0004 §5: built by our own code from the
pinned PoB commit, never committed to this repository, published as a GitHub Release, pinned by
sha256 and fetched at build time. Without it the app runs in fallback mode.

## Pin

The package is built from the **data pin**, `harness/pob.lock.toml` (commit and `tree_version`),
not from the class art lock. The engine's tree data comes from that pin's tree version (`1_0` at
`60e8e7c4b`), and the renderer must draw the same nodes with the same icon names, so the art must
come from the same tree. The art pin `0ed218c5` has no `1_0` tree at all.

Class art keeps its own pipeline and lock ([class-art.md](class-art.md)) for now. Moving it into
the package is a separate change.

## Inputs

All read with `git cat-file` at the pinned commit, so the checkout's working tree never matters.

| Group | Source | What is read |
|---|---|---|
| Tree art | `src/TreeData/<v>/tree.lua` `ddsCoords` | Each zstd DDS texture array it names (`skills`, `group-background`, `ascendancy-background`, `mastery-active-effect`, `jewel-sockets`, `legion`, `oils`; BC1, BC7 and RGBA8) and each name's place in it |
| Tree connectors | `tree.lua` `assets` | Each asset name's PNG (`Character_orbit_*`, `CharacterAscendancy_orbit_*`, `CharacterPlanned_orbit_*`) |
| Gem icons | `src/Data/Skills/SkillAssets.lua` `ddsCoords` | The `gem-icons_*` texture arrays (BC1 and RGBA8) and each icon's layer |
| UI images | `src/Assets/*.png` | Every PNG: passive and item headers, separators, slot icons `icon_<slot>`, frames |

`tree.lua` and `SkillAssets.lua` are generated, literal-only Lua files. `tc_datagen::assets::read_literal`
reads them as data: `return` and nested tables of strings, numbers and booleans. Nothing is evaluated,
and any other construct fails the build with its line. A `tree.lua` with a non-empty `spriteCoords`
(WebP atlases, as at `868135ae`) fails the build too.

In `ddsCoords`, a name maps to a layer of its array, counted from 1, or to an `[x, y, w, h, layer]`
rectangle of one.

Not included:

- the `skills-disabled_*` arrays: every name in them is also in the `skills_*` array of the same
  size, which wins the lookup by name;
- the gem backgrounds (`gem-backgrounds_*`, tooltip art no screen uses);
- `src/Assets/*.dds.zst` (monster categories).

## Output

`cargo xtask assets` writes `target/assets/theory-craft-assets-pob-<sha8>-<sha12>.tar.zst`, where
`<sha8>` is the pin's commit and `<sha12>` the first 12 hex digits of the archive's own sha256. The
same name, `pob-<sha8>-<sha12>`, is the release tag (`assets-pob-<sha8>-<sha12>`) and the directory
the site serves at `<base path>/assets/pob-<sha8>-<sha12>/`. Release tags can never be moved or
deleted, so a package whose bytes change at the same pin (a codec bump, an encoder change) is always
published under a new name, and an installed package is never mistaken for another. The archive
holds plain files with no directory, so its sha256 does not depend on the name:

- `assets-manifest.json`;
- `NOTICE-ASSETS.md`: the credit, the ADR 0004 disclaimer, the source repository and commit,
  "These images are not covered by theory-craft's MIT licence.", and Path of Building's MIT notice,
  since the tree art is redistributed from its repository;
- WebP files named `<group>-<name>[-half].<sha256 first 16 hex>.webp`.

| Group | Full scale | Half scale |
|---|---|---|
| Tree and gem texture arrays | Grid atlases of each array's named layers, cells in layer order, lossy quality 85 | The same grid halved |
| Tree connectors | Lossy quality 85 | Lossy quality 85 |
| UI images | Lossless | None |

An atlas is at most 4,096 × 4,096 px, unless a single layer is larger. An array whose layers do not
fit one atlas is split into pages `<name>-1`, `<name>-2`, …; otherwise its atlas is `<name>`, where
`<name>` is the array's file name without `.dds.zst`.

Half scale is the alpha-weighted mean of each 2×2 block; it feeds the tree's LOD 1 and 2
([tree-style.md §6](tree-style.md)). A sprite's half-scale rectangle is its full one divided by 2.

### Measured at `60e8e7c4b`

369 files, 40.2 MB unpacked: tree 35.6 MB, gem icons 2.5 MB, UI images 1.7 MB. The archive is
38.7 MB. No atlas or image is wider or taller than 4,096 px at full scale.

### `assets-manifest.json`

```json
{
  "schema": "assets-manifest.v1",
  "pob": { "repo": "PathOfBuildingCommunity/PathOfBuilding-PoE2", "commit": "60e8e7c4…", "treeVersion": "1_0" },
  "credit": "Art © Grinding Gear Games",
  "atlases": {
    "tree/skills_128_128_BC1": {
      "width": 4096, "height": 1920,
      "full": "tree-skills_128_128_bc1.a1b2….webp", "half": "tree-skills_128_128_bc1-half.c3d4….webp",
      "sprites": { "Art/2DArt/SkillIcons/passives/AcolyteofChayula/AcolyteOfChayulaBreachWalk.dds": { "x": 128, "y": 0, "w": 128, "h": 128 } }
    },
    "tree/ascendancy-background_1500_1500_BC7-1": { "…": "…" },
    "gems/gem-icons_64_64_BC1": { "…": "…" }
  },
  "images": {
    "tree/Character_orbit_normal1": { "width": 1333, "height": 1333, "full": "…", "half": "…" },
    "ui/icon_amulet": { "width": 16, "height": 16, "full": "…" }
  },
  "treeAssets": { "CharacterOrbit9Normal": "tree/Character_orbit_normal1" },
  "sources": { "src/TreeData/1_0/skills_64_64_BC1.dds.zst": "<sha256>" }
}
```

- Sprites are keyed by the names PoB's tables use, so a node's `icon`, a `nodeOverlay` frame name or a
  skill's gem `icon` finds its sprite directly, whichever atlas holds it.
- `treeAssets` maps each `tree.lua` asset name to its image.
- `sources` lists every input with its sha256.

The app reads it with `src/ui/assets/package.ts`: `sprite(group, name, scale)` and
`image(group, name, scale)` return URLs built from the base path, or `undefined`, which means
that item falls back.

## Reproducible

Every step after reading the inputs uses integer arithmetic: BC1/BC7 decoding, the 2×2 downscale,
grid packing, WebP encoding (`image-webp`), the tar headers (fixed mode, owner and time, entries in
name order) and zstd. The same inputs and `Cargo.lock` give the same archive bytes on any platform.
`cargo xtask assets --check` rebuilds and compares.

## Release and lock

1. `cargo xtask assets` prints the archive's sha256. Put it in `apps/web/assets.lock.json`, whose
   `pob` must equal the data pin and whose one file must be the archive of that pin with its release
   URL (an xtask test checks both).
2. The `assets` workflow runs on every change to the package's code or pins: it builds the archive
   twice and requires both builds to match the lock.
3. Run by hand on `main`, the same workflow publishes the archive as the release
   `assets-pob-<sha8>-<sha12>`. A release that already exists must hold the same bytes.

On a data pin bump, or any change that alters the package's bytes, the lock is bumped in the same
change, and the release is published after it merges.

## Fetch and fallback

`pnpm assets:fetch` downloads the archive into `.cache/assets/`, refuses any other sha256
(`scripts/fetch-locked.ts`, as for fonts and class art), unpacks it and replaces
`public/assets/pob-<sha8>-<sha12>/` (gitignored). Only plain file names are accepted.

The Vite build sets `__ASSETS_DIR__` to the lock's `pob-<sha8>-<sha12>` when that directory holds a
manifest, else `null`, so a stale package from an older lock is never used. `loadAssetPackage`
returns `undefined`, which is fallback mode, when the directory is `null`, the manifest cannot be
fetched, does not validate, or is of another pin. Contributors, unit tests and
the `visual:fallback` suite never fetch the package.

## Tree mapping at `1_0`

This replaces the `0_5` sources of [tree-style.md §9](tree-style.md#9-asset-mode-mapping); the
renderer's layers are unchanged.

Look up each sprite with `sprite("tree", name)`; the array in the second column is where it comes
from.

| Element | Array: name |
|---|---|
| Class and ascendancy art | `ascendancy-background_1500`: `Classes<name>`, from the class's or ascendancy's `background.image` |
| Tree backdrop | `ascendancy-background_4008`: `BGTree`, `BGTreeActive` |
| Node icons | `skills`: `node.icon` |
| Frames | `group-background`: the `nodeOverlay` names |
| Group centre art | `group-background`: the group's `background.image` |
| Masteries and notable effect art | `mastery-active-effect`: `activeEffectImage` |
| Jewel art | `jewel-sockets`: the unique's title or the jewel's base name |
| Timeless jewel art and nodes | `legion` |
| Anointment oils | `oils` |
| Edges | `images` through `treeAssets` |
| Tooltip headers | `ui/*passiveheader{left,middle,right}` |
| Item headers, separators and slot icons | `ui/itemsheader*`, `ui/itemsseparator*`, `ui/icon_<slot>` |
