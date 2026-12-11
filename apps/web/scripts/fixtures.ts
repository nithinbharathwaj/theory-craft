import { createHash } from "node:crypto";
import { readFileSync, readdirSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { deflateSync } from "node:zlib";

import type { ClassInfo } from "../src/engine/contract.ts";
import type { NewCharacter } from "../src/features/new-build/buildXml.ts";

export const UNSUPPORTED_LINE = "This line is not a modifier";

export interface Fixture {
  readonly id: string;
  readonly golden: string;
  readonly label?: string;
  readonly extraCustomMod?: string;
}

export const SMOKE_FIXTURES: readonly Fixture[] = [
  {
    id: "custom-defences-monk-l50-unsupported-line",
    golden: "custom-defences-monk-l50",
    label: "Monk, level 50, custom modifiers",
    extraCustomMod: UNSUPPORTED_LINE,
  },
  {
    id: "resist-max-mercenary-l90",
    golden: "resist-max-mercenary-l90",
    label: "Mercenary, level 90, resistances over the cap",
  },
  { id: "es-witch-l50", golden: "es-witch-l50", label: "Witch, level 50, energy shield" },
  { id: "custom-defences-monk-l50", golden: "custom-defences-monk-l50" },
  { id: "str-life-mercenary-l50", golden: "str-life-mercenary-l50" },
  { id: "tree-life-witch-l90", golden: "tree-life-witch-l90" },
];

const goldenDir = new URL("../../../tests/crosscheck/golden/L4/", import.meta.url);
const fixtureDir = new URL("../../../tests/crosscheck/fixtures/L4/", import.meta.url);
const sliceDir = new URL("../../../tests/crosscheck/fixtures-inventory/slices/", import.meta.url);

const SLICE_FIXTURES = /^fixtures = \[([^\]]*)\]/m;

export function sliceFixtures(slice: string): readonly Fixture[] {
  const toml = readFileSync(fileURLToPath(new URL(`${slice}.toml`, sliceDir)), "utf8");
  const list = SLICE_FIXTURES.exec(toml)?.[1];
  if (list === undefined) throw new Error(`slice ${slice} has no fixtures list`);
  return [...list.matchAll(/"([^"]+)"/g)].flatMap(([, id]) =>
    id === undefined ? [] : [{ id, golden: id }],
  );
}

export interface FixtureCharacter {
  readonly className: string;
  readonly ascendancyName: string | null;
  readonly level: number;
}

const CHARACTER = /^character = \{ class = "([^"]+)", ascendancy = "([^"]*)", level = (\d+) \}$/m;

export function emptyFixtures(): readonly Fixture[] {
  return readdirSync(goldenDir)
    .filter((id) => id.startsWith("empty-"))
    .toSorted()
    .map((id) => ({ id, golden: id }));
}

export function readCharacter(fixture: Fixture): FixtureCharacter {
  const toml = readFileSync(fileURLToPath(new URL(`${fixture.id}.toml`, fixtureDir)), "utf8");
  const [, className, ascendancy, level] = CHARACTER.exec(toml) ?? [];
  if (className === undefined || ascendancy === undefined || level === undefined) {
    throw new Error(`fixture ${fixture.id} has no one-line character table`);
  }
  return { className, ascendancyName: ascendancy === "" ? null : ascendancy, level: Number(level) };
}

export interface GoldenBuild {
  readonly xml: string;
  readonly code: string;
  readonly pobCommit: string;
  readonly treeVersion: string;
  readonly output: Readonly<Record<string, number | boolean>>;
}

export function encodeBuildCode(xml: string): string {
  const base64 = deflateSync(Buffer.from(xml, "utf8")).toString("base64");
  return base64.replaceAll("+", "-").replaceAll("/", "_");
}

export function sha256Hex(text: string): string {
  return createHash("sha256").update(text, "utf8").digest("hex");
}

function withCustomMod(xml: string, line: string): string {
  const marker = '<Input name="customMods" string="';
  if (!xml.includes(marker)) throw new Error("fixture has no customMods input");
  return xml.replace(marker, `${marker}${line}\n`);
}

function readJson(path: string): unknown {
  return JSON.parse(readFileSync(fileURLToPath(new URL(path, goldenDir)), "utf8"));
}

function field(value: unknown, key: string): unknown {
  if (typeof value !== "object" || value === null || !(key in value)) {
    throw new Error(`golden has no ${key}`);
  }
  return Object.entries(value).find(([k]) => k === key)?.[1];
}

function text(value: unknown, what: string): string {
  if (typeof value !== "string") throw new Error(`golden ${what} is not a string`);
  return value;
}

export function readGolden(fixture: Fixture): GoldenBuild {
  const golden = readJson(`${fixture.golden}/golden.json`);
  const pob = field(golden, "pob");
  const raw = field(field(field(golden, "actors"), "player"), "output");
  if (typeof raw !== "object" || raw === null) throw new Error("golden output is not a table");
  const output: Record<string, number | boolean> = {};
  for (const [path, value] of Object.entries(raw)) {
    const key = /^\/([A-Za-z0-9:]+)$/.exec(path)?.[1];
    if (key !== undefined && (typeof value === "number" || typeof value === "boolean")) {
      output[key] = value;
    }
  }
  const source = readFileSync(fileURLToPath(new URL(`${fixture.golden}/build.xml`, goldenDir)));
  const base = source.toString("utf8");
  const xml =
    fixture.extraCustomMod === undefined ? base : withCustomMod(base, fixture.extraCustomMod);
  return {
    xml,
    code: encodeBuildCode(xml),
    pobCommit: text(field(pob, "commit"), "pob.commit"),
    treeVersion: text(field(pob, "tree_version"), "pob.tree_version"),
    output,
  };
}

export function newCharacter(fixture: Fixture, classes: readonly ClassInfo[]): NewCharacter {
  const character = readCharacter(fixture);
  const chosen = classes.find((c) => c.name === character.className);
  if (chosen === undefined) throw new Error(`no class ${character.className} in the data`);
  const { ascendancyName } = character;
  if (ascendancyName === null) {
    return { classId: chosen.id, ascendancy: null, level: character.level };
  }
  const ascendancy = chosen.ascendancies.find((a) => a.name === ascendancyName);
  if (ascendancy === undefined) throw new Error(`no ascendancy ${ascendancyName} in the data`);
  return { classId: chosen.id, ascendancy: ascendancy.internalId, level: character.level };
}
