import { describe, expect, it } from "vitest";

import type { StatGroup, StatRowDef } from "../stats/displayStats.ts";
import { indexGroups, rowText, selectedRow } from "./calcsStats.ts";

function stat(label: string, rest: Partial<StatRowDef> = {}): StatRowDef {
  return { kind: "stat", stat: "AverageDamage", label, fmt: ".1f", cond: () => true, ...rest };
}

describe("indexGroups", () => {
  it("lists a stat with several shown rows once, under its first shown row", () => {
    const groups: StatGroup[] = [
      {
        id: "offence",
        title: "Offence",
        rows: [
          stat("Hidden Damage", { cond: () => false }),
          stat("Average Damage"),
          stat("Average Damage Again"),
        ],
      },
      { id: "again", title: "Again", rows: [stat("Average Damage Elsewhere")] },
    ];

    expect(indexGroups(groups, { AverageDamage: 12 })).toEqual([
      { id: "offence", title: "Offence", rows: [groups[0]?.rows[1]] },
    ]);
  });

  it("leaves out the rows the sidebar hides and the groups left empty", () => {
    const groups: StatGroup[] = [
      { id: "g", title: "G", rows: [stat("Flagged", { flag: "attack" })] },
    ];

    expect(indexGroups(groups, { AverageDamage: 12 })).toEqual([]);
    expect(indexGroups([{ id: "g", title: "G", rows: [stat("Absent")] }], {})).toEqual([]);
  });
});

describe("rowText", () => {
  it("shows an immune chaos resistance as the sidebar does", () => {
    const row = selectedRow("ChaosResist");
    if (row === undefined) throw new Error("no chaos resistance row");

    expect(rowText(row, { ChaosResist: -12.5, ChaosInoculation: true })).toBe("−12.5% (Immune)");
    expect(rowText(row, { ChaosResist: 20 })).toBe("20%");
  });
});
