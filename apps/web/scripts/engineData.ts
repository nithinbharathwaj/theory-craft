import { createHash } from "node:crypto";
import { existsSync, readFileSync, readdirSync } from "node:fs";

export const DATA_ROOT = new URL("../../../data/", import.meta.url);

export function engineDataDir(root: URL = DATA_ROOT): string {
  const dirs = readdirSync(root, { withFileTypes: true })
    .filter((entry) => entry.isDirectory() && /^pob-[0-9a-f]{8}$/.test(entry.name))
    .filter((entry) => existsSync(new URL(`${entry.name}/manifest.json`, root)))
    .map((entry) => entry.name);
  const [only, ...others] = dirs;
  if (only === undefined || others.length > 0) {
    throw new Error(
      `${root.href} must hold exactly one pob-<sha8> data directory, found ${String(dirs.length)}`,
    );
  }
  return only;
}

/** The hex SHA-256 of the data directory's manifest.json, which the app checks before loading. */
export function engineManifestSha256(root: URL = DATA_ROOT): string {
  const manifest = readFileSync(new URL(`${engineDataDir(root)}/manifest.json`, root));
  return createHash("sha256").update(manifest).digest("hex");
}

export function servedEngineDataDir(root: URL = DATA_ROOT): string {
  return `${engineDataDir(root)}-${engineManifestSha256(root).slice(0, 12)}`;
}
