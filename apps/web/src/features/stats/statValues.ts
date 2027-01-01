import type { NumericOutputKey, Output } from "../../engine/contract.ts";
import { formatStat, luaToString } from "../../lib/format/formatStat.ts";
import { typeset } from "../../lib/format/typography.ts";
import { type ResistanceRowDef, type StatRowDef, isShown, rowWarning } from "./displayStats.ts";

export const NOT_CALCULATED = "—";

export interface ShownStat {
  readonly kind: "stat";
  readonly def: StatRowDef;
  readonly value: string;
  readonly overCap: string | undefined;
  readonly negative: boolean;
  readonly warning: string | undefined;
}

export function formatStatRow(def: StatRowDef, raw: number, overCap?: number) {
  return formatStat(
    { fmt: def.fmt, pc: def.scale === "pc", mod: def.scale === "mod" },
    raw,
    overCap,
  );
}

/** Format a stat row, or return `undefined` when it is not shown. */
export function shownStat(def: StatRowDef, output: Output): ShownStat | undefined {
  const raw = output[def.stat];
  if (raw === undefined || !isShown(def, output)) return undefined;
  const overCap = def.overCapStat === undefined ? undefined : output[def.overCapStat];
  const formatted = formatStatRow(def, raw, overCap);
  return {
    kind: "stat",
    def,
    value: formatted === undefined ? NOT_CALCULATED : typeset(formatted.value),
    overCap: formatted?.overCap,
    negative: raw < 0 || (def.zeroIsNegative === true && raw === 0),
    warning: rowWarning(def, output),
  };
}

export interface ShownResistance {
  readonly kind: "resistance";
  readonly def: ResistanceRowDef;
  readonly immune: boolean;
  readonly raw: number;
  readonly value: string;
  readonly suffix: string | undefined;
  readonly overCapRaw: number;
  readonly cap: number | undefined;
}

/** Format a resistance row with its suffix (over-cap figure or immune note) and cap, or return `undefined` when the stat is absent. */
export function shownResistance(
  def: ResistanceRowDef,
  output: Output,
): ShownResistance | undefined {
  const immune = def.immune?.(output) ?? false;
  const raw = output[def.stat];
  if (raw === undefined) return undefined;
  const missing = output[def.missingStat];
  const overCapRaw = output[def.overCapStat] ?? 0;
  const formatted = formatStat({ fmt: "d%%" }, raw, overCapRaw);
  return {
    kind: "resistance",
    def,
    immune,
    raw,
    value: immune
      ? typeset(`${luaToString(raw)}%`)
      : formatted === undefined
        ? NOT_CALCULATED
        : typeset(formatted.value),
    suffix: immune ? "(Immune)" : formatted?.overCap,
    overCapRaw,
    cap: missing === undefined ? undefined : raw + missing,
  };
}

/** Format a KPI as a whole number, typeset. */
export function formatKpi(value: number): string {
  const formatted = formatStat({ fmt: "d" }, value);
  return formatted === undefined ? NOT_CALCULATED : typeset(formatted.value);
}

/** Format the KPI `key` of `output`, or the not-calculated placeholder when it is absent. */
export function kpiValue(output: Output, key: NumericOutputKey): string {
  const raw = output[key];
  return raw === undefined ? NOT_CALCULATED : formatKpi(raw);
}
