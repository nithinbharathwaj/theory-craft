import { mkdirSync, writeFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

import { SMOKE_FIXTURES, readCharacter, readGolden } from "./fixtures.ts";

const target = new URL("../public/samples/index.json", import.meta.url);

const samples = SMOKE_FIXTURES.flatMap((fixture) => {
  if (fixture.label === undefined) return [];
  const { code } = readGolden(fixture);
  const { className, level } = readCharacter({ id: fixture.golden, golden: fixture.golden });
  return [{ id: fixture.id, label: fixture.label, code, className, level }];
});

mkdirSync(fileURLToPath(new URL("./", target)), { recursive: true });
writeFileSync(fileURLToPath(target), `${JSON.stringify(samples)}\n`);
