import { describe, expect, it } from "vitest";

import { type StatFormat, formatStat } from "./formatStat.ts";
import { typeset } from "./typography.ts";

describe("formatStat matches PoB FormatStat output under LuaJIT", () => {
  it.each<[string, StatFormat, number, number | undefined, string, string | undefined]>([
    ["d truncates a positive fraction", { fmt: "d" }, 7.9, undefined, "7", undefined],
    [
      "d truncates a negative fraction towards zero",
      { fmt: "d" },
      -7.9,
      undefined,
      "-7",
      undefined,
    ],
    ["d leaves three digits ungrouped", { fmt: "d" }, 999, undefined, "999", undefined],
    ["d groups four digits", { fmt: "d" }, 1234, undefined, "1,234", undefined],
    ["d groups every three digits", { fmt: "d" }, 1234567, undefined, "1,234,567", undefined],
    [
      "d groups a negative number after the sign",
      { fmt: "d" },
      -1234,
      undefined,
      "-1,234",
      undefined,
    ],
    ["d%% appends a percent sign", { fmt: "d%%" }, -50, undefined, "-50%", undefined],
    ["d%% shows a positive over-cap value", { fmt: "d%%" }, 79, 21, "79%", "(+21%)"],
    ["d%% truncates the over-cap value", { fmt: "d%%" }, 77, 13.6, "77%", "(+13%)"],
    ["d%% hides a zero over-cap value", { fmt: "d%%" }, 0, 0, "0%", undefined],
    [".1f rounds an exact tie to even", { fmt: ".1f" }, 2.25, undefined, "2.2", undefined],
    [".1f rounds a value just above the tie up", { fmt: ".1f" }, 2.35, undefined, "2.4", undefined],
    [
      ".1f keeps the sign of a value rounding to zero",
      { fmt: ".1f" },
      -0.04,
      undefined,
      "-0.0",
      undefined,
    ],
    [".1f groups the integer part only", { fmt: ".1f" }, 1234.56, undefined, "1,234.6", undefined],
    [".0f rounds an odd tie up to even", { fmt: ".0f" }, 3.5, undefined, "4", undefined],
    [".0f rounds a negative tie to even", { fmt: ".0f" }, -2.5, undefined, "-2", undefined],
    [".2f rounds a tie up to even", { fmt: ".2f" }, 0.375, undefined, "0.38", undefined],
    [
      ".2f rounds a value just below the tie down",
      { fmt: ".2f" },
      1.005,
      undefined,
      "1.00",
      undefined,
    ],
    ["+.1f%% signs a positive value", { fmt: "+.1f%%" }, 12.34, undefined, "+12.3%", undefined],
    [
      "+.1f%% keeps the minus of a negative value",
      { fmt: "+.1f%%" },
      -3.21,
      undefined,
      "-3.2%",
      undefined,
    ],
    [
      "+.1f%% groups after the plus sign",
      { fmt: "+.1f%%" },
      1234.5,
      undefined,
      "+1,234.5%",
      undefined,
    ],
    [".2fs keeps the seconds suffix", { fmt: ".2fs" }, 1.5, undefined, "1.50s", undefined],
    ["1.f has width one and no decimals", { fmt: "1.f" }, 12345.6, undefined, "12,346", undefined],
    [
      "mod scales by 100 and subtracts 100",
      { fmt: "+.1f%%", mod: true },
      1.1,
      undefined,
      "+10.0%",
      undefined,
    ],
    ["pc scales by 100", { fmt: "d%%", pc: true }, 0.456, undefined, "45%", undefined],
  ])("%s", (_, format, value, overCap, expected, expectedOverCap) => {
    expect(formatStat(format, value, overCap)).toEqual(
      expectedOverCap === undefined
        ? { value: expected }
        : { value: expected, overCap: expectedOverCap },
    );
  });

  it.each([Number.NaN, Number.POSITIVE_INFINITY])("returns nothing for %s", (value) => {
    expect(formatStat({ fmt: "d" }, value)).toBeUndefined();
  });

  it("rejects a format it does not implement", () => {
    expect(() => formatStat({ fmt: "x" }, 1)).toThrow("unsupported stat format x");
  });
});

describe("typeset", () => {
  it.each([
    ["-50%", "−50%"],
    ["1.50s", "1.50 s"],
    ["4.2m", "4.2 m"],
    ["1,234", "1,234"],
  ])("typesets %s", (text, expected) => {
    expect(typeset(text)).toBe(expected);
  });
});
