import { fetchLocked, parseLockedFiles, readJson } from "./fetch-locked.ts";

const LOCK = "art.lock.json";
const lockFile = new URL(`../${LOCK}`, import.meta.url);

function pinnedCommit(document: unknown): string {
  if (typeof document !== "object" || document === null || !("pob" in document)) {
    throw new Error(`${LOCK} has no pob pin`);
  }
  const { pob } = document;
  if (typeof pob !== "object" || pob === null || !("commit" in pob)) {
    throw new Error(`${LOCK} pob has no commit`);
  }
  const { commit } = pob;
  if (typeof commit !== "string" || !/^[0-9a-f]{40}$/.test(commit)) {
    throw new Error(`${LOCK} pob commit is not a commit id`);
  }
  return commit;
}

const lock = await readJson(lockFile);
const cacheDir = new URL(
  `../../../.cache/pob-art/${pinnedCommit(lock).slice(0, 8)}/`,
  import.meta.url,
);
await fetchLocked(parseLockedFiles(lock, LOCK), cacheDir, { timeoutMs: 600_000 });
