# Asset package

The game art the app shows in **asset mode**: the passive tree's sprites and connectors, the gem
icons, and Path of Building's UI images. It follows ADR 0004 §5: built by our own code from the
pinned PoB commit, never committed to this repository, published as a GitHub Release, pinned by
sha256 and fetched at build time. Without it the app runs in fallback mode.

## Pin

The package is built from the **data pin**, `harness/pob.lock.toml` (commit and `tree_version`),
not from the class art lock. The engine's tree data comes from that pin's tree version (`1_0` at
`868135ae`), and the renderer must draw the same nodes with the same icon names, so the art must
come from the same tree. The art pin `0ed218c5` has no `1_0` tree at all.

Class art keeps its own pipeline and lock ([class-art.md](class-art.md)) for now. Moving it into
the package is a separate change.

## Inputs

All read with `git cat-file` at the pinned commit, so the checkout's working tree never matters.

| Group | Source | What is read |
|---|---|---|
| Tree atlases | `src/TreeData/<v>/tree.lua` `spriteCoords` | Each WebP atlas it names (`skills`, `frame`, `group-background`, `mastery-effect-active`, `background`, `background-<class>`) and each sprite's rectangle |
| Tree connectors | `tree.lua` `assets` | Each asset name's PNG (`Character_orbit_*`, `CharacterAscendancy_orbit_*`, `CharacterPlanned_orbit_*`) |
| Gem icons | `src/Data/Skills/SkillAssets.lua` `ddsCoords` | The `gem-icons_*` texture arrays (BC1 and RGBA8) and each icon's layer |
| UI images | `src/Assets/*.png` | Every PNG: passive and item headers, separators, slot icons `icon_<slot>`, frames |

`tree.lua` and `SkillAssets.lua` are generated, literal-only Lua files. `tc_datagen::assets::read_literal`
reads them as data: `return` and nested tables of strings, numbers and booleans. Nothing is evaluated,
and any other construct fails the build with its line. A tree version whose `ddsCoords` is not empty
(the older DDS tree format, `0_5` and before) fails the build too.

Not included: the gem backgrounds (`gem-backgrounds_*`, about 25 MB of tooltip art no screen uses) and
`src/Assets/*.dds.zst` (monster categories).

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
  since the tree atlases are redistributed from its repository;
- WebP files named `<group>-<name>[-half].<sha256 first 16 hex>.webp`.

| Group | Full scale | Half scale |
|---|---|---|
| Tree atlases | PoB's WebP, byte for byte | Re-encoded, lossy quality 85 |
| Tree connectors | Lossy quality 85 | Lossy quality 85 |
| Gem icons | One grid atlas per array, at most 4,096 px wide, cells in layer order, lossy quality 85 | The same grid halved |
| UI images | Lossless | None |

Half scale is the alpha-weighted mean of each 2×2 block; it feeds the tree's LOD 1 and 2
([tree-style.md §6](tree-style.md)). A sprite's half-scale rectangle is its full one divided by 2.

### Measured at `868135ae`

316 files, 20 MB unpacked: tree 14.8 MB, gem icons 2.4 MB, UI images 1.7 MB. The archive is 18.7 MB.
Two tree atlases exceed 4,096 px at full scale (`group-background` 4,000 × 2,000 is within it;
`background-witch` is 4,500 × 3,000); the renderer uses their half scale where a GPU limits textures
to 4,096.

### `assets-manifest.json`

```json
{
  "schema": "assets-manifest.v1",
  "pob": { "repo": "PathOfBuildingCommunity/PathOfBuilding-PoE2", "commit": "868135ae…", "treeVersion": "1_0" },
  "credit": "Art © Grinding Gear Games",
  "atlases": {
    "tree/skills": {
      "width": 1176, "height": 1606,
      "full": "tree-skills.a1b2….webp", "half": "tree-skills-half.c3d4….webp",
      "sprites": { "Art/2DArt/SkillIcons/passives/LightningDamagenode.png": { "x": 0, "y": 0, "w": 49, "h": 49 } }
    },
    "gems/gem-icons_64_64_BC1": { "…": "…" }
  },
  "images": {
    "tree/Character_orbit_normal1": { "width": 1333, "height": 1333, "full": "…", "half": "…" },
    "ui/icon_amulet": { "width": 16, "height": 16, "full": "…" }
  },
  "treeAssets": { "Orbit1Normal": "tree/Character_orbit_normal1" },
  "sources": { "src/TreeData/1_0/skills.webp": "<sha256>" }
}
```

- Sprites are keyed by the names PoB's tables use, so a node's `icon`, a `nodeOverlay` frame name or a
  skill's gem `icon` finds its sprite directly.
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

The Pages build always fetches it, and fails without it. The service worker does not precache it:
like the class art, each file is cached on first view
([maintainers.md, Deployment](../../maintainers.md#deployment)).

## Tree mapping at `1_0`

This replaces the `0_5` sources of [tree-style.md §9](tree-style.md#9-asset-mode-mapping); the
renderer's layers are unchanged.

| Element | Package source |
|---|---|
| Background | `tree/background` → `Background2` (tiled) |
| Ascendancy regions and class start art | `tree/background-<class>` → `class<Class>:Class<n>` |
| Tree backdrop | `tree/group-background` → `BGTree` / `BGTreeActive` |
| Node icons | `tree/skills`, keyed by `node.icon`. `1_0` has no separate disabled atlas: PoB draws the same icon in every state and the frame shows the state |
| Frames | `tree/frame`, keyed by the `nodeOverlay` names |
| Group centre art and notable effect art | `tree/mastery-effect-active`, keyed by `activeEffectImage` |
| Edges | `images` through `treeAssets` |
| Tooltip headers | `ui/*passiveheader{left,middle,right}` |
| Item headers, separators and slot icons | `ui/itemsheader*`, `ui/itemsseparator*`, `ui/icon_<slot>` |
