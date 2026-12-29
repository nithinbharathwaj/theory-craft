// @vitest-environment node

import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";

import {
  flattenTokens,
  floorsMissingFromContrast,
  offPaletteHexes,
  RUNTIME_SELECTOR,
  cssName,
  renderCss,
  renderTs,
} from "./tokens.ts";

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

function block(css: string, opener: string): string {
  const start = css.indexOf(opener);
  return start < 0 ? "" : css.slice(start, css.indexOf("\n}", start));
}

function rootBlock(css: string): string {
  return block(css, ":root {");
}

describe("renderCss", () => {
  const css = renderCss(flattenTokens(document), "@generated test");

  it("names variables by path with the tc prefix and renders list values as CSS", () => {
    expect(cssName("color.surface.raised")).toBe("--tc-color-surface-raised");
    expect(css).toContain('  --tc-font-family-ui: "Source Sans 3", sans-serif;');
    expect(css).toContain("  --tc-motion-easing-standard: cubic-bezier(0.2, 0, 0, 1);");
  });

  it.each([":root:not([data-motion]) {", ':root[data-motion="reduce"] {'])(
    "zeroes only the durations above fast under %s",
    (selector) => {
      const start = css.indexOf(selector);
      const block = css.slice(start, css.indexOf("}", start));

      expect(start).toBeGreaterThan(0);
      expect(block).toContain("--tc-motion-duration-base: 0ms;");
      expect(block).not.toContain("--tc-motion-duration-fast");
    },
  );

  it("applies the media query only while the in-app switch is unset", () => {
    const media = css.slice(css.indexOf("@media (prefers-reduced-motion: reduce)"));

    expect(media.split("\n")[1]).toBe("  :root:not([data-motion]) {");
  });

  it("declares tokens that read runtime variables on every element, not on the root", () => {
    const runtime = {
      color: { $type: "color", gold: { $value: "#ebb353" } },
      effect: {
        $type: "string",
        spot: { $value: "radial-gradient(at var(--mx) var(--my), var(--tc-color-gold))" },
        edge: { $value: "linear-gradient(var(--tc-color-gold), transparent)" },
      },
      motion: { duration: { $type: "duration", fast: { $value: "90ms" } } },
    };
    const out = renderCss(flattenTokens(runtime), "@generated test");

    expect(rootBlock(out)).not.toContain("--tc-effect-spot");
    expect(rootBlock(out)).toContain("--tc-effect-edge");
    expect(block(out, `${RUNTIME_SELECTOR} {`)).toContain(
      "--tc-effect-spot: radial-gradient(at var(--mx) var(--my), var(--tc-color-gold));",
    );
  });
});

describe("offPaletteHexes", () => {
  const palette = {
    color: { $type: "color", ember: { "400": { $value: "#ef7f2b" } } },
    effect: {
      $type: "string",
      gradient: { accent: { $value: "linear-gradient(#EF7F2B, #123456)" } },
      vignette: { $value: "radial-gradient(#abcdef, #000000)" },
    },
    elevation: { $type: "shadow", lift: { $value: "0 0 4px #fedcba" } },
  };

  it("lists hexes in gradient, aurora, glow and lift tokens that no colour token holds", () => {
    expect(offPaletteHexes(flattenTokens(palette))).toEqual([
      "effect.gradient.accent: #123456",
      "elevation.lift: #fedcba",
    ]);
  });
});

describe("floorsMissingFromContrast", () => {
  it("lists glass and backdrop floors absent from contrast.surfaces", () => {
    const floors = {
      color: {
        $type: "color",
        glass: { panelFloor: { $value: "#26201f" }, floatFloor: { $value: "#2d2b29" } },
        backdrop: { floor: { $value: "#3d2a2a" } },
        surface: { base: { $value: "#181715" } },
      },
      contrast: { surfaces: ["color.glass.panelFloor"] },
    };

    expect(floorsMissingFromContrast(floors, flattenTokens(floors))).toEqual([
      "color.glass.floatFloor",
      "color.backdrop.floor",
    ]);
  });
});

describe("tokens.json", () => {
  const source: unknown = JSON.parse(
    readFileSync(new URL("../../../docs/design/ui/tokens.json", import.meta.url), "utf8"),
  );
  const tokens = flattenTokens(source);

  it("keeps every gradient colour on the palette", () => {
    expect(offPaletteHexes(tokens)).toEqual([]);
  });

  it("lists every glass and backdrop floor in the contrast surfaces", () => {
    expect(floorsMissingFromContrast(source, tokens)).toEqual([]);
  });

  it("declares on the root only tokens whose variables all resolve there", () => {
    const root = rootBlock(renderCss(tokens, "@generated test"));
    const declared = new Set(tokens.map((t) => cssName(t.path)));
    const unresolved = [...root.matchAll(/var\(\s*(--[\w-]+)/g)]
      .map((match) => match[1])
      .filter((name) => name === undefined || !declared.has(name));

    expect(unresolved).toEqual([]);
  });

  it("zeroes the 2.1 durations under the in-app reduced-motion switch", () => {
    const css = renderCss(tokens, "@generated test");
    const reduced = css.slice(css.indexOf(':root[data-motion="reduce"]'));

    for (const name of ["countUp", "sheen", "ring", "shimmer"]) {
      expect(reduced).toContain(`--tc-motion-duration-${name}: 0ms;`);
    }
  });
});

describe("renderTs", () => {
  it("emits colours as 0xRRGGBB numbers keyed without the color prefix", () => {
    const ts = renderTs(flattenTokens(document), "@generated test");

    expect(ts).toContain('  "surface.canvas": 0x090807,');
    expect(ts).not.toContain("font.family");
  });

  it("emits number tokens keyed by their full path", () => {
    const ts = renderTs(
      flattenTokens({ motion: { tree: { $type: "number", zoomStep: { $value: 1.2 } } } }),
      "@generated test",
    );

    expect(ts).toContain('export const NUMBER = {\n  "motion.tree.zoomStep": 1.2,\n} as const;');
  });

  it("rejects a number token whose value is not a number", () => {
    const document = { motion: { tree: { $type: "number", zoomStep: { $value: "1.2" } } } };

    expect(() => renderTs(flattenTokens(document), "@generated test")).toThrow(
      "number motion.tree.zoomStep is not a number",
    );
  });
});
