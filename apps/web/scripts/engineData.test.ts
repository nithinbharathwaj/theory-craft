// @vitest-environment node
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { pathToFileURL } from "node:url";
import { afterEach, describe, expect, it } from "vitest";

import { engineDataDir, engineManifestSha256, servedEngineDataDir } from "./engineData.ts";

const roots: string[] = [];

function dataRoot(dirs: Readonly<Record<string, boolean>>): URL {
  const root = mkdtempSync(join(tmpdir(), "tc-data-"));
  roots.push(root);
  for (const [name, withManifest] of Object.entries(dirs)) {
    mkdirSync(join(root, name));
    if (withManifest) writeFileSync(join(root, name, "manifest.json"), "{}");
  }
  return pathToFileURL(`${root}/`);
}

afterEach(() => {
  for (const root of roots.splice(0)) rmSync(root, { recursive: true, force: true });
});

describe("engineDataDir", () => {
  it("returns the committed data directory", () => {
    expect(engineDataDir()).toMatch(/^pob-[0-9a-f]{8}$/);
  });

  it("ignores directories without a manifest or with another name", () => {
    const root = dataRoot({ "pob-0ed218c5": true, "pob-11111111": false, scratch: true });

    expect(engineDataDir(root)).toBe("pob-0ed218c5");
  });

  it.each([
    ["no data directory", {}],
    ["two data directories", { "pob-0ed218c5": true, "pob-11111111": true }],
  ])("throws for %s", (_, dirs) => {
    expect(() => engineDataDir(dataRoot(dirs))).toThrow(/exactly one pob-<sha8>/);
  });
});

describe("engineManifestSha256", () => {
  it("hashes the data directory's manifest bytes", () => {
    const root = dataRoot({ "pob-0ed218c5": true });

    expect(engineManifestSha256(root)).toBe(
      "44136fa355b3678a1146ad16f7e8649e94fb4fc21fe77e8310c060f61caaff8a",
    );
  });
});

describe("servedEngineDataDir", () => {
  it("names the served directory for the pin and the manifest's content", () => {
    const root = dataRoot({ "pob-0ed218c5": true });

    expect(servedEngineDataDir(root)).toBe("pob-0ed218c5-44136fa355b3");
  });
});
