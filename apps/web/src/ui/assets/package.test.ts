import { describe, expect, it } from "vitest";

import { type AssetManifest, createAssetPackage, loadAssetPackage } from "./package.ts";

const COMMIT = "868135ae474ee4014a32e3bd6a4a1d7a6e1ad4e9";
const BASE = "/theory-craft/";
const DIR = "pob-868135ae-1f6bac8cef2d";
const ROOT = new URL("/theory-craft/assets/pob-868135ae-1f6bac8cef2d/", globalThis.location.href)
  .href;

const MANIFEST: AssetManifest = {
  schema: "assets-manifest.v1",
  pob: { repo: "o/r", commit: COMMIT, treeVersion: "1_0" },
  credit: "Art © Grinding Gear Games",
  atlases: {
    "tree/skills": {
      width: 100,
      height: 50,
      full: "tree-skills.0123456789abcdef.webp",
      half: "tree-skills-half.0123456789abcdef.webp",
      sprites: { "Art/a.png": { x: 1, y: 2, w: 3, h: 4 } },
    },
    "gems/gem-icons_64_64_BC1": {
      width: 64,
      height: 64,
      full: "gems-gem-icons_64_64_bc1.0123456789abcdef.webp",
      sprites: { "Art/b.dds": { x: 0, y: 0, w: 64, h: 64 } },
    },
  },
  images: {
    "tree/Character_orbit_normal1": {
      width: 8,
      height: 8,
      full: "tree-character_orbit_normal1.0123456789abcdef.webp",
      half: "tree-character_orbit_normal1-half.0123456789abcdef.webp",
    },
    "ui/icon_amulet": { width: 16, height: 16, full: "ui-icon_amulet.0123456789abcdef.webp" },
  },
  treeAssets: { Orbit1Normal: "tree/Character_orbit_normal1" },
  sources: {},
};

describe("createAssetPackage", () => {
  const assets = createAssetPackage(MANIFEST, DIR, BASE);

  it("resolves sprites by group and name under the base path", () => {
    expect(assets.sprite("tree", "Art/a.png", "half")).toEqual({
      atlas: { url: `${ROOT}tree-skills-half.0123456789abcdef.webp`, width: 100, height: 50 },
      x: 1,
      y: 2,
      w: 3,
      h: 4,
    });
    expect(assets.sprite("gems", "Art/b.dds", "half")?.atlas.url).toBe(
      `${ROOT}gems-gem-icons_64_64_bc1.0123456789abcdef.webp`,
    );
    expect(assets.sprite("gems", "Art/a.png")).toBeUndefined();
  });

  it("resolves images by tree asset name or file name", () => {
    expect(assets.image("tree", "Orbit1Normal")?.url).toBe(
      `${ROOT}tree-character_orbit_normal1.0123456789abcdef.webp`,
    );
    expect(assets.image("tree", "Character_orbit_normal1", "half")?.url).toBe(
      `${ROOT}tree-character_orbit_normal1-half.0123456789abcdef.webp`,
    );
    expect(assets.image("ui", "icon_amulet", "half")?.url).toBe(
      `${ROOT}ui-icon_amulet.0123456789abcdef.webp`,
    );
    expect(assets.image("ui", "icon_belt")).toBeUndefined();
  });
});

describe("loadAssetPackage", () => {
  const load = (directory: string | null, answer: () => Promise<unknown>) => {
    const urls: string[] = [];
    const result = loadAssetPackage({
      directory,
      base: BASE,
      fetchJson: (url) => {
        urls.push(url.href);
        return answer();
      },
    });
    return { urls, result };
  };

  it("loads the manifest of the installed package", async () => {
    const { urls, result } = load(DIR, () => Promise.resolve(MANIFEST));
    expect((await result)?.directory).toBe(DIR);
    expect(urls).toEqual([`${ROOT}assets-manifest.json`]);
  });

  it.each([
    ["no package was fetched", null, () => Promise.resolve(MANIFEST)],
    ["the request fails", DIR, () => Promise.reject(new Error("404"))],
    ["the manifest is invalid", DIR, () => Promise.resolve({ schema: "other" })],
    [
      "the manifest is of another pin",
      "pob-00000000-1f6bac8cef2d",
      () => Promise.resolve(MANIFEST),
    ],
  ])("falls back when %s", async (_, directory, answer) => {
    expect(await load(directory, answer).result).toBeUndefined();
  });
});
