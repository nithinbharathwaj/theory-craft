import { describe, expect, it } from "vitest";

import { nextLod, type Lod } from "./lod.ts";

const at = (px: number): number => px / 37;

describe("nextLod", () => {
  it.each<[string, Lod, number, Lod]>([
    ["atlas below its upward switch", 0, at(4.39), 0],
    ["atlas at its upward switch", 0, at(4.41), 1],
    ["region above its downward switch", 1, at(3.61), 1],
    ["region below its downward switch", 1, at(3.59), 0],
    ["cluster jumping straight to close", 2, at(40), 3],
    ["close dropping straight to atlas", 3, at(1), 0],
    ["close holding inside the band", 3, at(29), 3],
  ])("keeps or switches the %s", (_, current, scale, expected) => {
    expect(nextLod(current, scale)).toBe(expected);
  });
});
