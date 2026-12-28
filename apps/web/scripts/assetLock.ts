import { existsSync, readFileSync } from "node:fs";

import { type LockedFile, parseLockedFiles } from "./fetch-locked.ts";

export const ASSET_LOCK = "assets.lock.json";
export const ASSET_LOCK_FILE = new URL(`../${ASSET_LOCK}`, import.meta.url);
export const PUBLIC_ASSETS = new URL("../public/assets/", import.meta.url);
export const MANIFEST = "assets-manifest.json";

export interface AssetLock {
  /**
   * The served directory, `pob-<sha8>-<sha12>`: the data pin's commit and the archive's sha256, so
   * a package with other bytes at the same pin is never mistaken for the installed one.
   */
  readonly directory: string;
  /** The package archive, pinned by sha256. */
  readonly archive: LockedFile;
}

/** Parse `assets.lock.json`: one archive named for its pin's commit and its own sha256. */
export function parseAssetLock(document: unknown): AssetLock {
  if (typeof document !== "object" || document === null || !("pob" in document)) {
    throw new Error(`${ASSET_LOCK} has no pob pin`);
  }
  const { pob } = document;
  if (typeof pob !== "object" || pob === null || !("commit" in pob)) {
    throw new Error(`${ASSET_LOCK} pob has no commit`);
  }
  const { commit } = pob;
  if (typeof commit !== "string" || !/^[0-9a-f]{40}$/.test(commit)) {
    throw new Error(`${ASSET_LOCK} pob commit is not a commit id`);
  }
  const [archive, ...rest] = parseLockedFiles(document, ASSET_LOCK);
  if (archive === undefined || rest.length > 0) {
    throw new Error(`${ASSET_LOCK} must list exactly one archive`);
  }
  const directory = `pob-${commit.slice(0, 8)}-${archive.sha256.slice(0, 12)}`;
  if (archive.path !== `theory-craft-assets-${directory}.tar.zst`) {
    throw new Error(`${ASSET_LOCK} archive ${archive.path} is not the one of ${directory}`);
  }
  return { directory, archive };
}

/**
 * Return the asset package directory of the lock, `pob-<sha8>-<sha12>`, if `pnpm assets:fetch`
 * installed it, or `null`.
 */
export function builtAssetsDirectory(
  lock: URL = ASSET_LOCK_FILE,
  assets: URL = PUBLIC_ASSETS,
): string | null {
  const { directory } = parseAssetLock(JSON.parse(readFileSync(lock, "utf8")));
  return existsSync(new URL(`${directory}/${MANIFEST}`, assets)) ? directory : null;
}
