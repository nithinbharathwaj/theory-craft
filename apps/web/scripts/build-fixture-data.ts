import { mkdirSync, writeFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

import { newBuildXml } from "../src/features/new-build/buildXml.ts";
import { readClasses } from "./classData.ts";
import {
  SMOKE_FIXTURES,
  UNSUPPORTED_LINE,
  emptyFixtures,
  newCharacter,
  readCharacter,
  readGolden,
  sha256Hex,
} from "./fixtures.ts";

const publicDir = new URL("../public/", import.meta.url);

function write(path: string, value: unknown): void {
  const target = new URL(path, publicDir);
  mkdirSync(fileURLToPath(new URL("./", target)), { recursive: true });
  writeFileSync(fileURLToPath(target), `${JSON.stringify(value)}\n`);
}

const builds = SMOKE_FIXTURES.map((fixture) => ({
  fixture,
  golden: readGolden(fixture),
  templates: [] as const,
}));
const first = builds[0]?.golden;
if (first === undefined) throw new Error("no smoke fixtures");

const classes = readClasses(first.pobCommit);
write("mock/classes.json", classes);

const empties = emptyFixtures().map((fixture) => {
  const golden = readGolden(fixture);
  const character = newCharacter(fixture, classes);
  return { fixture, golden, templates: [newBuildXml(character, classes, golden.treeVersion)] };
});

write("mock/fixtures.json", {
  pobCommit: first.pobCommit,
  treeVersion: first.treeVersion,
  builds: [...builds, ...empties].map(({ fixture, golden, templates }) => ({
    hashes: [golden.xml.trim(), golden.code, ...templates.map((xml) => xml.trim())].map(sha256Hex),
    output: golden.output,
    diagnostics:
      fixture.extraCustomMod === undefined
        ? []
        : [
            {
              code: "unparsed-mod",
              severity: "warning",
              message: `1 custom modifier isn't understood and was ignored: ‘${UNSUPPORTED_LINE}’`,
              source: "Config · Custom modifiers",
            },
          ],
  })),
});

write(
  "samples/index.json",
  builds.flatMap(({ fixture, golden }) => {
    if (fixture.label === undefined) return [];
    const { className, level } = readCharacter({ id: fixture.golden, golden: fixture.golden });
    return [{ id: fixture.id, label: fixture.label, code: golden.code, className, level }];
  }),
);
