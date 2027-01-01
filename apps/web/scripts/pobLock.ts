import { readFileSync } from "node:fs";

export const POB_LOCK_FILE = new URL("../../../harness/pob.lock.toml", import.meta.url);

/** Return the commit of the text of `harness/pob.lock.toml`: its `commit` key. */
export function lockedCommit(text: string): string {
  const commit = /^commit\s*=\s*"([0-9a-f]{40})"\s*$/m.exec(text)?.[1];
  if (commit === undefined) throw new Error("harness/pob.lock.toml has no 40-digit commit");
  return commit;
}

/** Return the Path of Building commit the repository's data is pinned to. */
export function readPobCommit(lock: URL = POB_LOCK_FILE): string {
  return lockedCommit(readFileSync(lock, "utf8"));
}
