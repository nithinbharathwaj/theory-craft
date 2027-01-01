import type { NumericOutputKey, Output } from "../../engine/contract.ts";
import { typeset } from "../../lib/format/typography.ts";
import { type RowDef, STAT_GROUPS, type StatGroup } from "../stats/displayStats.ts";
import { formatStatRow, shownResistance, shownStat } from "../stats/statValues.ts";

const ROWS: readonly RowDef[] = STAT_GROUPS.flatMap((group) => group.rows);

/** Return the sidebar row of the `stat` query parameter, or Total Life when it names none. */
export function selectedRow(param: string | null): RowDef | undefined {
  return ROWS.find((row) => row.stat === param) ?? ROWS.find((row) => row.stat === "Life");
}

function isListed(row: RowDef, output: Output): boolean {
  const shown = row.kind === "stat" ? shownStat(row, output) : shownResistance(row, output);
  return shown !== undefined;
}

export function indexGroups(groups: readonly StatGroup[], output: Output): StatGroup[] {
  const listed = new Set<NumericOutputKey>();
  return groups
    .map((group) => ({
      ...group,
      rows: group.rows.filter((row) => {
        if (listed.has(row.stat) || !isListed(row, output)) return false;
        listed.add(row.stat);
        return true;
      }),
    }))
    .filter((group) => group.rows.length > 0);
}

/** Return the maximum the engine capped a resistance row at: the resistance plus what is missing of it. */
export function rowCap(row: RowDef, output: Output): number | undefined {
  if (row.kind !== "resistance") return undefined;
  const [resist, missing] = [output[row.stat], output[row.missingStat]];
  return resist === undefined || missing === undefined ? undefined : resist + missing;
}

/** Format a row's stat as the sidebar does, or return `undefined` when it is not calculated. */
export function rowText(row: RowDef, output: Output): string | undefined {
  if (row.kind === "resistance") {
    const shown = shownResistance(row, output);
    if (shown === undefined) return undefined;
    return shown.immune && shown.suffix !== undefined
      ? `${shown.value} ${shown.suffix}`
      : shown.value;
  }
  const raw = output[row.stat];
  if (raw === undefined) return undefined;
  const formatted = formatStatRow(row, raw);
  return formatted === undefined ? undefined : typeset(formatted.value);
}
