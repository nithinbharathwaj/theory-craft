import { existsSync, readdirSync } from "node:fs";
import { join, relative, sep } from "node:path";
import type { Plugin } from "vite";

const SHELL = "index.html";

function cached(path: string): boolean {
  return (
    !path.endsWith(".map") &&
    !path.endsWith("README.md") &&
    !path.startsWith("art/") &&
    path !== "precache.json" &&
    path !== "sw.js"
  );
}

export function precacheEntries(
  bundle: readonly string[],
  publicFiles: readonly string[],
): string[] {
  return [...new Set([SHELL, ...bundle, ...publicFiles])].filter(cached).sort();
}

export function listFiles(dir: string): string[] {
  if (!existsSync(dir)) return [];
  return readdirSync(dir, { recursive: true, withFileTypes: true })
    .filter((entry) => entry.isFile())
    .map((entry) => relative(dir, join(entry.parentPath, entry.name)).split(sep).join("/"));
}

export function precachePlugin(): Plugin {
  let publicDir = "";
  return {
    name: "theory-craft-precache",
    apply: "build",
    enforce: "post",
    configResolved(config) {
      publicDir = config.publicDir;
    },
    generateBundle(_options, bundle) {
      const sw = bundle["sw.js"];
      if (sw?.type === "chunk" && sw.imports.length > 0) {
        this.error(`sw.js must be self-contained but imports ${sw.imports.join(", ")}`);
      }
      const entries = precacheEntries(Object.keys(bundle), listFiles(publicDir));
      this.emitFile({ type: "asset", fileName: "precache.json", source: JSON.stringify(entries) });
    },
  };
}
