// @vitest-environment node

import { createHash } from "node:crypto";
import { readFile, readdir } from "node:fs/promises";
import { join, relative, sep } from "node:path";
import { fileURLToPath } from "node:url";
import { describe, expect, it } from "vitest";

import { parseLockedFiles, readJson } from "./fetch-locked.ts";

const fontsDir = new URL("../public/fonts/", import.meta.url);
const files = parseLockedFiles(
  await readJson(new URL("../fonts.lock.json", import.meta.url)),
  "fonts.lock.json",
);

describe("fonts.lock.json", () => {
  it.each(files)("pins the vendored $path byte for byte", async ({ path, sha256 }) => {
    const bytes = await readFile(new URL(path, fontsDir));
    expect(createHash("sha256").update(bytes).digest("hex")).toBe(sha256);
  });

  it("lists every vendored font file", async () => {
    const root = fileURLToPath(fontsDir);
    const entries = await readdir(root, { recursive: true, withFileTypes: true });
    const vendored = entries
      .filter((entry) => entry.isFile())
      .map((entry) => relative(root, join(entry.parentPath, entry.name)).split(sep).join("/"))
      .filter((path) => path !== "README.md");
    expect(vendored.toSorted()).toEqual(files.map(({ path }) => path).toSorted());
  });
});
