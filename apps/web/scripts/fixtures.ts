import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { deflateSync } from "node:zlib";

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
