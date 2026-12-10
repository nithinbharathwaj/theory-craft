import { describe, expect, it } from "vitest";

import { WITCH } from "../../test/fakeEngine.ts";
import type { BuildText, Diagnostic } from "../contract.ts";
import { MAX_CODE_BYTES } from "../contract.ts";
import { createMockEngine, sha256Hex } from "./mockEngine.ts";

const XML = '<?xml version="1.0" encoding="UTF-8"?>\n<PathOfBuilding2>\n</PathOfBuilding2>';
const CODE = "eJyzCQjyD8nILEpVSMsvUkjOSSwuVkjOzytJzSsBAGq-CJU=";
const DIAGNOSTIC: Diagnostic = {
  code: "unparsed-mod",
  severity: "warning",
  message: "1 custom modifier isn't understood and was ignored",
};

async function engine() {
  const data = {
    pobCommit: "0ed218c5",
    treeVersion: "0_5",
    builds: [
      {
        hashes: [await sha256Hex(XML), await sha256Hex(CODE)],
        output: { Life: 683, Unlisted: 7 },
        diagnostics: [DIAGNOSTIC],
      },
    ],
  };
  const requested: string[] = [];
  const impl = createMockEngine({
    fetchJson: (url) => {
      requested.push(url.pathname);
      return Promise.resolve(url.pathname.endsWith("/classes.json") ? [WITCH] : data);
    },
    now: () => 0,
  });
  return { impl, requested };
}

describe("createMockEngine", () => {
  it("load fetches the fixtures from the base path and reports a mock engine", async () => {
    const { impl, requested } = await engine();

    await expect(impl.load()).resolves.toEqual({
      ok: true,
      value: { kind: "mock", pobCommit: "0ed218c5", treeVersion: "0_5" },
    });
    expect(requested).toEqual(["/mock/fixtures.json"]);
  });

  it("classes fetches the class list once from the base path", async () => {
    const { impl, requested } = await engine();

    await expect(impl.classes()).resolves.toEqual({ ok: true, value: [WITCH] });
    await impl.classes();
    expect(requested).toEqual(["/mock/classes.json"]);
  });

  it.each<BuildText>([
    { format: "xml", text: `  ${XML}\n` },
    { format: "code", text: CODE },
  ])("calculate answers a known $format build with its canned result", async (build) => {
    const { impl } = await engine();

    await expect(impl.calculate(build)).resolves.toEqual({
      ok: true,
      value: { output: { Life: 683 }, diagnostics: [DIAGNOSTIC], timings: { totalMs: 0 } },
    });
  });

  it.each<[string, BuildText, unknown]>([
    [
      "a code with characters outside base64",
      { format: "code", text: "not a code!" },
      { kind: "Corrupt" },
    ],
    [
      "a PoE1 build",
      { format: "xml", text: "<PathOfBuilding>\n</PathOfBuilding>" },
      { kind: "NotABuild" },
    ],
    [
      "a code over the size limit",
      { format: "code", text: "A".repeat(MAX_CODE_BYTES + 1) },
      { kind: "CodeTooLarge", len: MAX_CODE_BYTES + 1, max: MAX_CODE_BYTES },
    ],
    [
      "a build with no canned result",
      { format: "code", text: "eJwDAAAAAAE=" },
      { kind: "Unsupported", feature: "content the mock engine has no canned result for" },
    ],
  ])("calculate rejects %s with a typed build error", async (_, build, error) => {
    const { impl } = await engine();

    await expect(impl.calculate(build)).resolves.toEqual({
      ok: false,
      error: { source: "build", error },
    });
  });

  it("calculate accepts a code exactly at the size limit", async () => {
    const { impl } = await engine();

    const reply = await impl.calculate({ format: "code", text: "A".repeat(MAX_CODE_BYTES) });

    expect(reply).toEqual({
      ok: false,
      error: {
        source: "build",
        error: { kind: "Unsupported", feature: "content the mock engine has no canned result for" },
      },
    });
  });
});
