import { describe, expect, it } from "vitest";

import type { Output, StatDelta } from "../../engine/contract.ts";
import { type RowDelta, largestFirst, rowDeltas } from "./statDeltas.ts";

function delta(stat: string, base: number, compare: number): StatDelta {
  return { stat, base, compare };
}

function lines(
  rows: readonly RowDelta[],
): [string, string, string | undefined, boolean, boolean][] {
  return rows.map((row) => [row.def.label, row.change, row.percent, row.up, row.better]);
}

function compared(deltas: readonly StatDelta[], base: Output = {}, compare: Output = {}) {
  return lines(rowDeltas(deltas, base, compare));
}

describe("rowDeltas compares rows as PoB's CompareStatList does", () => {
  it("lists changed rows in display order, signed at the row's format, with compPercent's percentage", () => {
    expect(
      compared([delta("Life", 1000, 1050), delta("Str", 20, 30), delta("Evasion", 0, 120)]),
    ).toEqual([
      ["Strength", "+10", undefined, true, true],
      ["Total Life", "+50", "+5.0%", true, true],
      ["Evasion rating", "+120", undefined, true, true],
    ]);
  });

  it("scales pc and mod rows by 100 without the mod's offset", () => {
    expect(
      compared([delta("CritMultiplier", 1.5, 1.75), delta("EffectiveMovementSpeedMod", 1, 0.95)], {
        CritChance: 5,
      }),
    ).toEqual([
      ["Crit Multiplier", "+25%", undefined, true, true],
      ["Movement Speed Modifier", "−5.0%", undefined, false, false],
    ]);
  });

  it("inverts quality for lowerIsBetter rows and groups thousands", () => {
    expect(
      compared(
        [delta("ReqStr", 120, 100), delta("TotalEHP", 10_000, 12_500)],
        { Str: 50, ReqStr: 120 },
        { Str: 50, ReqStr: 100 },
      ),
    ).toEqual([
      ["Strength Required", "−20", undefined, false, true],
      ["Effective Hit Pool", "+2,500", "+25.0%", true, true],
    ]);
  });

  it("keeps a row whose condition holds on either side and drops it when it holds on neither", () => {
    const unreserved = delta("LifeUnreserved", 100, 80);
    expect(compared([unreserved], { Life: 100 }, { Life: 100 })).toEqual([
      ["Unreserved Life", "−20", "−20.0%", false, false],
    ]);
    expect(compared([unreserved], { Life: 50 }, { Life: 50 })).toEqual([]);
  });

  it("leaves out rows that need a main skill flag and stats no row shows", () => {
    expect(compared([delta("AverageDamage", 1, 2), delta("Unlisted", 1, 2)])).toEqual([]);
  });

  it("compares Chaos Resistance only without Chaos Inoculation on either side", () => {
    const chaos = delta("ChaosResist", 0, 7);
    expect(compared([chaos], { ChaosInoculation: true }, { ChaosInoculation: true })).toEqual([]);
    expect(compared([chaos], { ChaosInoculation: true }, {})).toEqual([
      ["Chaos Resistance", "+7%", undefined, true, true],
    ]);
  });

  it("compares PoB's hidden over-max rows and leaves out its child-table accuracy rows", () => {
    const precise = { PreciseTechnique: true };
    expect(
      compared(
        [delta("FireResistOverCap", 0, 5), delta("MainHandAccuracy", 100, 200)],
        precise,
        precise,
      ),
    ).toEqual([["Fire Res. Over Max", "+5%", undefined, true, true]]);
  });

  it("compares resistances at d%%", () => {
    expect(compared([delta("FireResist", -50, -40)])).toEqual([
      ["Fire Resistance", "+10%", undefined, true, true],
    ]);
  });
});

describe("largestFirst", () => {
  it("orders by relative change, changes from zero first, keeping display order on ties", () => {
    const rows = rowDeltas(
      [delta("Str", 10, 11), delta("Dex", 0, 5), delta("Int", 0, 1), delta("Life", 100, 150)],
      {},
      {},
    );
    expect(largestFirst(rows).map((row) => row.def.label)).toEqual([
      "Dexterity",
      "Intelligence",
      "Total Life",
      "Strength",
    ]);
  });
});
