import { describe, expect, it } from "vitest";

import type { PlannerImport } from "../../engine/contract.ts";
import { MECHANIC_MESSAGES } from "../../engine/mechanics.ts";
import { PLANNER_IMPORT, WITCH } from "../../test/fakeEngine.ts";
import { defaultBuildName, reviewPlanner, shortFileName } from "./plannerReview.ts";

const NO_WARNINGS: PlannerImport["warnings"] = {
  unknown_passives: [],
  unknown_gems: [],
  ascendancy: null,
  disconnected: [],
  unsupported: [],
  replaced_invalid_utf8: false,
};

function planner(
  warnings: Partial<PlannerImport["warnings"]> = {},
  rest: Partial<PlannerImport> = {},
): PlannerImport {
  return { ...PLANNER_IMPORT, ...rest, warnings: { ...NO_WARNINGS, ...warnings } };
}

const texts = (rows: readonly { readonly text: string }[]) => rows.map((row) => row.text);

describe("defaultBuildName", () => {
  it.each<[string, string | null, string | null, string]>([
    [
      "the file's name, trimmed and without control characters",
      " Lightning\u0007 Monk ",
      "x.build",
      "Lightning Monk",
    ],
    [
      "the file name without its extension and tree suffix",
      null,
      "Lightning Monk [0.4].build",
      "Lightning Monk",
    ],
    ["the file name when the name is blank", "  ", "Plan.JSON", "Plan"],
    ["the fallback when both are empty", "", ".build", "Imported build"],
    ["the fallback for pasted text", null, null, "Imported build"],
  ])("picks %s", (_, name, fileName, expected) => {
    expect(defaultBuildName(name, fileName)).toBe(expected);
  });

  it("cuts a long name to 80 characters", () => {
    expect(defaultBuildName("a".repeat(81), null)).toBe("a".repeat(80));
  });
});

describe("shortFileName", () => {
  it("keeps a name of 48 characters", () => {
    const name = `${"a".repeat(42)}.build`;
    expect(shortFileName(name)).toBe(name);
  });

  it("cuts a longer name in the middle and keeps its extension", () => {
    expect(shortFileName(`${"a".repeat(43)}.build`)).toBe(`${"a".repeat(41)}….build`);
  });
});

