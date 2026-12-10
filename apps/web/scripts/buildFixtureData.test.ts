// @vitest-environment node
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { describe, expect, it } from "vitest";
import { z } from "zod";

import { ClassListSchema } from "../src/engine/contract.ts";
import { newBuildXml } from "../src/features/new-build/buildXml.ts";
import { emptyFixtures, newCharacter, readGolden, sha256Hex } from "./fixtures.ts";

const mockDir = new URL("../public/mock/", import.meta.url);

function generated(name: string): unknown {
  return JSON.parse(readFileSync(fileURLToPath(new URL(name, mockDir)), "utf8"));
}

const classes = ClassListSchema.parse(generated("classes.json"));
const { builds } = z
  .object({ builds: z.array(z.object({ hashes: z.array(z.string()), output: z.unknown() })) })
  .parse(generated("fixtures.json"));

describe("build-fixture-data", () => {
  it.each(emptyFixtures().map((fixture) => [fixture.id, fixture] as const))(
    "gives the mock the golden of %s for its new-build XML",
    (_, fixture) => {
      const golden = readGolden(fixture);
      const xml = newBuildXml(newCharacter(fixture, classes), classes, golden.treeVersion);

      const match = builds.find((build) => build.hashes.includes(sha256Hex(xml.trim())));

      expect(match?.output).toEqual(golden.output);
    },
  );
});
