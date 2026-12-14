// @vitest-environment node
import { readFileSync } from "node:fs";
import { gzipSync } from "node:zlib";
import { describe, expect, it } from "vitest";
import { z } from "zod";

import { DATA_ROOT, engineDataDir } from "./engineData.ts";

/** The most the engine data may weigh gzipped, as GitHub Pages serves it: the app fetches it all. */
const MAX_GZIPPED_BYTES = 3_000_000;

const ManifestSchema = z.object({ files: z.array(z.object({ path: z.string() })) });

describe("engine data transfer size", () => {
  it("keeps the gzipped manifest and every file it lists within the budget", () => {
    const dir = new URL(`${engineDataDir()}/`, DATA_ROOT);
    const manifest = readFileSync(new URL("manifest.json", dir));
    const paths = ManifestSchema.parse(JSON.parse(manifest.toString("utf8"))).files.map(
      (file) => file.path,
    );
    const gzipped = (bytes: Buffer): number => gzipSync(bytes, { level: 6 }).length;
    const total = paths.reduce(
      (sum, path) => sum + gzipped(readFileSync(new URL(path, dir))),
      gzipped(manifest),
    );

    expect(
      total,
      `the engine data is ${String(total)} bytes gzipped; the budget is ${String(MAX_GZIPPED_BYTES)}`,
    ).toBeLessThanOrEqual(MAX_GZIPPED_BYTES);
  });
});
