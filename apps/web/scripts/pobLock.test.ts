// @vitest-environment node
import { describe, expect, it } from "vitest";

import { lockedCommit } from "./pobLock.ts";

const COMMIT = "0ed218c5477844352ee8b1465ae895a64245a6e1";

describe("lockedCommit", () => {
  it("reads the commit key", () => {
    const text = `schema = "pob-lock.v1"\npob_commit = "${"f".repeat(40)}"\ncommit = "${COMMIT}"\n`;
    expect(lockedCommit(text)).toBe(COMMIT);
  });

  it.each([
    ["no commit", `schema = "pob-lock.v1"\n`],
    ["a short commit", `commit = "0ed218c5"\n`],
    ["an unquoted commit", `commit = ${COMMIT}\n`],
  ])("throws for %s", (_, text) => {
    expect(() => lockedCommit(text)).toThrow(/has no 40-digit commit/);
  });
});
