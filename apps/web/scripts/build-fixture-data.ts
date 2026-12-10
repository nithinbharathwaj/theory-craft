import { mkdirSync, writeFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

import { SMOKE_FIXTURES, UNSUPPORTED_LINE, readGolden, sha256Hex } from "./fixtures.ts";

const publicDir = new URL("../public/", import.meta.url);

function write(path: string, value: unknown): void {
  const target = new URL(path, publicDir);
  mkdirSync(fileURLToPath(new URL("./", target)), { recursive: true });
  writeFileSync(fileURLToPath(target), `${JSON.stringify(value)}\n`);
}

const builds = SMOKE_FIXTURES.map((fixture) => ({ fixture, golden: readGolden(fixture) }));
const first = builds[0]?.golden;
if (first === undefined) throw new Error("no smoke fixtures");

write("mock/fixtures.json", {
  pobCommit: first.pobCommit,
  treeVersion: first.treeVersion,
  builds: builds.map(({ fixture, golden }) => ({
    hashes: [sha256Hex(golden.xml.trim()), sha256Hex(golden.code)],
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
  builds.flatMap(({ fixture, golden }) =>
    fixture.label === undefined
      ? []
      : [{ id: fixture.id, label: fixture.label, code: golden.code }],
  ),
);
