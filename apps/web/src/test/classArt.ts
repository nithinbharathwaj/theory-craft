import type { StoreApi } from "zustand";

import { type ArtState, createArtStore } from "../ui/art/artStore.tsx";
import type { ArtManifest } from "../ui/art/manifest.ts";

export const ART_BASE = "http://app.test/tc/";

export function artFiles(slug: string) {
  return {
    card: {
      "320": `${slug}-card-320.0000000000000001.webp`,
      "480": `${slug}-card-480.0000000000000002.webp`,
    },
    medallion: {
      "96": `${slug}-medallion-96.0000000000000003.webp`,
      "192": `${slug}-medallion-192.0000000000000004.webp`,
    },
  };
}

export const ART_MANIFEST: ArtManifest = {
  pob: "0ed218c5",
  credit: "Art © Grinding Gear Games",
  items: {
    "class:Witch": artFiles("witch"),
    "ascendancy:Witch1": artFiles("infernalist"),
  },
};

export async function loadedArtStore(
  manifest: unknown = ART_MANIFEST,
): Promise<StoreApi<ArtState>> {
  const store = createArtStore({
    built: ["pob-0ed218c5"],
    fetchJson: () => Promise.resolve(manifest),
    base: ART_BASE,
  });
  await store.getState().load("0ed218c5477844352ee8b1465ae895a64245a6e1");
  return store;
}
