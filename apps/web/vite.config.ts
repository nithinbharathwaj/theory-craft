import react from "@vitejs/plugin-react";
import { execFileSync } from "node:child_process";
import { existsSync, readFileSync, readdirSync } from "node:fs";
import { defineConfig } from "vitest/config";

import { engineDataDir, engineManifestSha256 } from "./scripts/engineData.ts";

function appVersion(): string {
  const pkg: unknown = JSON.parse(readFileSync(new URL("./package.json", import.meta.url), "utf8"));
  if (
    typeof pkg === "object" &&
    pkg !== null &&
    "version" in pkg &&
    typeof pkg.version === "string"
  ) {
    return pkg.version;
  }
  throw new Error("package.json has no version");
}

function appCommit(): string {
  if (process.env.TC_COMMIT !== undefined) return process.env.TC_COMMIT;
  try {
    return execFileSync("git", ["rev-parse", "--short=8", "HEAD"], { encoding: "utf8" }).trim();
  } catch {
    return "unknown";
  }
}

function builtClassArt(): string[] {
  const dir = new URL("./public/art/", import.meta.url);
  if (!existsSync(dir)) return [];
  return readdirSync(dir, { withFileTypes: true })
    .filter((entry) => entry.isDirectory() && /^pob-[0-9a-f]{8}$/.test(entry.name))
    .filter((entry) => existsSync(new URL(`${entry.name}/manifest.json`, dir)))
    .map((entry) => entry.name);
}

export default defineConfig({
  base: process.env.TC_BASE_PATH ?? "/",
  plugins: [react()],
  define: {
    __APP_VERSION__: JSON.stringify(appVersion()),
    __APP_COMMIT__: JSON.stringify(appCommit()),
    __CLASS_ART_DIRS__: JSON.stringify(builtClassArt()),
    __ENGINE_DATA_DIR__: JSON.stringify(engineDataDir()),
    __ENGINE_MANIFEST_SHA256__: JSON.stringify(engineManifestSha256()),
  },
  test: {
    environment: "jsdom",
    include: ["src/**/*.test.{ts,tsx}", "scripts/**/*.test.ts"],
    setupFiles: ["src/test/setup.ts"],
    restoreMocks: true,
    css: { include: [/\.css\?raw$/] },
  },
});
