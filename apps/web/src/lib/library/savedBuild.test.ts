import { describe, expect, it } from "vitest";

import { type SavedBuild, parseSavedBuild } from "./savedBuild.ts";

const IMPORTED: SavedBuild = {
  id: "i1",
  origin: "import",
  input: { format: "code", text: "eJw" },
  createdAt: 1,
  updatedAt: 2,
};

const NEW: SavedBuild = {
  id: "n1",
  origin: "new",
  name: "Fire witch",
  character: { className: "Witch", ascendancyName: null, level: 1 },
  input: { format: "xml", text: "<PathOfBuilding2/>" },
  createdAt: 1,
  updatedAt: 1,
};

const PLANNER: SavedBuild = { ...IMPORTED, input: NEW.input, name: "Plan", from: "planner" };

describe("parseSavedBuild", () => {
  it.each([
    ["an imported build", IMPORTED],
    ["a build imported from a planner file", PLANNER],
    ["a new build", NEW],
  ])("accepts %s", (_, record) => {
    expect(parseSavedBuild(structuredClone(record))).toEqual(record);
  });

  it.each([
    ["nothing stored", undefined],
    ["an unknown origin", { ...IMPORTED, origin: "pob" }],
    ["an unknown input format", { ...IMPORTED, input: { format: "json", text: "{}" } }],
    ["a new build without its character", { ...NEW, character: undefined }],
    ["an extra field", { ...IMPORTED, result: {} }],
    ["an empty id", { ...IMPORTED, id: "" }],
    ["an import from an unknown kind of file", { ...PLANNER, from: "code" }],
  ])("rejects %s", (_, value) => {
    expect(parseSavedBuild(value)).toBeUndefined();
  });
});
