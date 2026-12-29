import { describe, expect, it } from "vitest";

import { parseSupportUrl } from "./supportUrl.ts";

describe("parseSupportUrl", () => {
  it.each([
    ["unset", undefined, undefined],
    ["blank", "  ", undefined],
    ["not a URL", "support me", undefined],
    ["plain http", "http://example.test/support", undefined],
    ["https", "https://example.test/support", "https://example.test/support"],
  ])("reads a %s value", (_name, raw, expected) => {
    expect(parseSupportUrl(raw)).toBe(expected);
  });
});
