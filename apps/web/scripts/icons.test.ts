// @vitest-environment node

import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";

import { ICONS, renderIcon } from "./icons.ts";

const PNG_SIGNATURE = Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]);

function source(name: string): string {
  return readFileSync(new URL(`../icons/${name}`, import.meta.url), "utf8");
}

describe("renderIcon", () => {
  it.each(ICONS)("renders $name as a $size pixel square PNG", ({ size, source: file }) => {
    const png = renderIcon(source(file), size);
    expect(png.subarray(0, 8)).toEqual(PNG_SIGNATURE);
    expect([png.readUInt32BE(16), png.readUInt32BE(20)]).toEqual([size, size]);
  });

  it("renders the same bytes every time", () => {
    expect(renderIcon(source("icon.svg"), 64)).toEqual(renderIcon(source("icon.svg"), 64));
  });
});
