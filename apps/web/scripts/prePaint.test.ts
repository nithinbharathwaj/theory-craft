// @vitest-environment node

import { readFileSync } from "node:fs";
import { runInNewContext } from "node:vm";
import { describe, expect, it } from "vitest";

const html = readFileSync(new URL("../index.html", import.meta.url), "utf8");
const script = /<script>([\s\S]*?)<\/script>/.exec(html)?.[1] ?? "";

interface Storage {
  getItem(key: string): string | null;
}

function run(storage: () => Storage, matching: readonly string[] = []) {
  const dataset: Record<string, string> = {};
  const context = {
    document: { documentElement: { dataset } },
    matchMedia: (query: string) => ({ matches: matching.includes(query) }),
  };
  Object.defineProperty(context, "localStorage", { get: storage, enumerable: true });
  runInNewContext(script, context);
  return dataset;
}

const FINE = "(hover: hover) and (pointer: fine)";
const REDUCE = "(prefers-reduced-motion: reduce)";

function stored(value: string | null): () => Storage {
  return () => ({ getItem: (key) => (key === "theory-craft.preferences" ? value : null) });
}

describe("index.html pre-paint script", () => {
  it("prefers a stored choice over the media queries", () => {
    const dataset = run(
      stored(JSON.stringify({ reduceMotion: false, reduceTransparency: true, tiltCards: false })),
      [REDUCE, FINE],
    );

    expect(dataset).toEqual({ motion: "full", glass: "off", tilt: "off" });
  });

  it.each([
    ["nothing is stored", stored(null)],
    ["the stored value is corrupt JSON", stored("{")],
    ["the stored value is null", stored("null")],
    [
      "storage access throws",
      () => {
        throw new Error("SecurityError");
      },
    ],
  ])("follows the media queries when %s", (_name, storage) => {
    expect(run(storage, [REDUCE, FINE])).toEqual({ motion: "reduce", glass: "on", tilt: "on" });
  });
});
