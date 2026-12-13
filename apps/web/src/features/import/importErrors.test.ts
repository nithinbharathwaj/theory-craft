import { describe, expect, it } from "vitest";

import type { EngineFailure } from "../../engine/EngineError.ts";
import type { BuildFormat } from "../../engine/contract.ts";
import {
  CALCULATION_FAILED,
  ENGINE_DATA_FAILED,
  NOT_DECODABLE,
  NOT_READABLE_XML,
  TOO_COMPLEX,
  describeImportFailure,
  detectFormat,
} from "./importErrors.ts";

describe("describeImportFailure", () => {
  it.each<[string, EngineFailure, BuildFormat, string]>([
    ["a corrupt code", { source: "build", error: { kind: "Corrupt" } }, "code", NOT_DECODABLE],
    [
      "XML that is not a PoB2 build",
      { source: "build", error: { kind: "NotABuild" } },
      "xml",
      NOT_READABLE_XML,
    ],
    [
      "a code over the limit",
      { source: "build", error: { kind: "CodeTooLarge", len: 3_000_000, max: 2 * 1024 * 1024 } },
      "code",
      "This build is too large to import (over 2 MB).",
    ],
    [
      "a tree version the build reader refuses",
      { source: "build", error: { kind: "UnsupportedTreeVersion" } },
      "code",
      "This build uses a passive tree version theory-craft doesn't support; it currently supports passive tree 0_5. If the build is older, open it in the current Path of Building, convert the tree, then export it again. If it's newer, support is coming.",
    ],
    [
      "an active tree older than the data's",
      {
        source: "calc",
        error: { kind: "InvalidBuild", build: { kind: "TreeUnavailable", version: "0_4" } },
      },
      "code",
      "This build uses passive tree 0_4, and theory-craft currently supports passive tree 0_5. Open it in the current Path of Building, convert the tree, then export it again.",
    ],
    [
      "an active tree newer than the data's",
      {
        source: "calc",
        error: { kind: "InvalidBuild", build: { kind: "TreeUnavailable", version: "1_0" } },
      },
      "xml",
      "This build uses passive tree 1_0, and theory-craft currently supports passive tree 0_5. Support for passive tree 1_0 is coming.",
    ],
    [
      "an active tree newer by its minor version",
      {
        source: "calc",
        error: { kind: "InvalidBuild", build: { kind: "TreeUnavailable", version: "0_6" } },
      },
      "code",
      "This build uses passive tree 0_6, and theory-craft currently supports passive tree 0_5. Support for passive tree 0_6 is coming.",
    ],
    [
      "an active tree version that does not read as major_minor",
      {
        source: "calc",
        error: { kind: "InvalidBuild", build: { kind: "TreeUnavailable", version: "beta" } },
      },
      "code",
      "This build uses passive tree beta, and theory-craft currently supports passive tree 0_5. If the build is older, open it in the current Path of Building, convert the tree, then export it again. If it's newer, support is coming.",
    ],
    [
      "an inactive spec on a tree the data does not have",
      {
        source: "calc",
        error: { kind: "InvalidBuild", build: { kind: "InactiveSpecTree", index: 1 } },
      },
      "code",
      "Another passive tree in this build uses a tree version theory-craft doesn't support; it currently supports passive tree 0_5. Open the build in the current Path of Building, convert or delete that tree, then export it again.",
    ],
    [
      "an invalid build that is not about the tree",
      { source: "calc", error: { kind: "InvalidBuild", build: { kind: "UnknownAscendancy" } } },
      "code",
      CALCULATION_FAILED,
    ],
    [
      "an import budget overrun",
      {
        source: "build",
        error: { kind: "BudgetExceeded", stage: "import.xml", counter: "XmlNodes" },
      },
      "xml",
      TOO_COMPLEX,
    ],
    [
      "a build error this version does not know",
      { source: "build", error: { kind: "Other", message: "new" } },
      "code",
      NOT_DECODABLE,
    ],
    [
      "game data that did not load",
      { source: "data", error: { kind: "MissingFile", message: "constants file is missing" } },
      "code",
      ENGINE_DATA_FAILED,
    ],
    [
      "a budget overrun",
      { source: "calc", error: { kind: "BudgetExceeded", stage: "pools", counter: "Iterations" } },
      "code",
      CALCULATION_FAILED,
    ],
    [
      "a timeout",
      { source: "worker", kind: "timeout" },
      "xml",
      "The calculation took longer than 10 seconds and was stopped.",
    ],
  ])("explains %s", (_, failure, format, expected) => {
    expect(describeImportFailure(failure, format, "0_5")).toBe(expected);
  });
});

describe("describeImportFailure without engine info", () => {
  it.each<[string, EngineFailure, string]>([
    [
      "a tree version the build reader refuses",
      { source: "build", error: { kind: "UnsupportedTreeVersion" } },
      "This build uses a passive tree version theory-craft doesn't support. If the build is older, open it in the current Path of Building, convert the tree, then export it again. If it's newer, support is coming.",
    ],
    [
      "an active tree the data does not have",
      {
        source: "calc",
        error: { kind: "InvalidBuild", build: { kind: "TreeUnavailable", version: "0_4" } },
      },
      "This build uses passive tree 0_4, which theory-craft doesn't support. If the build is older, open it in the current Path of Building, convert the tree, then export it again. If it's newer, support is coming.",
    ],
    [
      "an inactive spec on a tree the data does not have",
      {
        source: "calc",
        error: { kind: "InvalidBuild", build: { kind: "InactiveSpecTree", index: 0 } },
      },
      "Another passive tree in this build uses a tree version theory-craft doesn't support. Open the build in the current Path of Building, convert or delete that tree, then export it again.",
    ],
  ])("explains %s without naming a supported tree", (_, failure, expected) => {
    expect(describeImportFailure(failure, "code", undefined)).toBe(expected);
  });
});

describe("detectFormat", () => {
  it.each([
    ["", undefined],
    ["   \n", undefined],
    ["  <PathOfBuilding2>", "xml"],
    ["eJyzCQjyD8nILEpVSMsvUkjOSSwuVkjO", "code"],
  ])("detects %j as %s", (text, expected) => {
    expect(detectFormat(text)).toBe(expected);
  });
});
