// @vitest-environment node

import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterEach, describe, expect, it } from "vitest";

import {
  VERSION_PLACEHOLDER,
  inlineVersion,
  listFiles,
  precacheEntries,
  precacheVersion,
} from "./precache.ts";

describe("precacheEntries", () => {
  it("always holds the shell and drops source maps, game art, the asset package, READMEs and itself", () => {
    expect(
      precacheEntries(
        ["sw.js", "assets/index-a.js", "assets/index-a.js.map", "precache.json"],
        [
          "art/pob-1/witch.webp",
          "assets/pob-868135ae-1f6bac8cef2d/assets-manifest.json",
          "fonts/README.md",
          "data/pob-1/manifest.json",
          "assets/index-a.js",
        ],
      ),
    ).toEqual(["assets/index-a.js", "data/pob-1/manifest.json", "index.html"]);
  });
});

describe("listFiles", () => {
  let dir: string | undefined;

  afterEach(() => {
    if (dir !== undefined) rmSync(dir, { recursive: true, force: true });
  });

  it("lists nested files with / separators and no directories", () => {
    dir = mkdtempSync(join(tmpdir(), "precache-"));
    mkdirSync(join(dir, "data", "pob-1"), { recursive: true });
    writeFileSync(join(dir, "data", "pob-1", "manifest.json"), "{}");
    writeFileSync(join(dir, "manifest.webmanifest"), "{}");

    expect(listFiles(dir).sort()).toEqual(["data/pob-1/manifest.json", "manifest.webmanifest"]);
  });

  it("lists nothing for a missing directory", () => {
    expect(listFiles(join(tmpdir(), "precache-missing-dir"))).toEqual([]);
  });
});

describe("precacheVersion", () => {
  const files = new Map([
    ["index.html", "<html>"],
    ["data/a.json", "{}"],
  ]);

  it("ignores the order the files were listed in", () => {
    expect(precacheVersion(new Map([...files].reverse()))).toBe(precacheVersion(files));
  });

  it.each([
    ["a file's content changes", new Map([...files, ["data/a.json", "[]"]])],
    ["a file is added", new Map([...files, ["data/b.json", "{}"]])],
    [
      "a file is renamed",
      new Map([
        ["index.html", "<html>"],
        ["data/c.json", "{}"],
      ]),
    ],
  ])("changes when %s", (_name, changed) => {
    expect(precacheVersion(changed)).not.toBe(precacheVersion(files));
  });
});

describe("inlineVersion", () => {
  it("replaces every placeholder in the worker", () => {
    const code = `a="${VERSION_PLACEHOLDER}";b="x-${VERSION_PLACEHOLDER}"`;

    expect(inlineVersion(code, "abc")).toBe('a="abc";b="x-abc"');
  });

  it("fails when the worker has no placeholder", () => {
    expect(() => inlineVersion("a=1", "abc")).toThrow(VERSION_PLACEHOLDER);
  });

  it("matches the placeholder the service worker source declares", () => {
    const source = readFileSync(new URL("../src/sw/serviceWorker.ts", import.meta.url), "utf8");

    expect(source).toContain(`"${VERSION_PLACEHOLDER}"`);
  });
});
