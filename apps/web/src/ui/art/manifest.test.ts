import { describe, expect, it } from "vitest";

import { ART_BASE, ART_MANIFEST } from "../../test/classArt.ts";
import { createClassArt } from "./manifest.ts";

const art = createClassArt(ART_MANIFEST, ART_BASE);
const WITCH = { kind: "class", name: "Witch" } as const;
const DIR = `${ART_BASE}art/pob-0ed218c5/`;

describe("createClassArt", () => {
  it("artUrl names the file of the asked width under the art directory", () => {
    expect(art.artUrl("card", WITCH, 480)).toBe(`${DIR}witch-card-480.0000000000000002.webp`);
  });

  it("artUrl keys an ascendancy by its internal id, not its name", () => {
    const infernalist = { kind: "ascendancy", internalId: "Witch1", name: "Infernalist" } as const;

    expect(art.artUrl("medallion", infernalist, 96)).toBe(
      `${DIR}infernalist-medallion-96.0000000000000003.webp`,
    );
  });

  it("artSource lists both widths and uses the larger as the src", () => {
    expect(art.artSource("medallion", WITCH)).toEqual({
      src: `${DIR}witch-medallion-192.0000000000000004.webp`,
      srcSet: `${DIR}witch-medallion-96.0000000000000003.webp 96w, ${DIR}witch-medallion-192.0000000000000004.webp 192w`,
    });
  });

  it("has no art for an item the manifest does not list", () => {
    const monk = { kind: "class", name: "Monk" } as const;

    expect(art.artUrl("card", monk, 320)).toBeUndefined();
    expect(art.artSource("card", monk)).toBeUndefined();
  });
});
