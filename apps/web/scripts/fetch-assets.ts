import { readFile } from "node:fs/promises";

import { ASSET_LOCK_FILE, MANIFEST, PUBLIC_ASSETS, parseAssetLock } from "./assetLock.ts";
import { installPackage, unpackPackage } from "./assetPackage.ts";
import { fetchLocked, readJson } from "./fetch-locked.ts";

const lock = parseAssetLock(await readJson(ASSET_LOCK_FILE));
const cacheDir = new URL("../../../.cache/assets/", import.meta.url);
await fetchLocked([lock.archive], cacheDir, { timeoutMs: 600_000 });
const files = unpackPackage(await readFile(new URL(lock.archive.path, cacheDir)), lock.directory);
if (!files.has(MANIFEST)) throw new Error(`${lock.archive.path} has no ${MANIFEST}`);
await installPackage(files, PUBLIC_ASSETS, lock.directory);
console.log(`assets: ${String(files.size)} files in public/assets/${lock.directory}/`);
