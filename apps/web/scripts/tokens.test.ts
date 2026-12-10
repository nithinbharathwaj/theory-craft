import { describe, expect, it } from "vitest";

import { cssName, flattenTokens, renderCss, renderTs } from "./tokens.ts";

const document = {
  color: {
    $type: "color",
    ink: { "950": { $value: "#090807" } },
    surface: { canvas: { $value: "{color.ink.950}" } },
  },
  font: {
    family: { $type: "fontFamily", ui: { $value: ["Source Sans 3", "sans-serif"] } },
  },
  effect: { noise: { $type: "string", $value: "svg recipe; not css" } },
  motion: {
    duration: {
      $type: "duration",
      fast: { $value: "90ms" },
      base: { $value: "140ms" },
    },
    easing: { $type: "cubicBezier", standard: { $value: [0.2, 0, 0, 1] } },
  },
  contrast: { surfaces: ["color.surface.canvas"] },
};

describe("flattenTokens", () => {
  it("resolves aliases and skips the contrast group and prose recipes", () => {
    const tokens = flattenTokens(document);

    expect(tokens.map((t) => [t.path, t.value])).toEqual([
      ["color.ink.950", "#090807"],
      ["color.surface.canvas", "#090807"],
      ["font.family.ui", ["Source Sans 3", "sans-serif"]],
      ["motion.duration.fast", "90ms"],
      ["motion.duration.base", "140ms"],
      ["motion.easing.standard", [0.2, 0, 0, 1]],
    ]);
  });

  it("rejects an alias cycle", () => {
    const cyclic = { a: { $type: "color", b: { $value: "{a.c}" }, c: { $value: "{a.b}" } } };

    expect(() => flattenTokens(cyclic)).toThrow("alias cycle");
  });

  it("rejects an alias to an unknown token", () => {
    const dangling = { a: { $type: "color", b: { $value: "{a.missing}" } } };

    expect(() => flattenTokens(dangling)).toThrow("aliases unknown a.missing");
  });
});

describe("renderCss", () => {
  const css = renderCss(flattenTokens(document), "@generated test");

  it("names variables by path with the tc prefix and renders list values as CSS", () => {
    expect(cssName("color.surface.raised")).toBe("--tc-color-surface-raised");
    expect(css).toContain('  --tc-font-family-ui: "Source Sans 3", sans-serif;');
    expect(css).toContain("  --tc-motion-easing-standard: cubic-bezier(0.2, 0, 0, 1);");
  });

  it("zeroes only the durations above fast under reduced motion", () => {
    const reduced = css.slice(css.indexOf("@media (prefers-reduced-motion: reduce)"));

    expect(reduced).toContain("--tc-motion-duration-base: 0ms;");
    expect(reduced).not.toContain("--tc-motion-duration-fast");
  });
});

describe("renderTs", () => {
  it("emits colours as 0xRRGGBB numbers keyed without the color prefix", () => {
    const ts = renderTs(flattenTokens(document), "@generated test");

    expect(ts).toContain('  "surface.canvas": 0x090807,');
    expect(ts).not.toContain("font.family");
  });
});
