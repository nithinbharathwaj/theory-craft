import { type Fixture, readGolden } from "../scripts/fixtures.ts";
import { formatStat } from "../src/lib/format/formatStat.ts";
import { typeset } from "../src/lib/format/typography.ts";

export interface ExpectedRow {
  readonly label: string;
  readonly value: string;
}

const ROWS = [
  ["Strength", "Str", "d"],
  ["Dexterity", "Dex", "d"],
  ["Intelligence", "Int", "d"],
  ["Total Life", "Life", "d"],
  ["Total Mana", "Mana", "d"],
  ["Total Spirit", "Spirit", "d"],
  ["Energy Shield", "EnergyShield", "d"],
  ["Evasion rating", "Evasion", "d"],
  ["Armour", "Armour", "d"],
] as const;

const RESISTANCES = ["Fire", "Cold", "Lightning", "Chaos"] as const;

function number(output: Readonly<Record<string, number | boolean>>, key: string): number {
  const value = output[key];
  if (typeof value !== "number") throw new Error(`golden has no number at ${key}`);
  return value;
}

function shown(fmt: string, value: number, overCap?: number): string {
  const formatted = formatStat({ fmt }, value, overCap);
  if (formatted === undefined) throw new Error(`golden value ${String(value)} is not finite`);
  return [typeset(formatted.value), formatted.overCap].filter((p) => p !== undefined).join(" ");
}

export function expectedRows(fixture: Fixture): {
  readonly code: string;
  readonly rows: readonly ExpectedRow[];
} {
  const { code, output } = readGolden(fixture);
  const rows: ExpectedRow[] = ROWS.flatMap(([label, key, fmt]) => {
    const value = number(output, key);
    return value === 0 ? [] : [{ label, value: shown(fmt, value) }];
  });
  for (const element of RESISTANCES) {
    const value = number(output, `${element}Resist`);
    const overCap = number(output, `${element}ResistOverCap`);
    rows.push({ label: `${element} Resistance`, value: shown("d%%", value, overCap) });
  }
  return { code, rows };
}
