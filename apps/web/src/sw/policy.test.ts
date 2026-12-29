import { describe, expect, it } from "vitest";

import { type RequestInfo, parsePrecache, reusable, routeFor, staleCaches } from "./policy.ts";

const SCOPE = "https://example.test/theory-craft/";

function get(path: string, mode: RequestMode = "cors"): RequestInfo {
  return { method: "GET", mode, url: new URL(path, SCOPE).href };
}

describe("routeFor", () => {
  it.each([
    ["an app route navigation gets the shell", get("b/b1/tree", "navigate"), "shell"],
    ["the base path navigation gets the shell", get("", "navigate"), "shell"],
    ["a file navigation goes to the network", get("fonts/cinzel/OFL.txt", "navigate"), "network"],
    ["a bundle asset is served from the cache", get("assets/index-abc.js"), "cached"],
    ["engine data is served from the cache", get("data/pob-1/manifest.json"), "cached"],
    ["game art is cached on first view", get("art/pob-1/witch.webp", "no-cors"), "art"],
    [
      "the asset package is cached on first view",
      get("assets/pob-868135ae-1f6bac8cef2d/tree-skills.0123456789abcdef.webp", "no-cors"),
      "art",
    ],
    ["the precache list always comes from the network", get("precache.json"), "network"],
    ["another origin goes to the network", get("https://other.test/x.js"), "network"],
    ["a path outside the scope goes to the network", get("/elsewhere/a.js"), "network"],
    ["a POST goes to the network", { ...get("assets/a.js"), method: "POST" }, "network"],
  ] as const)("%s", (_name, request, route) => {
    expect(routeFor(request, SCOPE)).toBe(route);
  });
});

describe("parsePrecache", () => {
  it("returns a list of paths unchanged", () => {
    expect(parsePrecache(["index.html", "assets/a.js"])).toEqual(["index.html", "assets/a.js"]);
  });

  it.each([
    ["is not a list", { files: [] }],
    ["holds a non-string", ["index.html", 3]],
  ])("rejects a body that %s", (_name, body) => {
    expect(() => parsePrecache(body)).toThrow("precache.json is not a list of paths");
  });
});

describe("staleCaches", () => {
  it("lists this app's other versions and leaves foreign caches alone", () => {
    expect(
      staleCaches(["theory-craft-aaa", "theory-craft-bbb", "other-app"], "theory-craft-bbb"),
    ).toEqual(["theory-craft-aaa"]);
  });
});

describe("reusable", () => {
  it.each([
    ["a hashed bundle asset", "assets/index-Ca6M8Ghb.js", true],
    ["a content-addressed data file", "data/pob-868135ae/gems.280cb0b4f111be6f.jsonl", true],
    [
      "the data manifest, which can change under its name",
      "data/pob-868135ae/manifest.json",
      false,
    ],
    ["the shell", "index.html", false],
    ["a font", "fonts/cinzel/Cinzel-wght.ttf", false],
  ] as const)("%s is %s", (_name, path, expected) => {
    expect(reusable(path)).toBe(expected);
  });
});
