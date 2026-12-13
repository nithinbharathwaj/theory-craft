// @vitest-environment node
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { pathToFileURL } from "node:url";
import { afterEach, describe, expect, it } from "vitest";

import { builtArtDirectory, pinnedCommit } from "./artLock.ts";

const COMMIT = "0ed218c5477844352ee8b1465ae895a64245a6e1";
const roots: string[] = [];

function repo(built: readonly string[]): { lock: URL; art: URL } {
  const root = mkdtempSync(join(tmpdir(), "tc-art-"));
  roots.push(root);
  writeFileSync(join(root, "art.lock.json"), JSON.stringify({ pob: { commit: COMMIT } }));
  for (const name of built) {
    mkdirSync(join(root, "art", name), { recursive: true });
    writeFileSync(join(root, "art", name, "manifest.json"), "{}");
  }
  return {
    lock: pathToFileURL(join(root, "art.lock.json")),
    art: pathToFileURL(`${join(root, "art")}/`),
  };
}

afterEach(() => {
  for (const root of roots.splice(0)) rmSync(root, { recursive: true, force: true });
});

describe("pinnedCommit", () => {
  it("reads the art lock's commit", () => {
    expect(pinnedCommit({ pob: { commit: COMMIT } })).toBe(COMMIT);
  });

  it.each([
    ["no pin", {}, /has no pob pin/],
    ["no commit", { pob: {} }, /has no commit/],
    ["a short commit", { pob: { commit: "0ed218c5" } }, /is not a commit id/],
  ])("throws for %s", (_, lock, error) => {
    expect(() => pinnedCommit(lock)).toThrow(error);
  });
});

describe("builtArtDirectory", () => {
  it("names the built directory of the art pin, whatever else was built", () => {
    const { lock, art } = repo(["pob-11111111", "pob-0ed218c5"]);

    expect(builtArtDirectory(lock, art)).toBe("pob-0ed218c5");
  });

  it("is null when the art pin was not built", () => {
    const { lock, art } = repo(["pob-11111111"]);

    expect(builtArtDirectory(lock, art)).toBeNull();
  });
});
