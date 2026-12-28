import type { Output, StatDelta } from "../../engine/contract.ts";
import { groupThousands, printf } from "../../lib/format/formatStat.ts";
import { typeset } from "../../lib/format/typography.ts";
import { type RowDef, STAT_GROUPS, type StatGroup } from "./displayStats.ts";

export interface RowDelta {
  readonly def: RowDef;
  readonly change: string;
  readonly percent: string | undefined;
  readonly up: boolean;
  readonly better: boolean;
  readonly weight: number;
}

const RESISTANCE_FORMAT = "d%%";

function signed(fmt: string, value: number): string {
  return typeset(groupThousands(printf(fmt.startsWith("+") ? fmt : `+${fmt}`, value)));
}

function rowDelta(
  def: RowDef,
  delta: StatDelta,
  base: Output,
  compare: Output,
): RowDelta | undefined {
  const stat = def.kind === "stat" ? def : undefined;
  if (stat?.flag !== undefined || stat?.child === true) return undefined;
  const { cond } = def;
  if (cond !== undefined && !cond(delta.compare, compare) && !cond(delta.base, base)) {
    return undefined;
  }
  const diff = delta.compare - delta.base;
  const scaled = diff * (stat?.scale === undefined ? 1 : 100);
  const both = delta.base !== 0 && delta.compare !== 0;
  return {
    def,
    change: signed(stat?.fmt ?? RESISTANCE_FORMAT, scaled),
    percent:
      stat?.compPercent === true && both
        ? signed(".1f%%", (delta.compare / delta.base) * 100 - 100)
        : undefined,
    up: diff > 0,
    better: stat?.lowerIsBetter === true ? diff < 0 : diff > 0,
    weight: delta.base === 0 ? Infinity : Math.abs(diff / delta.base),
  };
}

export function rowDeltas(
  deltas: readonly StatDelta[],
  base: Output,
  compare: Output,
  groups: readonly StatGroup[] = STAT_GROUPS,
): RowDelta[] {
  const byStat = new Map(deltas.map((delta) => [delta.stat, delta]));
  return groups.flatMap((group) =>
    group.rows.flatMap((def) => {
      const delta = byStat.get(def.stat);
      return (delta === undefined ? undefined : rowDelta(def, delta, base, compare)) ?? [];
    }),
  );
}

export function largestFirst(rows: readonly RowDelta[]): RowDelta[] {
  return rows.toSorted((a, b) => (a.weight === b.weight ? 0 : b.weight - a.weight));
}
