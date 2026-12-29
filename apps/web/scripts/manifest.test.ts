// @vitest-environment node

import { existsSync, readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import { z } from "zod";

const Manifest = z.object({
  start_url: z.string(),
  scope: z.string(),
  icons: z.array(z.object({ src: z.string(), sizes: z.string() })),
});

const publicDir = new URL("../public/", import.meta.url);
const manifest = Manifest.parse(
  JSON.parse(readFileSync(new URL("manifest.webmanifest", publicDir), "utf8")),
);

describe("manifest.webmanifest", () => {
  it("starts and scopes the app relative to the deploy base path", () => {
    expect([manifest.start_url, manifest.scope]).toEqual(["./", "./"]);
  });

  it("lists the 192 and 512 pixel icons, each a relative path that exists", () => {
    expect(manifest.icons.map((icon) => icon.sizes)).toEqual(
      expect.arrayContaining(["192x192", "512x512"]),
    );
    for (const { src } of manifest.icons) {
      expect(src).not.toMatch(/^\//);
      expect(existsSync(new URL(src, publicDir)), src).toBe(true);
    }
  });
});
