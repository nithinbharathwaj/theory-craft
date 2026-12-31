import { describe, expect, it } from "vitest";

import type { EngineFailure } from "../../engine/EngineError.ts";
import type { BuildFormat, PlannerFault } from "../../engine/contract.ts";
import {
  CALCULATION_FAILED,
  ENGINE_DATA_FAILED,
  NOT_DECODABLE,
  NOT_READABLE_XML,
  PLANNER_NOT_MATCHED,
  PLANNER_TOO_COMPLEX,
  TOO_COMPLEX,
  byteLimit,
  describeImportFailure,
  describePlannerFailure,
  detectFormat,
  fileKind,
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

describe("describePlannerFailure", () => {
  const planner = (fault: PlannerFault): EngineFailure => ({
    source: "build",
    error: { kind: "InvalidPlanner", fault },
  });

  it.each<[string, EngineFailure, string]>([
    [
      "a file over the limit",
      planner({ kind: "TooLarge", max: 16 * 1024 * 1024 }),
      "This file is too large to import (over 16 MB).",
    ],
    [
      "malformed JSON",
      planner({ kind: "NotJson" }),
      "This file isn't valid JSON, so it can't be read as a planner file. Export it again from the planner you used.",
    ],
    [
      "JSON that is not a build",
      planner({ kind: "NotABuild" }),
      "This file is JSON, but it doesn't hold a build. Choose a .build file from the game's BuildPlanner folder.",
    ],
    [
      "a string over the limit",
      planner({ kind: "TextTooLarge", max: 64 * 1024 }),
      "A name, note or id in this file is longer than 64 KB, so it can't be imported.",
    ],
    ["nesting too deep", planner({ kind: "TooDeep", max: 128 }), PLANNER_TOO_COMPLEX],
    ["too many entries", planner({ kind: "TooManyEntries", max: 8 }), PLANNER_TOO_COMPLEX],
    [
      "a weapon set out of range",
      planner({ kind: "WeaponSet" }),
      "A passive in this file uses a weapon set other than 0 to 3, which theory-craft doesn't support. Change it in the planner you used, then export the file again.",
    ],
    ["an unknown fault", planner({ kind: "Other", message: "new" }), PLANNER_NOT_MATCHED],
    [
      "a build budget overrun",
      {
        source: "build",
        error: { kind: "BudgetExceeded", stage: "import", counter: "ScheduleSteps" },
      },
      PLANNER_TOO_COMPLEX,
    ],
    [
      "running out of memory",
      { source: "build", error: { kind: "OutOfMemory" } },
      PLANNER_TOO_COMPLEX,
    ],
    [
      "a tree the data does not have",
      { source: "build", error: { kind: "UnsupportedTreeVersion" } },
      PLANNER_NOT_MATCHED,
    ],
    [
      "an allocation budget overrun",
      {
        source: "calc",
        error: { kind: "BudgetExceeded", stage: "import", counter: "ScheduleSteps" },
      },
      PLANNER_TOO_COMPLEX,
    ],
    [
      "an invalid tree",
      { source: "calc", error: { kind: "InvalidBuild", build: { kind: "Other", message: "x" } } },
      PLANNER_NOT_MATCHED,
    ],
    [
      "a worker timeout",
      { source: "worker", kind: "timeout" },
      "The calculation took longer than 10 seconds and was stopped.",
    ],
  ])("explains %s", (_, failure, expected) => {
    expect(describePlannerFailure(failure, "0_5")).toBe(expected);
  });
});

describe("byteLimit", () => {
  it.each([
    [4, "1 KB"],
    [1023 * 1024, "1023 KB"],
    [1024 * 1024, "1 MB"],
    [16 * 1024 * 1024, "16 MB"],
  ])("writes %d bytes as %s", (bytes, expected) => {
    expect(byteLimit(bytes)).toBe(expected);
  });
});

describe("detectFormat", () => {
  it.each([
    ["", undefined],
    ["   \n", undefined],
    ["  <PathOfBuilding2>", "xml"],
    ["eJyzCQjyD8nILEpVSMsvUkjOSSwuVkjO", "code"],
    ['\uFEFF {"name": "Plan"}', "planner"],
    ["// a planner file\n[]", "planner"],
    ["/* note */\n\t{", "planner"],
    ["/* note */ <PathOfBuilding2>", "xml"],
    ["// only a comment", "code"],
  ])("detects %j as %s", (text, expected) => {
    expect(detectFormat(text)).toBe(expected);
  });
});

describe("fileKind", () => {
  it.each([
    ["Plan [0.4].build", "planner"],
    ["plan.JSON", "planner"],
    ["build.xml", "text"],
    ["code.TXT", "text"],
    ["build.png", "refused"],
    ["build", "refused"],
  ])("routes %s as %s", (name, expected) => {
    expect(fileKind(name)).toBe(expected);
  });
});
