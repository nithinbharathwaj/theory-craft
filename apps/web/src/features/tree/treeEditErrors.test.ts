import { describe, expect, it } from "vitest";

import { EngineError } from "../../engine/EngineError.ts";
import { OP_FAULTS } from "../../engine/contract.ts";
import {
  EDIT_FAILED,
  ENGINE_CRASHED,
  FAULT_MESSAGES,
  describeTreeEditFailure,
  isExpectedTreeEditFailure,
} from "./treeEditErrors.ts";
import { TreeXmlError } from "./treeOps.ts";

describe("describeTreeEditFailure", () => {
  it.each(OP_FAULTS)("explains the refused edit fault %s in its own words", (fault) => {
    const refused = new EngineError({ source: "build", error: { kind: "InvalidOp", fault } });

    expect(describeTreeEditFailure(refused)).toBe(FAULT_MESSAGES[fault]);
  });

  it.each<[string, unknown, string]>([
    ["a crashed engine", new EngineError({ source: "worker", kind: "crashed" }), ENGINE_CRASHED],
    ["a timed-out engine", new EngineError({ source: "worker", kind: "timeout" }), EDIT_FAILED],
    [
      "a build error that is not a refused edit",
      new EngineError({ source: "build", error: { kind: "Corrupt" } }),
      EDIT_FAILED,
    ],
    ["XML the ops could not be applied to", new TreeXmlError("no spec"), EDIT_FAILED],
    ["an unexpected error", new TypeError("bug"), EDIT_FAILED],
  ])("gives %s the generic copy it needs", (_, error, want) => {
    expect(describeTreeEditFailure(error)).toBe(want);
  });

  it("expects engine and XML failures but not other errors", () => {
    expect(isExpectedTreeEditFailure(new EngineError({ source: "worker", kind: "crashed" }))).toBe(
      true,
    );
    expect(isExpectedTreeEditFailure(new TreeXmlError("no spec"))).toBe(true);
    expect(isExpectedTreeEditFailure(new TypeError("bug"))).toBe(false);
  });
});
