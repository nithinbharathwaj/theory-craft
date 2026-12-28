import { z } from "zod";

import { dataUrl } from "../../engine/dataUrl.ts";

const FILE = z.string().regex(/^[a-z0-9_-]+\.[0-9a-f]{16}\.webp$/);
const SIZE = z.number().int().positive();

const ScalesSchema = z.object({ width: SIZE, height: SIZE, full: FILE, half: FILE.optional() });

const SpriteSchema = z.object({
  x: z.number().int().nonnegative(),
  y: z.number().int().nonnegative(),
  w: SIZE,
  h: SIZE,
});

export const AssetManifestSchema = z.object({
  schema: z.literal("assets-manifest.v1"),
  pob: z.object({
    repo: z.string(),
    commit: z.string().regex(/^[0-9a-f]{40}$/),
    treeVersion: z.string(),
  }),
  credit: z.string(),
  atlases: z.record(
    z.string(),
    ScalesSchema.extend({ sprites: z.record(z.string(), SpriteSchema) }),
  ),
  images: z.record(z.string(), ScalesSchema),
  treeAssets: z.record(z.string(), z.string()),
  sources: z.record(z.string(), z.string()),
});

export type AssetManifest = z.infer<typeof AssetManifestSchema>;

/** Which of a file's scales to load: `full` or, where the package has one, `half`. */
export type AssetScale = "full" | "half";

/** The groups of the package: the passive tree, the gem icons and PoB's UI images. */
export type AssetGroup = "tree" | "gems" | "ui";

export interface AssetImage {
  readonly url: string;
  /** The full-scale size in pixels; a half-scale file is half of it, rounded up. */
  readonly width: number;
  readonly height: number;
}

export interface AssetSprite {
  /** The atlas image the sprite is cut from. */
  readonly atlas: AssetImage;
  /** The sprite's rectangle in full-scale atlas pixels. */
  readonly x: number;
  readonly y: number;
  readonly w: number;
  readonly h: number;
}

export interface AssetPackage {
  /** The served directory, `pob-<sha8>-<sha12>`. */
  readonly directory: string;
  readonly credit: string;
  /** A sprite by its name in PoB's tables (a node icon, a frame, a gem icon), or `undefined`. */
  readonly sprite: (group: AssetGroup, name: string, scale?: AssetScale) => AssetSprite | undefined;
  /** An image by its name in its group (`icon_amulet`, a tree connector asset), or `undefined`. */
  readonly image: (group: AssetGroup, name: string, scale?: AssetScale) => AssetImage | undefined;
}

/** Return the manifest path, relative to the base path, of a package directory. */
export function assetManifestPath(directory: string): string {
  return `assets/${directory}/assets-manifest.json`;
}

type Scales = z.infer<typeof ScalesSchema>;

/**
 * Build the URL helpers of a manifest served from `directory`. A missing half scale falls back to
 * full.
 */
export function createAssetPackage(
  manifest: AssetManifest,
  directory: string,
  base?: string,
): AssetPackage {
  const resolve = (scales: Scales, scale: AssetScale): AssetImage => {
    const file = scale === "half" ? (scales.half ?? scales.full) : scales.full;
    return {
      url: dataUrl(`assets/${directory}/${file}`, base).href,
      width: scales.width,
      height: scales.height,
    };
  };
  const sprites = new Map<
    string,
    { readonly atlas: Scales; readonly sprite: z.infer<typeof SpriteSchema> }
  >();
  for (const [key, atlas] of Object.entries(manifest.atlases)) {
    const group = key.slice(0, key.indexOf("/"));
    for (const [name, sprite] of Object.entries(atlas.sprites)) {
      sprites.set(`${group}\n${name}`, { atlas, sprite });
    }
  }
  const imageKey = (group: AssetGroup, name: string) =>
    group === "tree" ? (manifest.treeAssets[name] ?? `tree/${name}`) : `${group}/${name}`;
  return {
    directory,
    credit: manifest.credit,
    sprite: (group, name, scale = "full") => {
      const found = sprites.get(`${group}\n${name}`);
      return found === undefined
        ? undefined
        : { atlas: resolve(found.atlas, scale), ...found.sprite };
    },
    image: (group, name, scale = "full") => {
      const scales = manifest.images[imageKey(group, name)];
      return scales === undefined ? undefined : resolve(scales, scale);
    },
  };
}

export interface LoadAssetsDeps {
  /** The installed package directory, `pob-<sha8>-<sha12>`, or `null` when none was fetched. */
  readonly directory: string | null;
  readonly fetchJson: (url: URL) => Promise<unknown>;
  readonly base?: string;
}

/**
 * Load the asset package's manifest. Return `undefined`, which means fallback mode, when no
 * package was fetched, the manifest cannot be read or is invalid, or it is of another pin.
 */
export async function loadAssetPackage({
  directory,
  fetchJson,
  base,
}: LoadAssetsDeps): Promise<AssetPackage | undefined> {
  if (directory === null) return undefined;
  let body: unknown;
  try {
    body = await fetchJson(dataUrl(assetManifestPath(directory), base));
  } catch {
    return undefined;
  }
  const parsed = AssetManifestSchema.safeParse(body);
  if (!parsed.success) return undefined;
  const ofPin = directory.startsWith(`pob-${parsed.data.pob.commit.slice(0, 8)}-`);
  return ofPin ? createAssetPackage(parsed.data, directory, base) : undefined;
}
