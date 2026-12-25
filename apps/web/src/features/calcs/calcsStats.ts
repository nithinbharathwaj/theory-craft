import type { Output } from "../../engine/contract.ts";
import { formatStat } from "../../lib/format/formatStat.ts";
import { typeset } from "../../lib/format/typography.ts";
import { M1_STAT_GROUPS, type RowDef } from "../stats/displayStats.ts";

const ROWS: readonly RowDef[] = M1_STAT_GROUPS.flatMap((group) => group.rows);

/** Return the sidebar row of the `stat` query parameter, or Total Life when it names none. */
export function selectedRow(param: string | null): RowDef | undefined {
  return ROWS.find((row) => row.stat === param) ?? ROWS.find((row) => row.stat === "Life");
}

/** Return the maximum the engine capped a resistance row at: the resistance plus what is missing of it. */
export function rowCap(row: RowDef, output: Output): number | undefined {
  if (row.kind !== "resistance") return undefined;
  const [resist, missing] = [output[row.stat], output[row.missingStat]];
  return resist === undefined || missing === undefined ? undefined : resist + missing;
}

/** Format a row's stat as the sidebar does, or return `undefined` when it is not calculated. */
export function rowText(row: RowDef, output: Output): string | undefined {
  const raw = output[row.stat];
  if (raw === undefined) return undefined;
  const formatted = formatStat({ fmt: row.kind === "stat" ? row.fmt : "d%%" }, raw);
  return formatted === undefined ? undefined : typeset(formatted.value);
}
