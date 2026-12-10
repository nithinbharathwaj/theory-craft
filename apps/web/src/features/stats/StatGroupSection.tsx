import { TriangleAlert } from "lucide-react";

import type { Output } from "../../engine/contract.ts";
import { cx } from "../../ui/cx.ts";
import { ResistanceRow } from "./ResistanceRow.tsx";
import styles from "./StatsSidebar.module.css";
import type { StatGroup } from "./displayStats.ts";
import { type ShownResistance, type ShownStat, shownResistance, shownStat } from "./statValues.ts";

type Shown = ShownStat | ShownResistance;

function shownRows(group: StatGroup, output: Output): Shown[] {
  return group.rows.flatMap((def) => {
    const shown = def.kind === "stat" ? shownStat(def, output) : shownResistance(def, output);
    return shown === undefined ? [] : [shown];
  });
}

function StatRow({ row }: { readonly row: ShownStat }) {
  const warning = row.warning !== undefined;
  return (
    <div className={styles.row}>
      <dt className={styles.label}>
        <span
          className={cx(styles.mark, row.def.colour !== undefined && styles[row.def.colour])}
          aria-hidden="true"
        />
        {row.def.label}
      </dt>
      <dd className={cx(styles.value, warning && styles.warning)} title={row.warning}>
        {warning && (
          <TriangleAlert className={styles.alert} size={14} strokeWidth={1.5} aria-hidden="true" />
        )}
        {row.value}
        {warning && <span className="visually-hidden">, {row.warning}</span>}
      </dd>
    </div>
  );
}

export function StatGroupSection({
  group,
  output,
}: {
  readonly group: StatGroup;
  readonly output: Output;
}) {
  const rows = shownRows(group, output);
  if (rows.length === 0) return null;
  const headingId = `stats-${group.id}`;
  return (
    <div className={styles.group}>
      <h3 id={headingId} className={styles.groupTitle}>
        {group.title}
      </h3>
      <dl className={styles.rows}>
        {rows.map((row) =>
          row.kind === "stat" ? (
            <StatRow key={row.def.stat} row={row} />
          ) : (
            <ResistanceRow key={row.def.stat} row={row} />
          ),
        )}
      </dl>
    </div>
  );
}

/** Collect the warnings of the stat rows that are shown for `output`. */
export function collectWarnings(groups: readonly StatGroup[], output: Output): string[] {
  return groups.flatMap((group) =>
    shownRows(group, output).flatMap((row) =>
      row.kind === "stat" && row.warning !== undefined ? [row.warning] : [],
    ),
  );
}
