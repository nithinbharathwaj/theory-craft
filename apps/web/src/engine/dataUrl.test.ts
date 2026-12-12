import { describe, expect, it } from "vitest";

import { dataUrl } from "./dataUrl.ts";

describe("dataUrl", () => {
  it.each([
    [
      "/theory-craft/",
      "https://example.org/theory-craft/b/1",
      "https://example.org/theory-craft/samples/index.json",
    ],
    ["/", "http://localhost:5173/about", "http://localhost:5173/samples/index.json"],
    [
      "/theory-craft",
      "https://example.org/theory-craft/",
      "https://example.org/theory-craft/samples/index.json",
    ],
  ])("base %s at %s resolves under the base path", (base, location, expected) => {
    expect(dataUrl("samples/index.json", base, location).href).toBe(expected);
  });

  it.each(["/samples/index.json", "https://evil.example/x.json"])(
    "rejects %s, which would escape the base path",
    (path) => {
      expect(() => dataUrl(path, "/theory-craft/", "https://example.org/")).toThrow(
        "must be relative to the base path",
      );
    },
  );
});
