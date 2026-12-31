// @vitest-environment node
import { describe, expect, it } from "vitest";

import { readClasses } from "./classData.ts";
import { emptyFixtures, readCharacter, sliceFixtures } from "./fixtures.ts";
import { readPobCommit } from "./pobLock.ts";

const POB_COMMIT = readPobCommit();

describe("readClasses", () => {
  it("reads every class and ascendancy of the committed data, leaving out index 0", () => {
    const classes = readClasses(POB_COMMIT);

    expect(classes).toHaveLength(10);
    expect(classes.flatMap((c) => c.ascendancies)).toHaveLength(27);
    expect(classes.find((c) => c.name === "Witch")).toEqual({
      id: 1,
      name: "Witch",
      base: { str: 7, dex: 7, int: 15 },
      startNode: 54447,
      ascendancies: [
        { index: 1, internalId: "Witch1", name: "Infernalist", startNode: 32699, replaces: null },
        { index: 2, internalId: "Witch2", name: "Blood Mage", startNode: 59822, replaces: null },
        { index: 3, internalId: "Witch3", name: "Lich", startNode: 23710, replaces: null },
        {
          index: 4,
          internalId: "Witch3b",
          name: "Abyssal Lich",
          startNode: 23710,
          replaces: "Lich",
        },
      ],
    });
  });

  it("rejects a commit whose data is not committed", () => {
    expect(() => readClasses("ffffffff00000000000000000000000000000000")).toThrow();
  });
});

describe("readCharacter", () => {
  it("reads the class, no ascendancy and the level of each empty fixture", () => {
    const fixtures = emptyFixtures();

    expect(fixtures).toHaveLength(25);
    expect(readCharacter({ id: "empty-witch-l50", golden: "empty-witch-l50" })).toEqual({
      className: "Witch",
      ascendancyName: null,
      level: 50,
    });
    expect(readCharacter({ id: "empty-duelist-l50", golden: "empty-duelist-l50" })).toEqual({
      className: "Duelist",
      ascendancyName: null,
      level: 50,
    });
    expect(fixtures.map(readCharacter).every((c) => c.ascendancyName === null)).toBe(true);
  });
});

describe("emptyFixtures", () => {
  it("leaves out the ascendancy fixtures", () => {
    const ids = emptyFixtures().map((f) => f.id);

    expect(ids).toContain("empty-witch-l1");
    expect(ids).not.toContain("empty-witch-lich-l1");
  });
});

describe("sliceFixtures", () => {
  it("lists the fixtures of the M1-23-smoke slice in file order", () => {
    expect(sliceFixtures("M1-23-smoke").map((f) => f.id)).toEqual([
      "custom-defences-monk-l50",
      "tree-life-witch-l90",
      "tree-armour-defense-tactician-l90",
      "tree-charms-shaman-l90",
      "empty-warrior-l1",
    ]);
  });

  it("throws for a slice that does not exist", () => {
    expect(() => sliceFixtures("M0-00-missing")).toThrow();
  });
});
