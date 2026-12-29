import { createHash } from "node:crypto";
import { existsSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
import { join, relative, sep } from "node:path";
import type { Plugin } from "vite";

import { isGameArt } from "../src/sw/gameArt.ts";

const SHELL = "index.html";
export const VERSION_PLACEHOLDER = "__THEORY_CRAFT_PRECACHE_VERSION__";

function cached(path: string): boolean {
  return (
    !path.endsWith(".map") &&
    !path.endsWith("README.md") &&
    !isGameArt(path) &&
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

export function precacheVersion(files: ReadonlyMap<string, string | Uint8Array>): string {
  const hash = createHash("sha256");
  for (const path of [...files.keys()].sort()) {
    hash
      .update(path)
      .update("\0")
      .update(files.get(path) ?? "")
      .update("\0");
  }
  return hash.digest("hex").slice(0, 16);
}

export function inlineVersion(code: string, version: string): string {
  if (!code.includes(VERSION_PLACEHOLDER)) {
    throw new Error(`sw.js has no ${VERSION_PLACEHOLDER} to replace`);
  }
  return code.replaceAll(VERSION_PLACEHOLDER, version);
}

export function precachePlugin(): Plugin {
  let publicDir = "";
  let version: string | undefined;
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
      const contents = new Map<string, string | Uint8Array>();
      for (const path of entries) {
        const output = bundle[path];
        if (output !== undefined) {
          contents.set(path, output.type === "chunk" ? output.code : output.source);
        } else if (existsSync(join(publicDir, path))) {
          contents.set(path, readFileSync(join(publicDir, path)));
        } else {
          this.error(`precache entry ${path} is neither in the bundle nor in public/`);
        }
      }
      version = precacheVersion(contents);
      this.emitFile({ type: "asset", fileName: "precache.json", source: JSON.stringify(entries) });
    },
    writeBundle(options) {
      if (version === undefined || options.dir === undefined) {
        this.error("the precache version was not computed");
      }
      const sw = join(options.dir, "sw.js");
      writeFileSync(sw, inlineVersion(readFileSync(sw, "utf8"), version));
    },
  };
}
