import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterEach, describe, expect, it } from "vitest";

import { listFiles, precacheEntries } from "./precache.ts";

describe("precacheEntries", () => {
  it("always holds the shell and drops source maps, game art, READMEs and itself", () => {
    expect(
      precacheEntries(
        ["sw.js", "assets/index-a.js", "assets/index-a.js.map", "precache.json"],
        [
          "art/pob-1/witch.webp",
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
