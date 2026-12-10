import { describe, expect, it } from "vitest";

import { ART_MANIFEST, loadedArtStore } from "../../test/classArt.ts";
import { createArtStore } from "./artStore.tsx";

const COMMIT = "0ed218c5477844352ee8b1465ae895a64245a6e1";

describe("createArtStore", () => {
  it("loads the manifest of the engine's pin from the base path", async () => {
    const urls: string[] = [];
    const store = createArtStore({
      built: ["pob-0ed218c5"],
      base: "/tc/",
      fetchJson: (url) => {
        urls.push(url.pathname);
        return Promise.resolve(ART_MANIFEST);
      },
    });

    await store.getState().load(COMMIT);
    await store.getState().load(COMMIT);

    expect(urls).toEqual(["/tc/art/pob-0ed218c5/manifest.json"]);
    expect(store.getState().loaded?.pob).toBe("0ed218c5");
  });

  it("never requests a manifest the build did not produce", async () => {
    const urls: URL[] = [];
    const store = createArtStore({
      built: [],
      fetchJson: (url) => {
        urls.push(url);
        return Promise.resolve(ART_MANIFEST);
      },
    });

    await store.getState().load(COMMIT);

    expect(urls).toEqual([]);
    expect(store.getState().loaded).toBeUndefined();
  });

  it.each([
    ["the manifest is not valid", { pob: "0ed218c5", items: { "class:Witch": {} } }],
    ["the manifest is of another pin", { ...ART_MANIFEST, pob: "deadbeef" }],
    [
      "a file name could leave the art directory",
      {
        ...ART_MANIFEST,
        items: { "class:Witch": { card: { "320": "../x.webp", "480": "../y.webp" } } },
      },
    ],
  ])("stays in fallback mode when %s", async (_name, manifest) => {
    const store = await loadedArtStore(manifest);

    expect(store.getState().loaded).toBeUndefined();
  });

  it("stays in fallback mode when the manifest cannot be fetched", async () => {
    const store = createArtStore({
      built: ["pob-0ed218c5"],
      fetchJson: () => Promise.reject(new Error("404")),
    });

    await expect(store.getState().load(COMMIT)).resolves.toBeUndefined();
    expect(store.getState().loaded).toBeUndefined();
  });
});
