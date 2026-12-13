import { ART_LOCK, ART_LOCK_FILE, pinnedCommit } from "./artLock.ts";
import { fetchLocked, parseLockedFiles, readJson } from "./fetch-locked.ts";

const lock = await readJson(ART_LOCK_FILE);
const cacheDir = new URL(
  `../../../.cache/pob-art/${pinnedCommit(lock).slice(0, 8)}/`,
  import.meta.url,
);
await fetchLocked(parseLockedFiles(lock, ART_LOCK), cacheDir, { timeoutMs: 600_000 });
