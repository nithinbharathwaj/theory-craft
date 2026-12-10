import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { z } from "zod";

import { type ClassInfo, ClassListSchema } from "../src/engine/contract.ts";

const dataRoot = new URL("../../../data/", import.meta.url);

const ManifestSchema = z.object({
  pob_commit: z.string(),
  files: z.array(z.object({ name: z.string(), path: z.string() })),
});

const AscendancySchema = z.object({
  name: z.string(),
  internalId: z.string(),
  startNodeId: z.number(),
  replace: z.string().optional(),
});

const ClassesFileSchema = z.object({
  classes: z.record(
    z.string(),
    z.object({
      integerId: z.number(),
      name: z.string(),
      base_str: z.number(),
      base_dex: z.number(),
      base_int: z.number(),
      startNodeId: z.number(),
      ascendancies: z.record(z.string(), z.unknown()),
    }),
  ),
});

function readJson(url: URL): unknown {
  return JSON.parse(readFileSync(fileURLToPath(url), "utf8"));
}

function index(key: string): number {
  const match = /^#(\d+)$/.exec(key);
  if (match?.[1] === undefined) throw new Error(`classes data key ${key} is not #<number>`);
  return Number(match[1]);
}

export function readClasses(pobCommit: string): readonly ClassInfo[] {
  const name = `pob-${pobCommit.slice(0, 8)}`;
  const dir = new URL(`${name}/`, dataRoot);
  const manifest = ManifestSchema.parse(readJson(new URL("manifest.json", dir)));
  if (manifest.pob_commit !== pobCommit) {
    throw new Error(`data/${name} is for PoB ${manifest.pob_commit}, not ${pobCommit}`);
  }
  const file = manifest.files.find((f) => f.name === "classes");
  if (file === undefined) throw new Error("the data manifest lists no classes file");
  const { classes } = ClassesFileSchema.parse(readJson(new URL(file.path, dir)));
  const list = Object.values(classes).map((data) => ({
    id: data.integerId,
    name: data.name,
    base: { str: data.base_str, dex: data.base_dex, int: data.base_int },
    startNode: data.startNodeId,
    ascendancies: Object.entries(data.ascendancies)
      .map(([key, raw]) => ({ index: index(key), raw }))
      .filter((entry) => entry.index !== 0)
      .toSorted((a, b) => a.index - b.index)
      .map(({ index, raw }) => {
        const ascendancy = AscendancySchema.parse(raw);
        return {
          index,
          internalId: ascendancy.internalId,
          name: ascendancy.name,
          startNode: ascendancy.startNodeId,
          replaces: ascendancy.replace ?? null,
        };
      }),
  }));
  return ClassListSchema.parse(list.toSorted((a, b) => a.id - b.id));
}