describe("reviewPlanner", () => {
  it("calls a file with no warnings fully matched and counts what came in", () => {
    const review = reviewPlanner(planner(), [WITCH]);

    expect(review).toMatchObject({
      verdict: "clean",
      verdictText: "Everything in the file was matched.",
      needsLook: [],
    });
    expect(review.verdictCaption).toBeUndefined();
    expect(texts(review.cameIn)).toEqual([
      "2 passives allocated",
      "1 skill group, 1 gem",
      "1 passive note",
    ]);
    expect(review.cameIn[1]?.detail).toEqual({ kind: "lines", items: ["Arc · no supports"] });
  });

  it("points to the info rows when only info rows are present", () => {
    const review = reviewPlanner(
      planner({ ascendancy: { kind: "missing" }, replaced_invalid_utf8: true }),
      [WITCH],
    );

    expect(review.verdict).toBe("clean");
    expect(review.verdictCaption).toBe("See 2 items under Needs a look.");
    expect(texts(review.needsLook)).toEqual([
      "The file doesn't name an ascendancy, so the class was guessed from the passives: Witch.",
      "Some text in the file wasn't valid UTF-8. Unreadable characters were replaced with �.",
    ]);
  });

  it("lists each kind of warning once, before the info rows, and counts only warning rows", () => {
    const review = reviewPlanner(
      planner({
        unknown_passives: ["nope", "nil", "nope"],
        unknown_gems: ["Metadata/Items/Gems/Gone"],
        ascendancy: { kind: "unknown", id: "Witch9" },
        disconnected: [
          { node_id: 56216, name: "Attribute", kind: "attribute", string_id: "intelligence21" },
          { node_id: 7, name: null, kind: null, string_id: null },
        ],
        unsupported: ["tree.allocate_from_radius"],
        replaced_invalid_utf8: true,
      }),
      [WITCH],
    );

    expect(review.verdictText).toBe("Most of the file was matched. 5 things to check.");
    expect(review.needsLook.map((row) => [row.tone, row.text])).toEqual([
      ["warning", "2 passives aren't in this passive tree"],
      ["warning", "1 gem isn't recognised"],
      ["warning", "2 passives aren't connected to the class start, so they weren't allocated"],
      [
        "warning",
        "Some passives use tree rules theory-craft doesn't model yet, so which passives stay allocated may differ from Path of Building",
      ],
      [
        "warning",
        "The file's ascendancy isn't one theory-craft knows, so the class was guessed from the passives: Witch.",
      ],
      [
        "info",
        "Some text in the file wasn't valid UTF-8. Unreadable characters were replaced with �.",
      ],
    ]);
    const [passives, gems, disconnected, unsupported] = review.needsLook;
    expect(passives?.detail).toEqual({
      kind: "ids",
      items: [
        { text: "nope", count: 2 },
        { text: "nil", count: 1 },
      ],
    });
    expect(gems?.caption).toBe(
      "A skill whose main gem isn't recognised is left out with its supports.",
    );
    expect(disconnected?.caption).toBe("Their notes are kept.");
    expect(disconnected?.detail).toMatchObject({
      kind: "nodes",
      items: [
        { node_id: 56216, noteKept: true },
        { node_id: 7, noteKept: false },
      ],
    });
    expect(unsupported?.detail).toEqual({
      kind: "lines",
      items: [MECHANIC_MESSAGES.get("tree.allocate_from_radius")],
    });
    expect(texts(review.cameIn)[0]).toBe("0 passives allocated");
  });

  it("words a single disconnected passive in the singular and keeps no note caption", () => {
    const review = reviewPlanner(
      planner(
        { disconnected: [{ node_id: 7, name: "Small", kind: "small", string_id: "s" }] },
        { file_passives: 3, notes: [] },
      ),
      [WITCH],
    );

    expect(review.verdictText).toBe("Most of the file was matched. 1 thing to check.");
    expect(review.needsLook[0]).toMatchObject({
      text: "1 passive isn't connected to the class start, so it wasn't allocated",
    });
    expect(review.needsLook[0]?.caption).toBeUndefined();
    expect(texts(review.cameIn)).toEqual([
      "2 passives allocated",
      "1 skill group, 1 gem",
      "0 passive notes",
    ]);
  });

  it("says nothing was recognised when no passive was allocated and no skill came in", () => {
    const review = reviewPlanner(
      planner({ unknown_passives: ["nope"] }, { file_passives: 0, groups: [], notes: [] }),
      [WITCH],
    );

    expect(review.verdict).toBe("nothing");
    expect(review.verdictText).toBe("Nothing in this file was recognised.");
    expect(texts(review.cameIn)).toEqual([
      "0 passives allocated",
      "0 skill groups, 0 gems",
      "0 passive notes",
    ]);
    expect(review.cameIn[1]?.detail).toBeUndefined();
  });

  it("counts a skill group's supports after its active gem", () => {
    const [arc] = PLANNER_IMPORT.groups[0]?.gems ?? [];
    if (arc === undefined) throw new Error("fixture has no gem");
    const support = { ...arc, name_spec: "Elemental Focus" };
    const review = reviewPlanner(
      planner({}, { groups: [{ gems: [arc, support] }, { gems: [arc, support, support] }] }),
      [WITCH],
    );

    expect(review.cameIn[1]).toMatchObject({
      text: "2 skill groups, 5 gems",
      detail: { kind: "lines", items: ["Arc · 1 support", "Arc · 2 supports"] },
    });
  });
});
