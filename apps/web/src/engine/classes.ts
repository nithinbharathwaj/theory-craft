import { z } from "zod";

import { type ClassInfo, ClassListSchema } from "./contract.ts";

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

function index(key: string): number {
  const match = /^#(\d+)$/.exec(key);
  if (match?.[1] === undefined) throw new Error(`classes data key ${key} is not #<number>`);
  return Number(match[1]);
}

export function parseClasses(file: unknown): readonly ClassInfo[] {
  const { classes } = ClassesFileSchema.parse(file);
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
