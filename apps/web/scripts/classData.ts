import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { z } from "zod";

import { parseClasses } from "../src/engine/classes.ts";
import type { ClassInfo } from "../src/engine/contract.ts";

const dataRoot = new URL("../../../data/", import.meta.url);

const ManifestSchema = z.object({
  pob_commit: z.string(),
  files: z.array(z.object({ name: z.string(), path: z.string() })),
});

function readJson(url: URL): unknown {
  return JSON.parse(readFileSync(fileURLToPath(url), "utf8"));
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
  return parseClasses(readJson(new URL(file.path, dir)));
}
