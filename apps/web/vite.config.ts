import react from "@vitejs/plugin-react";
import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { defineConfig } from "vitest/config";

import { builtArtDirectory } from "./scripts/artLock.ts";
import { builtAssetsDirectory } from "./scripts/assetLock.ts";
import { engineManifestSha256, servedEngineDataDir } from "./scripts/engineData.ts";
import { precachePlugin } from "./scripts/precache.ts";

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
  plugins: [react(), precachePlugin()],
  build: {
    rolldownOptions: {
      input: {
        index: fileURLToPath(new URL("index.html", import.meta.url)),
        sw: fileURLToPath(new URL("src/sw/serviceWorker.ts", import.meta.url)),
      },
      output: {
        entryFileNames: (chunk) => (chunk.name === "sw" ? "sw.js" : "assets/[name]-[hash].js"),
      },
    },
  },
  define: {
    __APP_VERSION__: JSON.stringify(appVersion()),
    __APP_COMMIT__: JSON.stringify(appCommit()),
    __ASSETS_DIR__: JSON.stringify(builtAssetsDirectory()),
    __CLASS_ART_DIR__: JSON.stringify(builtArtDirectory()),
    __ENGINE_DATA_DIR__: JSON.stringify(servedEngineDataDir()),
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
