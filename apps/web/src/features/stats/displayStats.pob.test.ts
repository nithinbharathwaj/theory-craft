import { describe, expect, it } from "vitest";
import { z } from "zod";

import { type RowDef, STAT_GROUPS } from "./displayStats.ts";
import pobJson from "./pob/displayStats.pob.json?raw";

// The fixture is PoB's own displayStats at the pin of harness/pob.lock.toml. After a PoB bump:
// pnpm pob:display-stats --pob <PathOfBuilding-PoE2 checkout>

const PobRowSchema = z.strictObject({
  stat: z.string().optional(),
  label: z.string().optional(),
  fmt: z.string().optional(),
  pc: z.boolean().optional(),
  mod: z.boolean().optional(),
  flag: z.string().optional(),
  lowerIsBetter: z.boolean().optional(),
  compPercent: z.boolean().optional(),
  hideStat: z.boolean().optional(),
  overCapStat: z.string().optional(),
  labelStat: z.string().optional(),
  val: z.string().optional(),
  childStat: z.string().optional(),
  cond: z.boolean().optional(),
  warn: z.boolean().optional(),
});

type PobRow = z.infer<typeof PobRowSchema>;

const POB_ROWS = z
  .strictObject({ pob: z.string(), rows: z.array(PobRowSchema) })
  .parse(JSON.parse(pobJson)).rows;

const NOT_PORTED: readonly string[] = [
  "LifeLeechAmountTotal | Life Leech Amount",
  "LifeLeechDuration | Life Leech Duration",
  "ManaLeechAmountTotal | Mana Leech Amount",
  "ManaLeechDuration | Mana Leech Duration",
  "EnergyShieldLeechAmountTotal | ES Leech Amount",
  "EnergyShieldLeechDuration | ES Leech Duration",
  "SkillDPS | Skill DPS",
];

function key(row: { readonly stat?: string | undefined; readonly label?: string | undefined }) {
  return `${row.stat ?? ""} | ${row.label ?? ""}`;
}

function compared({ stat, childStat, ...row }: PobRow): PobRow {
  return {
    ...row,
    ...(stat === undefined ? {} : { stat: `${stat}${childStat ?? ""}` }),
    ...(childStat === undefined ? {} : { childStat }),
  };
}

function fromTs(def: RowDef): PobRow {
  const row: PobRow =
    def.kind === "stat"
      ? {
          stat: def.stat,
          label: def.label,
          fmt: def.fmt,
          ...(def.scale === "pc" ? { pc: true } : {}),
          ...(def.scale === "mod" ? { mod: true } : {}),
          ...(def.flag === undefined ? {} : { flag: def.flag }),
          ...(def.lowerIsBetter === true ? { lowerIsBetter: true } : {}),
          ...(def.compPercent === true ? { compPercent: true } : {}),
          ...(def.overCapStat === undefined ? {} : { overCapStat: def.overCapStat }),
          ...(def.cond === undefined ? {} : { cond: true }),
          ...(def.warn === undefined ? {} : { warn: true }),
          ...(def.hidden === true ? { hideStat: true } : {}),
          ...(def.child === true ? { childStat: "Accuracy" } : {}),
        }
      : {
          stat: def.stat,
          label: def.label,
          fmt: "d%%",
          overCapStat: def.overCapStat,
          ...(def.cond === undefined ? {} : { cond: true }),
        };
  return row;
}

const PORTED = POB_ROWS.filter((row) => row.stat !== undefined && !NOT_PORTED.includes(key(row)));
const TS_ROWS = STAT_GROUPS.flatMap((group) => group.rows);

describe("STAT_GROUPS follows PoB's displayStats", () => {
  it("has PoB's shown rows in PoB's order, with their format, scale, flag, condition and comparison marks", () => {
    expect(TS_ROWS.map(fromTs)).toEqual(PORTED.map(compared));
  });

  it("leaves out only PoB's separators, its label-only immune row and the rows listed as not ported", () => {
    const left = POB_ROWS.filter((row) => Object.keys(row).length > 0 && !PORTED.includes(row));
    expect(left.map(key)).toEqual([
      ...NOT_PORTED.slice(0, -1),
      " | Chaos Resistance",
      "SkillDPS | Skill DPS",
    ]);
  });

  it("shows PoB's label-only Chaos Resistance row as the immune variant of its resistance row", () => {
    const immune = POB_ROWS.find((row) => row.stat === undefined && row.val === "Immune");
    const chaos = TS_ROWS.find((def) => def.stat === immune?.labelStat);
    expect(chaos?.kind === "resistance" && chaos.immune !== undefined).toBe(true);
  });
});
