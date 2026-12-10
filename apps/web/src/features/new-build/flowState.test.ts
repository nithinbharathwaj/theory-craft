import { describe, expect, it } from "vitest";

import { WITCH } from "../../test/fakeEngine.ts";
import { attributeLine, cleanName, findAscendancy, parseLevel, slug } from "./flowState.ts";

describe("slug", () => {
  it.each([
    ["Blood Mage", "blood-mage"],
    ["Acolyte of Chayula", "acolyte-of-chayula"],
    ["Witch", "witch"],
  ])("writes %s as %s", (name, expected) => {
    expect(slug(name)).toBe(expected);
  });
});

describe("parseLevel", () => {
  it.each([
    ["1", 1],
    ["100", 100],
    [" 50 ", 50],
    ["0", undefined],
    ["101", undefined],
    ["1.5", undefined],
    ["", undefined],
    ["1e2", undefined],
  ])("reads %j as %s", (text, expected) => {
    expect(parseLevel(text)).toBe(expected);
  });
});

describe("cleanName", () => {
  it("drops control characters and trims", () => {
    expect(cleanName("  My\u0007 build\n", "Witch build")).toBe("My build");
  });

  it("uses the default when nothing is left", () => {
    expect(cleanName(" \t", "Witch build")).toBe("Witch build");
  });
});

describe("findAscendancy", () => {
  it("resolves a slug, Decide later, and nothing else", () => {
    expect(findAscendancy(WITCH, "abyssal-lich")).toMatchObject({ internalId: "Witch3b" });
    expect(findAscendancy(WITCH, "later")).toBe("later");
    expect(findAscendancy(WITCH, "titan")).toBeUndefined();
  });
});

describe("attributeLine", () => {
  it("names every attribute tied for the highest", () => {
    const line = attributeLine({ ...WITCH, base: { str: 11, dex: 7, int: 11 } });

    expect(line.focus).toBe("Strength and Intelligence");
    expect(line.spoken).toBe("Strength 11, Dexterity 7, Intelligence 11");
    expect(line.parts.map((p) => p.top)).toEqual([true, false, true]);
  });
});
