import { fetchLocked, parseLockedFiles, readJson } from "./fetch-locked.ts";

const lockFile = new URL("../fonts.lock.json", import.meta.url);
const fontsDir = new URL("../public/fonts/", import.meta.url);

const files = parseLockedFiles(await readJson(lockFile), "fonts.lock.json");
await fetchLocked(files, fontsDir, { timeoutMs: 60_000 });
