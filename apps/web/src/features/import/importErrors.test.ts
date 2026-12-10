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
      "an old tree version",
      { source: "build", error: { kind: "UnsupportedTreeVersion" } },
      "code",
      "This build uses a passive tree version that isn't supported. Only 0_5 is supported. Open it in Path of Building and convert the tree, then export again.",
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
