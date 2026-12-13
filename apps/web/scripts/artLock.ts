import { existsSync, readFileSync } from "node:fs";

export const ART_LOCK = "art.lock.json";
export const ART_LOCK_FILE = new URL(`../${ART_LOCK}`, import.meta.url);
export const PUBLIC_ART = new URL("../public/art/", import.meta.url);

/** Return the Path of Building commit the class art is pinned to in a parsed art lock. */
export function pinnedCommit(document: unknown): string {
  if (typeof document !== "object" || document === null || !("pob" in document)) {
    throw new Error(`${ART_LOCK} has no pob pin`);
  }
  const { pob } = document;
  if (typeof pob !== "object" || pob === null || !("commit" in pob)) {
    throw new Error(`${ART_LOCK} pob has no commit`);
  }
  const { commit } = pob;
  if (typeof commit !== "string" || !/^[0-9a-f]{40}$/.test(commit)) {
    throw new Error(`${ART_LOCK} pob commit is not a commit id`);
  }
  return commit;
}

/**
 * Return the class art directory of the art lock's pin, `pob-<sha8>`, if `cargo xtask class-art`
 * built it, or `null`. The art pin is independent of the data pin.
 */
export function builtArtDirectory(lock: URL = ART_LOCK_FILE, art: URL = PUBLIC_ART): string | null {
  const commit = pinnedCommit(JSON.parse(readFileSync(lock, "utf8")));
  const directory = `pob-${commit.slice(0, 8)}`;
  return existsSync(new URL(`${directory}/manifest.json`, art)) ? directory : null;
}
