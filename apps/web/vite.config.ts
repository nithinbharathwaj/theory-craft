import react from "@vitejs/plugin-react";
import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { defineConfig } from "vitest/config";

import { builtArtDirectory } from "./scripts/artLock.ts";
import { builtAssetsDirectory } from "./scripts/assetLock.ts";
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

export default defineConfig({
  base: process.env.TC_BASE_PATH ?? "/",
  plugins: [react()],
  define: {
    __APP_VERSION__: JSON.stringify(appVersion()),
    __APP_COMMIT__: JSON.stringify(appCommit()),
    __ASSETS_DIR__: JSON.stringify(builtAssetsDirectory()),
    __CLASS_ART_DIR__: JSON.stringify(builtArtDirectory()),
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
